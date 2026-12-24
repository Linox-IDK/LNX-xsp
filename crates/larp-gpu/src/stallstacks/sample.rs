// LNX-xsp: SPDX-License-Identifier: GPL-3.0-or-later
//! One look at what every thread does, for the stutter recorder
//! (`crate::stutters` `who`): which threads run, which stand ready with no
//! processor free, and which wait, each with its stack; those doing the
//! same are one line. The stall dump's own means ([`capture`]), kept
//! allocated between looks.

use std::collections::BTreeMap;
use std::time::Instant;

use super::*;

/// A thread that has waited longer than this is not part of a frame's work.
const WAITED_MOST_MS: u64 = 250;
/// Stack frames shown, from the top.
const SHOWN: usize = 14;

/// What a thread was doing at the look.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Doing {
    Running,
    /// It could run, and no processor took it.
    Ready,
    Waiting,
}

fn doing(state: u32) -> Option<Doing> {
    match state {
        2 | 3 => Some(Doing::Running), // (3: standby, next on its processor)
        1 | 7 => Some(Doing::Ready),
        5 => Some(Doing::Waiting),
        _ => None,
    }
}

pub(crate) struct Sampler {
    copy: Vec<u64>,
    frames: Vec<u64>,
}

impl Sampler {
    pub(crate) fn new() -> Sampler {
        Sampler { copy: vec![0; (COPY + SLACK) / 8], frames: Vec::with_capacity(MAX_FRAMES) }
    }

    /// The look, as lines: the counts first, then the threads. `None` while
    /// a stall dump runs, or if the system does not answer.
    pub(crate) fn look(&mut self) -> Option<Vec<String>> {
        if DUMPING.swap(true, Relaxed) {
            return None;
        }
        let look = self.taken();
        DUMPING.store(false, Relaxed);
        look
    }

    fn taken(&mut self) -> Option<Vec<String>> {
        let began = Instant::now();
        // SAFETY: a plain query.
        let me = unsafe { GetCurrentThreadId() };
        let mut all: Vec<(Doing, ThreadInfo)> = threads()?
            .into_iter()
            .filter(|t| t.id != me)
            .filter_map(|t| doing(t.state).map(|d| (d, t)))
            .filter(|(d, t)| *d != Doing::Waiting || t.waited_ms().is_some_and(|ms| ms <= WAITED_MOST_MS))
            .collect();
        // The ones at work first: what they do changes soonest.
        all.sort_by_key(|(d, _)| *d);
        let count = |what: Doing| all.iter().filter(|(d, _)| *d == what).count();
        let (running, ready, waiting) = (count(Doing::Running), count(Doing::Ready), count(Doing::Waiting));
        let mut health = Health::default();
        let mut seen: Vec<(Doing, String, Vec<u64>)> = Vec::with_capacity(all.len());
        let main_frame = FRAME_THREAD.load(Relaxed);
        for (what, t) in &all {
            // SAFETY: opens a thread of this process; closed below.
            let handle = unsafe { OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, t.id) };
            if handle.is_null() {
                continue;
            }
            self.frames.clear();
            let _ = capture(handle, &mut self.copy, &mut self.frames, &mut health);
            let mut who = name_of(handle);
            // SAFETY: we opened it.
            unsafe { CloseHandle(handle) };
            if who.is_empty() {
                who = if t.id == main_frame { "submits".into() } else { "-".into() };
            }
            let mut who = format!("{who} {} p{}", t.id, t.priority);
            if *what == Doing::Waiting {
                who += &format!(" {} ms", t.waited_ms().unwrap_or(0));
            }
            seen.push((*what, who, self.frames.clone()));
        }
        let took = began.elapsed();
        let places = Places::new();
        let mut lines = vec![format!(
            "  {running} running, {ready} ready with no processor free, {waiting} waiting (up to {WAITED_MOST_MS} ms); \
             looked for {:.1} ms, longest hold of a thread {} us",
            took.as_secs_f64() * 1e3,
            health.longest_us
        )];
        let seen = seen.into_iter().map(|(what, who, frames)| {
            let stack: Vec<String> = frames.iter().take(SHOWN).map(|&pc| short(&places.locate(pc))).collect();
            (what, who, stack.join(" < "))
        });
        lines.extend(grouped(seen));
        Some(lines)
    }
}

/// `larp-image-<hash>.dll+0x12` (the title's program or one of its
/// libraries) without most of the hash.
fn short(place: &str) -> String {
    match place.strip_prefix("larp-image-") {
        Some(rest) if rest.len() > 16 && rest.is_char_boundary(4) => match rest.find(".dll") {
            Some(end) => format!("title:{}{}", &rest[..4], &rest[end + 4..]),
            None => place.to_owned(),
        },
        _ => place.to_owned(),
    }
}

/// Threads that do the same at the same place, one line each.
fn grouped(seen: impl Iterator<Item = (Doing, String, String)>) -> Vec<String> {
    let mut by: BTreeMap<(Doing, String), Vec<String>> = BTreeMap::new();
    for (what, who, stack) in seen {
        by.entry((what, stack)).or_default().push(who);
    }
    by.into_iter()
        .map(|((what, stack), who)| {
            let what = match what {
                Doing::Running => "RUNNING",
                Doing::Ready => "READY",
                Doing::Waiting => "waiting",
            };
            format!("  {what} x{} [{}]: {stack}", who.len(), who.join(", "))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_at_the_same_place_are_one_line_those_at_work_first() {
        let t = |d, who: &str, stack: &str| (d, who.to_owned(), stack.to_owned());
        let lines = grouped(
            [
                t(Doing::Waiting, "a 1 p8 3 ms", "x < y"),
                t(Doing::Running, "b 2 p10", "z"),
                t(Doing::Waiting, "c 3 p8 4 ms", "x < y"),
                t(Doing::Ready, "d 4 p10", "x < y"),
            ]
            .into_iter(),
        );
        assert_eq!(lines, ["  RUNNING x1 [b 2 p10]: z", "  READY x1 [d 4 p10]: x < y", "  waiting x2 [a 1 p8 3 ms, c 3 p8 4 ms]: x < y"]);
    }

    #[test]
    fn the_titles_modules_are_named_short() {
        assert_eq!(short("larp-image-b99f876b74d4a77f.dll+0x23cf735"), "title:b99f+0x23cf735");
        assert_eq!(short("ntdll.dll+0x166474"), "ntdll.dll+0x166474");
    }

    /// A real look at this process: a thread that spins is running, one that
    /// has just begun to sleep waits, and both go on after it.
    #[test]
    fn a_look_finds_a_working_and_a_waiting_thread() {
        use std::sync::Arc;
        let (stop, turns) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let (s, n) = (stop.clone(), turns.clone());
        let spins = std::thread::Builder::new().name("lnx-spins".into()).spawn(move || {
            while !s.load(Relaxed) {
                n.fetch_add(1, Relaxed);
            }
        });
        let s = stop.clone();
        let sleeps = std::thread::Builder::new().name("lnx-sleeps".into()).spawn(move || {
            while !s.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(40));
            }
        });
        std::thread::sleep(Duration::from_millis(60));
        let mut sampler = Sampler::new();
        let mut text = String::new();
        // (Another test's dump may hold the look off for a moment.)
        for _ in 0..50 {
            if let Some(lines) = sampler.look() {
                text = lines.join("\n");
                if text.contains("lnx-spins") && text.contains("lnx-sleeps") {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(7));
        }
        let before = turns.load(Relaxed);
        std::thread::sleep(Duration::from_millis(30));
        let after = turns.load(Relaxed);
        stop.store(true, Relaxed);
        spins.unwrap().join().unwrap();
        sleeps.unwrap().join().unwrap();
        println!("{text}");
        let line = |name: &str| text.lines().find(|l| l.contains(name)).unwrap_or_default().to_owned();
        assert!(line("lnx-spins").contains("RUNNING") || line("lnx-spins").contains("READY"), "{text}");
        assert!(line("lnx-sleeps").contains("waiting") && line("lnx-sleeps").contains("ntdll.dll"), "{text}");
        assert!(after > before, "the look let the thread go on");
    }
}
