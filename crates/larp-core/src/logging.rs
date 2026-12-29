// GIMZZY - modified build, 2026-12-05. SPDX-License-Identifier: GPL-3.0-or-later
//! One tracing setup for every binary.
//!
//! Filter with `LARP_LOG` (falls back to `RUST_LOG`), e.g.
//! `LARP_LOG=larp_loader=trace,info`. A plain release build logs info
//! and above whatever the filter asks for; a build with the `diagnostics`
//! feature can log every level and by default logs the layer's own debug
//! lines too.
//!
//! # Levels
//!
//! - `error`: something failed and has consequences the layer cannot
//!   cover (the device is removed, a call with no fallback fails).
//! - `warn`: something went wrong or is not supported and the layer fell
//!   back in a way that may show (a feature refused, a file missing, a view
//!   left null). Once per kind, with a count if it repeats; never for an
//!   expected event.
//! - `info`, what a release build shows: what is running (build, console,
//!   title, device, the settings and switches in effect, the upscaler),
//!   milestones (the world is running, the title exited), and the periodic
//!   frame line with the presents' timing. A few dozen lines at the start,
//!   then a few lines each report.
//! - `debug`, what a diagnostics build shows: the periodic reports of
//!   counters, once-per-kind notes, the debugging switches' states, and
//!   events that come at most a few hundred times a run.
//! - `trace`: one line per object, call or frame beyond that; shown only
//!   when `LARP_LOG` asks for it.
//!
//! # Form
//!
//! - A message starts with its subject and a colon (`copy queue: ...`,
//!   `pipelines: ...`): the thing it is about, in plain words, not the
//!   module, which the target already names.
//! - Then what happened, in plain words. A report says what it counts and
//!   over what (`per frame`, `since the last line`).
//! - Every number has a label and a unit (`sent 12.3 MB/frame`,
//!   `waited 0.4 ms`); identifiers are fields (`hash=...`).
//! - No history and no commentary: no "as before", run names, or why the
//!   code is as it is. That is for comments.
//! - A count that shows a wrong premise when it is not 0 says `expected 0`.
//! - A long report continues on lines indented two spaces; no line much
//!   past 200 characters. [`listed`] does it for a list.
//! - Every line goes through here (no `println!` while the title runs), so
//!   that it has its time, level and place in the order of events.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The widest a wrapped line is, in bytes.
const WIDTH: usize = 120;

/// `head`, then the items on lines of their own, indented, as many to a line
/// as fit. An item is never cut, however long. Items that have spaces in them
/// get commas between, so that two on a line do not read as one.
pub fn listed(head: &str, items: &[String]) -> String {
    let mut out = head.to_owned();
    // The length of the line being filled; none yet.
    let mut line = None;
    let commas = items.iter().any(|i| i.contains(' '));
    for (at, item) in items.iter().enumerate() {
        let comma = if commas && at + 1 < items.len() { "," } else { "" };
        let item = format!("{item}{comma}");
        match line {
            Some(n) if n + 1 + item.len() <= WIDTH => {
                out.push(' ');
                line = Some(n + 1 + item.len());
            }
            _ => {
                out.push_str("\n  ");
                line = Some(2 + item.len());
            }
        }
        out.push_str(&item);
    }
    out
}

/// The most verbose level this build can log.
const CAP: LevelFilter = LevelFilter::TRACE;

/// The filter without `LARP_LOG`: info, and in a diagnostics build the
/// debug lines of the layer's own crates (every target starting `larp`, and
/// the program's own, `lnx`: [`with_program`]).
const DEFAULT: &str = "info,larp=debug";

/// `filter` with each part for `larp` said for `lnx` as well: the program's own
/// lines had targets starting `larp::` until it was built as `lnx.exe`, and
/// filters written before that go on meaning them. The added parts come
/// first, so that one the filter has for `lnx` itself wins.
fn with_program(filter: &str) -> String {
    let own = filter.split(',').map(str::trim).filter_map(|part| {
        let rest = part.strip_prefix("larp")?;
        (rest.is_empty() || rest.starts_with(['=', ':', '['])).then(|| format!("lnx{rest},"))
    });
    own.chain([filter.to_owned()]).collect()
}

pub fn init() {
    let filter = std::env::var("LARP_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|v| EnvFilter::try_new(with_program(&v)).ok())
        .unwrap_or_else(|| EnvFilter::new(with_program(DEFAULT)));
    let _ = tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_thread_names(true)
                .with_ansi(false)
                .with_writer(std::io::stderr),
        )
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_is_wrapped_and_no_item_is_cut() {
        let items: Vec<String> = (0..40).map(|n| format!("SWITCH_NUMBER_{n}=value")).collect();
        let text = listed("defaults: 40 set", &items);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "defaults: 40 set");
        assert!(lines.len() > 5, "{text}");
        assert!(lines[1..].iter().all(|l| l.starts_with("  ") && l.len() <= WIDTH), "{text}");
        let words: Vec<&str> = lines[1..].iter().flat_map(|l| l.split_whitespace()).collect();
        assert_eq!(words, items.iter().map(String::as_str).collect::<Vec<_>>());
    }

    #[test]
    fn items_that_have_spaces_are_told_apart_by_commas() {
        let items = ["resolution 1920x1080 (the title's 3840x2160)".into(), "motion_blur off".into()];
        assert_eq!(listed("ours:", &items), "ours:\n  resolution 1920x1080 (the title's 3840x2160), motion_blur off");
    }

    #[test]
    fn an_item_wider_than_a_line_has_a_line_to_itself() {
        let long = "x".repeat(WIDTH * 2);
        let text = listed("h:", &["a".into(), long.clone(), "b".into()]);
        assert_eq!(text, format!("h:\n  a\n  {long}\n  b"));
        assert_eq!(listed("h: none", &[]), "h: none");
    }

    #[test]
    fn a_filter_for_larp_is_also_the_programs() {
        assert_eq!(with_program("info,larp=trace"), "lnx=trace,info,larp=trace");
        assert_eq!(with_program("larp::run=debug, larp_gpu=trace"), "lnx::run=debug,larp::run=debug, larp_gpu=trace");
        assert_eq!(with_program("info,larp=trace,lnx=warn"), "lnx=trace,info,larp=trace,lnx=warn");
        assert_eq!(with_program("larp_loader=trace,info"), "larp_loader=trace,info");
    }
}
