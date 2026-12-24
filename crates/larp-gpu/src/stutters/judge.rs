// LNX-xsp: the stutter recorder. SPDX-License-Identifier: GPL-3.0-or-later
//! Which frames are stutters, and what each most likely waited for: plain
//! arithmetic on figures [`super`] gathers, with no clock and no lock.

/// What the threads that make a frame can be seen to wait for. Each is
/// measured as the time in which at least one of them did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub(crate) enum Wait {
    /// A pipeline made on, or waited for by, a thread that records.
    Shader = 0,
    /// A call of the system's that makes or releases card or shared memory.
    Memory,
    /// The title's own blocking read of a file.
    Disk,
    /// The layer waiting for the card to finish something.
    Card,
    /// The swap chain's Present call.
    Display,
    /// The title's render thread polling with `Sleep`. It does so for the
    /// card's fence, but also when a pool of its own runs out: never a
    /// cause by itself.
    Poll,
    /// The title's main thread waiting for one of its own job graphs.
    Join,
    /// Reflex holding the title's main thread before a tick, on purpose:
    /// never a cause, but time the title had to spare.
    Reflex,
}

pub(crate) const WAITS: usize = 8;

/// The names in the file, by [`Wait`].
pub(crate) const WAIT_KEYS: [&str; WAITS] = 
    ["shader_ms", "alloc_ms", "disk_ms", "card_ms", "display_ms", "poll_ms", "jobs_ms", "reflex_ms"];

/// A frame's most likely cause.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub(crate) enum Cause {
    Shader = 0,
    /// The system moved this process's memory between the card and the PC
    /// while more was in use than the card's budget.
    Paging,
    Memory,
    Disk,
    Card,
    Display,
    /// The title's main thread waited for its own jobs, in this frame or
    /// the one before (a tick is presented a frame later).
    Jobs,
    /// Nothing measured covers it, and the card stood with nothing to do:
    /// the time went on the processor's side.
    UnknownCpu,
    /// Nothing measured covers it.
    Unknown,
}

pub(crate) const CAUSES: [Cause; 9] = [
    Cause::Shader,
    Cause::Paging,
    Cause::Memory,
    Cause::Disk,
    Cause::Card,
    Cause::Display,
    Cause::Jobs,
    Cause::UnknownCpu,
    Cause::Unknown,
];

impl Cause {
    /// Its name in the file.
    pub(crate) fn key(self) -> &'static str {
        ["shader", "paging", "allocation", "disk", "card", "display", "game_jobs", "unknown_cpu", "unknown"][self as usize]
    }

    /// Its words in the summary.
    pub(crate) fn words(self) -> &'static str {
        [
            "a shader was being built",
            "the graphics card's memory was full and Windows was moving data in and out of it",
            "a request for memory was slow",
            "the game was waiting for a file to be read",
            "the graphics card was still busy",
            "the picture was waiting to be shown",
            "the game was waiting for its own background work on the processor",
            "cause unknown (the graphics card had nothing to do, so it is on the processor's side)",
            "cause unknown",
        ][self as usize]
    }
}

/// One frame's figures, milliseconds and MB.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Frame {
    pub number: u64,
    /// Present to present.
    pub ms: f64,
    pub waits: [f64; WAITS],
    /// [`Wait::Join`] of the frame before.
    pub joined_before: f64,
    /// The card had nothing of ours queued.
    pub idle: f64,
    /// Moved between the card's and the PC's memory by the system.
    pub moved_mb: f64,
    /// In use past the card's budget (0: within it).
    pub over_mb: f64,
}

/// What an [`Event`] is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// One long frame, or a few in a row.
    Hitch,
    /// No frame for [`STOP_MS`] or more: a loading screen, a pause, or a
    /// real stop; nothing here tells them apart.
    Stop,
    /// [`STRETCH`] long frames in a row: a lower frame rate, not a stutter.
    /// The usual frame time starts again from there.
    Slower,
}

impl Kind {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Kind::Hitch => "hitch",
            Kind::Stop => "stop",
            Kind::Slower => "slower",
        }
    }
}

/// Long frames in a row, told by the longest of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Event {
    pub kind: Kind,
    pub cause: Cause,
    /// The longest frame's figures.
    pub worst: Frame,
    /// The usual frame time then.
    pub typical: f64,
    /// Long frames in a row, and how far past the usual they were together.
    pub frames: u32,
    pub extra: f64,
}

/// Frames looked at before any is called long.
const WARM: u32 = 60;
/// A frame is long from this many times the usual, and this much past it.
pub(super) const LONG_TIMES: f64 = 1.5;
pub(super) const LONG_PAST_MS: f64 = 8.0;
pub(crate) const STOP_MS: f64 = 2000.0;
pub(crate) const STRETCH: u32 = 8;
/// The share of a long frame's extra time a cause has to cover.
const COVERS: f64 = 0.5;
/// The least the system has to move for [`Cause::Paging`].
const MOVED_LEAST_MB: f64 = 32.0;
/// How fast the usual figures follow (a frame's weight).
const FOLLOW: f64 = 1.0 / 16.0;

/// The usual figures, and the long frames under way.
pub(crate) struct Judge {
    seen: u32,
    usual: Frame,
    run: Option<Event>,
}

/// The most likely cause of `f`, against the `usual` figures: the wait that
/// grew most, if it covers half of the time `f` is past the usual; for the
/// card also without a wait of the layer's, if it was never out of work
/// and the title's render thread polled through half of that time.
pub(crate) fn cause(f: &Frame, usual: &Frame) -> Cause {
    let need = (f.ms - usual.ms) * COVERS;
    let grew = |w: Wait| f.waits[w as usize] - usual.waits[w as usize];
    let direct = [
        (Wait::Shader, Cause::Shader),
        (Wait::Memory, Cause::Memory),
        (Wait::Disk, Cause::Disk),
        (Wait::Card, Cause::Card),
        (Wait::Display, Cause::Display),
    ];
    let most = direct.iter().copied().max_by(|a, b| grew(a.0).total_cmp(&grew(b.0)));
    let found = most.filter(|&(w, _)| grew(w) >= need).map(|(_, c)| c);
    let card_worked = f.idle <= f.ms * 0.1 && grew(Wait::Poll) >= need;
    let paging = f.over_mb > 0.0 && f.moved_mb >= MOVED_LEAST_MB;
    match found {
        Some(Cause::Card) | None if paging => Cause::Paging,
        Some(c) => c,
        None if card_worked => Cause::Card,
        None if grew(Wait::Join) + (f.joined_before - usual.waits[Wait::Join as usize]).max(0.0) >= need => Cause::Jobs,
        None if f.idle - usual.idle >= need => Cause::UnknownCpu,
        None => Cause::Unknown,
    }
}

impl Judge {
    pub(crate) const fn new() -> Judge {
        Judge {
            seen: 0,
            usual: Frame { number: 0, ms: 0.0, waits: [0.0; WAITS], joined_before: 0.0, idle: 0.0, moved_mb: 0.0, over_mb: 0.0 },
            run: None,
        }
    }

    /// The usual frame time (0: not known yet).
    pub(crate) fn typical(&self) -> f64 {
        if self.seen < WARM { 0.0 } else { self.usual.ms }
    }

    /// Whether a frame of `ms` is a long one.
    pub(crate) fn long(&self, ms: f64) -> bool {
        let t = self.typical();
        t > 0.0 && ms >= t * LONG_TIMES && ms >= t + LONG_PAST_MS
    }

    /// The next frame; an event when a run of long frames ends with it.
    pub(crate) fn feed(&mut self, f: &Frame) -> Option<Event> {
        if !self.long(f.ms) {
            self.follow(f);
            return self.end();
        }
        let extra = f.ms - self.usual.ms;
        let this = Event {
            kind: if f.ms >= STOP_MS { Kind::Stop } else { Kind::Hitch },
            cause: cause(f, &self.usual),
            worst: *f,
            typical: self.usual.ms,
            frames: 1,
            extra,
        };
        let run = match self.run {
            None => this,
            Some(before) => {
                let told = if f.ms > before.worst.ms { this } else { before };
                Event { frames: before.frames + 1, extra: before.extra + extra, ..told }
            }
        };
        self.run = Some(run);
        if run.frames < STRETCH {
            return None;
        }
        // The usual starts again from what frames take now.
        self.seen = 0;
        self.usual = Frame::default();
        self.end().map(|e| Event { kind: Kind::Slower, ..e })
    }

    /// The run of long frames under way, ended here.
    pub(crate) fn end(&mut self) -> Option<Event> {
        self.run.take()
    }

    fn follow(&mut self, f: &Frame) {
        let part = if self.seen < WARM { 1.0 / f64::from(self.seen + 1) } else { FOLLOW };
        self.seen = (self.seen + 1).min(WARM);
        let step = |usual: &mut f64, now: f64| *usual += (now - *usual) * part;
        step(&mut self.usual.ms, f.ms);
        step(&mut self.usual.idle, f.idle);
        for (usual, &now) in self.usual.waits.iter_mut().zip(&f.waits) {
            step(usual, now);
        }
    }
}

/// The run's events by cause.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Totals {
    /// By [`Cause`]: hitches, their time past the usual, the longest frame.
    pub by: [(u64, f64, f64); CAUSES.len()],
    /// Hitches while the card was past its budget.
    pub over: u64,
    pub stops: u64,
    pub slower: u64,
}

impl Totals {
    pub(crate) const fn new() -> Totals {
        Totals { by: [(0, 0.0, 0.0); CAUSES.len()], over: 0, stops: 0, slower: 0 }
    }

    pub(crate) fn add(&mut self, e: &Event) {
        match e.kind {
            Kind::Stop => self.stops += 1,
            Kind::Slower => self.slower += 1,
            Kind::Hitch => {
                let by = &mut self.by[e.cause as usize];
                *by = (by.0 + 1, by.1 + e.extra, by.2.max(e.worst.ms));
                self.over += u64::from(e.worst.over_mb > 0.0);
            }
        }
    }

    pub(crate) fn hitches(&self) -> u64 {
        self.by.iter().map(|b| b.0).sum()
    }

    /// The summary in plain words, the costliest cause first.
    pub(crate) fn words(&self, minutes: f64) -> Vec<String> {
        let all = self.hitches();
        if all == 0 {
            return vec![format!("no stutters in {minutes:.0} minutes of play")];
        }
        let mut lines = vec![format!("{all} stutters in {minutes:.0} minutes of play")];
        let mut by: Vec<(Cause, (u64, f64, f64))> = CAUSES.into_iter().map(|c| (c, self.by[c as usize])).filter(|b| b.1.0 > 0).collect();
        by.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
        lines.extend(by.iter().map(|(c, (n, extra, most))| {
            format!("{n} times {}: {:.1} s lost in all, longest frame {most:.0} ms", c.words(), extra / 1e3)
        }));
        if self.over > 0 {
            lines.push(format!("{} of the {all} came while more memory was in use than the graphics card has for the game", self.over));
        }
        if self.stops > 0 {
            lines.push(format!("{} stops of 2 s or more (loading screens, pauses or real stops)", self.stops));
        }
        lines
    }
}

/// `e` as a line of the file, `at_s` into the run (`docs/stutters.md`).
pub(crate) fn json(e: &Event, at_s: f64) -> String {
    let f = &e.worst;
    let mut s = format!(
        "{{\"type\":\"{}\",\"at_s\":{at_s:.2},\"frame\":{},\"ms\":{:.1},\"typical_ms\":{:.1},\"frames\":{},\"extra_ms\":{:.1},\"cause\":\"{}\"",
        e.kind.key(),
        f.number,
        f.ms,
        e.typical,
        e.frames,
        e.extra,
        e.cause.key()
    );
    for (key, ms) in WAIT_KEYS.iter().zip(f.waits) {
        s += &format!(",\"{key}\":{ms:.1}");
    }
    s += &format!(",\"jobs_before_ms\":{:.1}", f.joined_before);
    s += &format!(",\"card_idle_ms\":{:.1},\"moved_mb\":{:.0},\"over_budget_mb\":{:.0}}}", f.idle, f.moved_mb, f.over_mb);
    s
}

/// The totals as the file's last line.
pub(crate) fn json_totals(t: &Totals, minutes: f64) -> String {
    let by: Vec<String> = CAUSES
        .iter()
        .map(|&c| (c, t.by[c as usize]))
        .filter(|(_, b)| b.0 > 0)
        .map(|(c, (n, extra, most))| format!("\"{}\":{{\"count\":{n},\"extra_ms\":{extra:.0},\"longest_ms\":{most:.1}}}", c.key()))
        .collect();
    format!(
        "{{\"type\":\"summary\",\"minutes\":{minutes:.1},\"hitches\":{},\"over_budget\":{},\"stops\":{},\"slower\":{},\"causes\":{{{}}}}}",
        t.hitches(),
        t.over,
        t.stops,
        t.slower,
        by.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ms: f64) -> Frame {
        Frame { ms, ..Frame::default() }
    }

    fn with(ms: f64, w: Wait, wait: f64) -> Frame {
        let mut f = frame(ms);
        f.waits[w as usize] = wait;
        f
    }

    /// A judge used to frames of `usual`.
    fn used_to(usual: Frame) -> Judge {
        let mut j = Judge::new();
        for _ in 0..200 {
            assert_eq!(j.feed(&usual), None);
        }
        j
    }

    fn one(j: &mut Judge, f: Frame) -> Event {
        assert_eq!(j.feed(&f), None, "told once the run of long frames ends");
        j.feed(&frame(20.0)).expect("a stutter")
    }

    #[test]
    fn long_is_against_the_usual_frame_not_a_fixed_time() {
        let j = used_to(frame(10.0));
        assert!(!j.long(17.0), "7 ms past is not seen");
        assert!(j.long(20.0));
        let j = used_to(frame(33.0));
        assert!(!j.long(45.0));
        assert!(j.long(55.0));
        assert!(!Judge::new().long(500.0), "nothing usual yet");
    }

    #[test]
    fn a_wait_is_the_cause_only_if_it_covers_half_of_the_extra_time() {
        let mut j = used_to(frame(20.0));
        assert_eq!(one(&mut j, with(60.0, Wait::Shader, 25.0)).cause, Cause::Shader);
        assert_eq!(one(&mut j, with(60.0, Wait::Shader, 15.0)).cause, Cause::Unknown);
        assert_eq!(one(&mut j, with(60.0, Wait::Memory, 25.0)).cause, Cause::Memory);
        assert_eq!(one(&mut j, with(60.0, Wait::Disk, 25.0)).cause, Cause::Disk);
    }

    #[test]
    fn a_wait_every_frame_has_is_not_a_cause() {
        let mut j = used_to(with(40.0, Wait::Card, 30.0));
        assert_eq!(j.feed(&with(80.0, Wait::Card, 35.0)), None);
        assert_eq!(j.feed(&with(40.0, Wait::Card, 30.0)).unwrap().cause, Cause::Unknown);
    }

    #[test]
    fn the_card_is_named_when_it_never_ran_dry_and_the_title_polled() {
        let mut j = used_to(frame(20.0));
        let polled = with(60.0, Wait::Poll, 30.0);
        assert_eq!(one(&mut j, polled).cause, Cause::Card);
        assert_eq!(one(&mut j, Frame { idle: 30.0, ..polled }).cause, Cause::UnknownCpu);
        assert_eq!(one(&mut j, frame(60.0)).cause, Cause::Unknown, "a full card with no one seen waiting for it");
    }

    #[test]
    fn the_titles_own_jobs_are_named_also_from_the_frame_before() {
        let mut j = used_to(with(35.0, Wait::Join, 5.0));
        let late = with(75.0, Wait::Join, 30.0);
        assert_eq!(one(&mut j, late).cause, Cause::Jobs);
        assert_eq!(one(&mut j, Frame { joined_before: 30.0, idle: 25.0, ..with(75.0, Wait::Join, 5.0) }).cause, Cause::Jobs);
        assert_eq!(one(&mut j, Frame { joined_before: 5.0, ..with(75.0, Wait::Join, 5.0) }).cause, Cause::Unknown);
        assert_eq!(one(&mut j, with(75.0, Wait::Reflex, 70.0)).cause, Cause::Unknown, "held on purpose");
    }

    #[test]
    fn paging_needs_memory_moved_while_over_the_budget() {
        let mut j = used_to(frame(20.0));
        let slow = with(60.0, Wait::Card, 35.0);
        assert_eq!(one(&mut j, Frame { moved_mb: 64.0, over_mb: 10.0, ..slow }).cause, Cause::Paging);
        assert_eq!(one(&mut j, Frame { moved_mb: 64.0, ..slow }).cause, Cause::Card);
        assert_eq!(one(&mut j, Frame { over_mb: 500.0, ..slow }).cause, Cause::Card);
        let shader = with(60.0, Wait::Shader, 35.0);
        assert_eq!(one(&mut j, Frame { moved_mb: 64.0, over_mb: 10.0, ..shader }).cause, Cause::Shader);
    }

    #[test]
    fn long_frames_in_a_row_are_one_stutter_told_by_the_longest() {
        let mut j = used_to(frame(20.0));
        j.feed(&frame(50.0));
        j.feed(&with(90.0, Wait::Disk, 70.0));
        j.feed(&frame(40.0));
        let e = j.feed(&frame(20.0)).unwrap();
        assert_eq!((e.kind, e.cause, e.frames, e.worst.ms), (Kind::Hitch, Cause::Disk, 3, 90.0));
        assert!((e.extra - 120.0).abs() < 1.0, "{}", e.extra);
        assert_eq!(j.feed(&frame(20.0)), None);
    }

    #[test]
    fn a_lower_frame_rate_is_told_once_and_becomes_the_usual() {
        let mut j = used_to(frame(16.7));
        let told: Vec<Event> = (0..300).filter_map(|_| j.feed(&frame(33.3))).collect();
        assert_eq!(told.iter().map(|e| e.kind).collect::<Vec<_>>(), [Kind::Slower]);
        assert!((j.typical() - 33.3).abs() < 0.1);
    }

    #[test]
    fn a_stop_is_not_counted_as_a_stutter() {
        let mut j = used_to(frame(20.0));
        let e = one(&mut j, frame(3000.0));
        assert_eq!(e.kind, Kind::Stop);
        let mut t = Totals::new();
        t.add(&e);
        assert_eq!((t.hitches(), t.stops), (0, 1));
        assert!((j.typical() - 20.0).abs() < 0.1, "nor does it move the usual frame");
    }

    #[test]
    fn the_summary_names_the_costliest_cause_first() {
        let mut j = used_to(frame(20.0));
        let mut t = Totals::new();
        t.add(&one(&mut j, with(60.0, Wait::Shader, 40.0)));
        t.add(&one(&mut j, with(60.0, Wait::Shader, 40.0)));
        t.add(&one(&mut j, Frame { over_mb: 5.0, ..with(320.0, Wait::Memory, 300.0) }));
        let lines = t.words(10.0);
        assert_eq!(lines[0], "3 stutters in 10 minutes of play");
        assert_eq!(lines[1], "1 times a request for memory was slow: 0.3 s lost in all, longest frame 320 ms");
        assert_eq!(lines[2], "2 times a shader was being built: 0.1 s lost in all, longest frame 60 ms");
        assert!(lines[3].starts_with("1 of the 3 came while"));
        assert_eq!(Totals::new().words(3.2), ["no stutters in 3 minutes of play"]);
    }

    #[test]
    fn the_files_lines_are_as_documented() {
        let e = Event {
            kind: Kind::Hitch,
            cause: Cause::Shader,
            worst: Frame { number: 7, idle: 1.25, moved_mb: 3.0, over_mb: 12.0, ..with(61.5, Wait::Shader, 40.0) },
            typical: 20.0,
            frames: 2,
            extra: 55.0,
        };
        assert_eq!(
            json(&e, 12.345),
            "{\"type\":\"hitch\",\"at_s\":12.35,\"frame\":7,\"ms\":61.5,\"typical_ms\":20.0,\"frames\":2,\"extra_ms\":55.0,\
             \"cause\":\"shader\",\"shader_ms\":40.0,\"alloc_ms\":0.0,\"disk_ms\":0.0,\"card_ms\":0.0,\"display_ms\":0.0,\
             \"poll_ms\":0.0,\"jobs_ms\":0.0,\"reflex_ms\":0.0,\"jobs_before_ms\":0.0,\"card_idle_ms\":1.2,\"moved_mb\":3,\"over_budget_mb\":12}"
        );
        let mut t = Totals::new();
        t.add(&e);
        assert_eq!(
            json_totals(&t, 1.0),
            "{\"type\":\"summary\",\"minutes\":1.0,\"hitches\":1,\"over_budget\":1,\"stops\":0,\"slower\":0,\
             \"causes\":{\"shader\":{\"count\":1,\"extra_ms\":55,\"longest_ms\":61.5}}}"
        );
    }
}
