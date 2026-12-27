//! Why a run ended badly, in plain words: what happened, what to do about it
//! and which button of the window helps. A player sees this in place of the
//! exit code.

/// Why the game stopped.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Reason {
    pub title: &'static str,
    pub todo: &'static str,
    /// What the window's button asks for: "memory", "presets", "nvidia",
    /// "driver", "check" or "report".
    pub fix: Option<&'static str>,
}

/// The exit code of a closed window.
const CLOSED: u32 = 0xC000_013A;
/// Lines that say memory ran out.
const OUT_OF_MEMORY: [&str; 5] = ["paging file is too small", "LLVM ERROR: out of memory", "memory allocation of ", "refused to commit pages", "Windows commit limit reached"];
/// The pager's words (crates/larp-gpu/src/pager.rs).
const POOL_FULL: &str = "waits for streaming with its pool full";
const PAUSE_OVER: &str = "the streaming pause is over";

/// `code`: the exit code, where it is known (else the log's own line of the
/// exception is read). `log`: the end of play.log. `said`: what the start
/// script said. `None`: the run did not end badly, or nothing says it did.
pub fn explain(code: Option<i32>, log: &str, said: &str) -> Option<Reason> {
    let code = code.or_else(|| exception(log))? as u32;
    // The window was closed, or the start was refused (said elsewhere).
    if code == 0 || code == CLOSED || said.contains("NOT STARTED: ") {
        return None;
    }
    let reason = |title, todo, fix| Some(Reason { title, todo, fix });
    if said.contains("Your game files look MODIFIED") {
        return reason("Your game files were changed.", "Put back the original files, or reinstall the game.", None);
    }
    // Out of memory ends the game with the same numbers as other faults.
    if OUT_OF_MEMORY.iter().any(|mark| log.contains(mark)) || said.contains("Your PC ran out of memory") {
        return reason(
            "Your PC ran out of memory.",
            "Close browsers and big programs, make the Windows page file 32768 MB, then restart the PC.",
            Some("memory"),
        );
    }
    match code {
        0x8000_0003 if pool_was_full(log) => reason(
            "The game ran out of room for textures while loading an area.",
            "Pick a lighter preset. If you lowered the texture budget, set it back to default.",
            Some("presets"),
        ),
        0x8000_0003 => reason("The game stopped itself on an internal check.", "Turn the ultrawide mod off, then try Series X.", Some("check")),
        0x887A_0005 => reset(),
        0x887A_0006 => reason("Your graphics card stopped responding.", "Update the driver, remove any overclock and lower the settings.", Some("driver")),
        0xC000_0005 => reason(
            "The game crashed on a bad memory access. This is not your RAM being full.",
            "Apply the NVIDIA setting, close overlays (Afterburner, ReShade, recorders), turn the ultrawide mod off, then try a safe start.",
            Some("nvidia"),
        ),
        0xC000_0409 => reason("The graphics driver stopped the game.", "Run Check this PC, and update the driver.", Some("check")),
        0xC000_0135 => reason(
            "A file the game needs is missing.",
            "Unzip the whole download again, and check that your antivirus did not remove files.",
            Some("check"),
        ),
        // What a processor without AVX2 does with the game's code (and ours).
        0xC000_001D => reason(
            "The game used an instruction your processor does not have.",
            "It needs a processor with AVX2 (Intel 2013 or newer, any AMD Ryzen). If yours has it, make a report.",
            Some("check"),
        ),
        _ if log.contains("device removed") || log.contains("DEVICE_REMOVED") => reset(),
        _ => reason("The game crashed, and the cause is not known.", "Make a report and send it to the developer.", Some("report")),
    }
}

/// The exit code in a kept crash log's name, `crashes/crash-<day>-<time>-<code>.log`.
pub fn code_of_log(name: &str) -> Option<i32> {
    let stamped = name.strip_prefix("crashes/crash-")?.strip_suffix(".log")?;
    // Past the day and the time, each with its dash.
    stamped.get("YYYYmmdd-HHMMSS-".len()..)?.parse().ok()
}

fn reset() -> Option<Reason> {
    Some(Reason { title: "Your graphics card was reset.", todo: "Update the driver, and remove any overclock.", fix: Some("driver") })
}

/// The number of the exception that ended the run, from the program's own line.
fn exception(log: &str) -> Option<i32> {
    let (_, rest) = log.rsplit_once("unhandled exception 0x")?;
    let digits: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
    u32::from_str_radix(&digits, 16).ok().map(|n| n as i32)
}

/// Whether the texture pool was full in a loading pause that had not ended.
fn pool_was_full(log: &str) -> bool {
    log.rfind(POOL_FULL).is_some_and(|at| !log[at..].contains(PAUSE_OVER))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STOPPED: i32 = 0x8000_0003_u32 as i32;
    const ACCESS: i32 = 0xC000_0005_u32 as i32;

    fn title(code: Option<i32>, log: &str, said: &str) -> Option<&'static str> {
        explain(code, log, said).map(|r| r.title)
    }

    fn fix(code: Option<i32>, log: &str, said: &str) -> Option<&'static str> {
        explain(code, log, said).and_then(|r| r.fix)
    }

    #[test]
    fn a_run_that_ended_well_has_no_reason() {
        assert_eq!(explain(Some(0), "", ""), None);
        // The window was closed.
        assert_eq!(explain(Some(-1_073_741_510), "", ""), None);
        // No code and no exception in the log: nothing says it crashed.
        assert_eq!(explain(None, "2026-01-01T10:00:00.0Z  INFO x: fine\n", ""), None);
        assert_eq!(explain(Some(1), "", "NOT STARTED: no game folder"), None);
    }

    #[test]
    fn out_of_memory_is_said_whatever_the_number() {
        for line in [
            "The paging file is too small for this operation to complete.",
            "LLVM ERROR: out of memory",
            "memory allocation of 1048576 bytes failed",
            "streamed memory: the host refused to commit pages of the arena; the hand-out is refused",
            "larp: Windows commit limit reached while committing 65536 bytes of physical pages: (os error 1455).",
        ] {
            for code in [ACCESS, STOPPED, 1] {
                assert_eq!(title(Some(code), line, ""), Some("Your PC ran out of memory."), "{line}");
                assert_eq!(fix(Some(code), line, ""), Some("memory"));
            }
        }
    }

    #[test]
    fn a_full_texture_pool_in_a_loading_pause_is_told_from_an_internal_stop() {
        let full = "INFO larp_gpu::pager: streamed memory: the title waits for streaming with its pool full at 2054 MB: a hand-out is refused\n";
        assert_eq!(title(Some(STOPPED), full, ""), Some("The game ran out of room for textures while loading an area."));
        assert_eq!(fix(Some(STOPPED), full, ""), Some("presets"));
        // A pause that ended well before the crash is not the cause.
        let over = format!("{full}INFO larp_gpu::pager: streamed memory: the streaming pause is over at 2054 MB; x\n");
        assert_eq!(title(Some(STOPPED), &over, ""), Some("The game stopped itself on an internal check."));
        assert_eq!(title(Some(STOPPED), "", ""), Some("The game stopped itself on an internal check."));
    }

    #[test]
    fn the_known_numbers_get_words() {
        for (code, expected, button) in [
            (0x887A_0005_u32, "Your graphics card was reset.", "driver"),
            (0x887A_0006, "Your graphics card stopped responding.", "driver"),
            (0xC000_0005, "The game crashed on a bad memory access. This is not your RAM being full.", "nvidia"),
            (0xC000_0409, "The graphics driver stopped the game.", "check"),
            (0xC000_0135, "A file the game needs is missing.", "check"),
            (0xC000_001D, "The game used an instruction your processor does not have.", "check"),
        ] {
            assert_eq!(title(Some(code as i32), "", ""), Some(expected));
            assert_eq!(fix(Some(code as i32), "", ""), Some(button));
        }
        assert_eq!(title(Some(3), "", ""), Some("The game crashed, and the cause is not known."));
        assert_eq!(fix(Some(3), "", ""), Some("report"));
    }

    #[test]
    fn the_scripts_finding_of_changed_game_files_comes_first() {
        let said = "THE GAME CLOSED WITH ERROR -2147483645\nYour game files look MODIFIED, and the game's own file check stopped it.";
        assert_eq!(title(Some(STOPPED), "", said), Some("Your game files were changed."));
    }

    #[test]
    fn an_old_logs_number_is_read_from_its_exception() {
        let log = "larp: first-chance exception 0x80000003 at a.dll+0x1\nlarp: unhandled exception 0xc0000005 at a.dll+0x1\n";
        assert_eq!(fix(None, log, ""), Some("nvidia"));
        // A first-chance exception alone may have been handled.
        assert_eq!(explain(None, "larp: first-chance exception 0x80000003 at a.dll+0x1\n", ""), None);
        assert_eq!(title(None, "device removed: DXGI_ERROR_DEVICE_REMOVED\nlarp: unhandled exception 0x12 at a\n", ""), Some("Your graphics card was reset."));
    }

    #[test]
    fn a_crash_logs_name_carries_its_number() {
        assert_eq!(code_of_log("crashes/crash-20261227-004230--2147483645.log"), Some(STOPPED));
        assert_eq!(code_of_log("crashes/crash-20261227-004230-3.log"), Some(3));
        assert_eq!(code_of_log("play.log"), None);
        assert_eq!(code_of_log("previous/play-20261227-004230.log"), None);
    }

    #[test]
    fn no_text_shows_an_exit_number() {
        for code in [STOPPED, ACCESS, 3, -1] {
            let r = explain(Some(code), "", "").unwrap();
            assert!(!r.title.contains("0x") && !r.todo.contains(&code.to_string()), "{r:?}");
        }
    }
}
