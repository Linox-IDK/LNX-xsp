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
/// A program ending itself at once: ours after a fault of its own, or a library in it, a driver
/// say. No handler runs, so the number alone names nobody.
const AT_ONCE: u32 = 0xC000_0409;
/// The number the program ends with whatever failed on the card, a reset or not, and its words then
/// (`host_gpu_failed`, crates/larp-hle/src/modules/d3d12x.rs).
const CARD_LOST: u32 = 0x887A_0005;
const CARD_FAILED: &str = "host GPU failure: ";
/// What the program writes before it ends itself: a panic, or a stop of its own
/// (crates/larp-loader/src/crash.rs, `stop`).
const STOPPED_ITSELF: [&str; 2] = ["; ending the process", "larp: unimplemented import"];
/// Lines that say memory ran out.
const OUT_OF_MEMORY: [&str; 5] = ["paging file is too small", "LLVM ERROR: out of memory", "memory allocation of ", "refused to commit pages", "Windows commit limit reached"];
/// The pager's words (crates/larp-gpu/src/pager.rs).
const POOL_FULL: &str = "waits for streaming with its pool full";
const PAUSE_OVER: &str = "the streaming pause is over";
/// Where the game stops when none of its slots for a batch of work is free (build 1.0.2.1, `LNX_JOB_SLOTS`).
const NO_JOB_SLOT: &str = "+0x8f67e7";

/// `code`: the exit code, where it is known (else the log's own line of the
/// exception is read). `log`: the end of play.log. `said`: what the start
/// script said. `None`: the run did not end badly, or nothing says it did.
pub fn explain(code: Option<i32>, log: &str, said: &str) -> Option<Reason> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::explain(code, log, said).unwrap_or_else(|| explain_in_rust(code, log, said))
}

pub(crate) fn explain_in_rust(code: Option<i32>, log: &str, said: &str) -> Option<Reason> {
    let code = code.or_else(|| exception(log)).or_else(|| stopped_itself(log).then_some(AT_ONCE as i32))? as u32;
    // The window was closed, or the start was refused (said elsewhere).
    if code == 0 || code == CLOSED || said.contains("NOT STARTED: ") {
        return None;
    }
    let reason = |title, todo, fix| Some(Reason { title, todo, fix });
    if said.contains("Your game files look MODIFIED") {
        return reason("Your game files were changed.", "Put back the original files, or reinstall the game.", None);
    }
    // Out of memory ends the game with the same numbers as other faults.
    if out_of_memory(log) || said.contains("Your PC ran out of memory") {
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
        0x8000_0003 if log.split(NO_JOB_SLOT).skip(1).any(|rest| !rest.starts_with(|c: char| c.is_ascii_hexdigit())) => reason(
            "Your processor could not keep up with the game.",
            "Close other programs, pick a lighter preset, and leave \"Overloaded processor\" in Fixes on.",
            Some("presets"),
        ),
        0x8000_0003 => reason("The game stopped itself on an internal check.", "Turn the ultrawide mod off, then try Series X.", Some("check")),
        CARD_LOST => match log.rsplit_once(CARD_FAILED).map(|(_, what)| what) {
            Some(what) if was_removed(what) => reset(),
            // E_OUTOFMEMORY.
            Some(what) if what.contains("0x8007000E") => reason(
                "The game ran out of video memory.",
                "Pick a lighter preset, and close other programs that use the graphics card.",
                Some("presets"),
            ),
            Some(_) => reason(
                "The program could not finish a step on the graphics card, and stopped.",
                "This is likely a fault of the program, not of your PC. Make a report and send it to the developer.",
                Some("report"),
            ),
            None => reset(),
        },
        0x887A_0006 => reason("Your graphics card stopped responding.", "Update the driver, remove any overclock and lower the settings.", Some("driver")),
        0xC000_0005 => reason(
            "The game crashed on a bad memory access. This is not your RAM being full.",
            "Apply the NVIDIA setting, close overlays (Afterburner, ReShade, recorders), turn the ultrawide mod off, then try a safe start.",
            Some("nvidia"),
        ),
        AT_ONCE if stopped_itself(log) || log.contains("panicked at") => reason(
            "The program hit an error of its own and stopped.",
            "This is not your PC's fault. Make a report and send it to the developer.",
            Some("report"),
        ),
        AT_ONCE => reason(
            "Something in the game stopped it at once, without saying what.",
            "Close overlays (Afterburner, ReShade, recorders) and try again. If it comes back, make a report and send it to the developer.",
            Some("report"),
        ),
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
    // Blood says (`blood/crash.blood`), here and below; the Rust without the DLL.
    crate::blood::code_of_log(name).unwrap_or_else(|| code_of_log_in_rust(name))
}

pub(crate) fn code_of_log_in_rust(name: &str) -> Option<i32> {
    let stamped = name.strip_prefix("crashes/crash-")?.strip_suffix(".log")?;
    // Past the day and the time, each with its dash.
    stamped.get("YYYYmmdd-HHMMSS-".len()..)?.parse().ok()
}

fn reset() -> Option<Reason> {
    Some(Reason { title: "Your graphics card was reset.", todo: "Update the driver, and remove any overclock.", fix: Some("driver") })
}

/// Whether what failed on the card says that the card was lost.
fn was_removed(what: &str) -> bool {
    crate::blood::was_removed(what).unwrap_or_else(|| was_removed_in_rust(what))
}

pub(crate) fn was_removed_in_rust(what: &str) -> bool {
    ["device removed", "DEVICE_REMOVED", "0x887A0005", "0x887A0006", "0x887A0007", "0x887A0020"].iter().any(|mark| what.contains(mark))
}

/// Whether the program says in its log that it ends itself.
fn stopped_itself(log: &str) -> bool {
    crate::blood::stopped_itself(log).unwrap_or_else(|| stopped_itself_in_rust(log))
}

pub(crate) fn stopped_itself_in_rust(log: &str) -> bool {
    STOPPED_ITSELF.iter().any(|mark| log.contains(mark))
}

/// The number of the exception that ended the run, from the program's own line.
fn exception(log: &str) -> Option<i32> {
    crate::blood::exception(log).unwrap_or_else(|| exception_in_rust(log))
}

pub(crate) fn exception_in_rust(log: &str) -> Option<i32> {
    let (_, rest) = log.rsplit_once("unhandled exception 0x")?;
    let digits: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
    u32::from_str_radix(&digits, 16).ok().map(|n| n as i32)
}

/// Whether the texture pool was full in a loading pause that had not ended.
fn pool_was_full(log: &str) -> bool {
    crate::blood::pool_was_full(log).unwrap_or_else(|| pool_was_full_in_rust(log))
}

pub(crate) fn pool_was_full_in_rust(log: &str) -> bool {
    log.rfind(POOL_FULL).is_some_and(|at| !log[at..].contains(PAUSE_OVER))
}

fn out_of_memory(log: &str) -> bool {
    crate::blood::out_of_memory(log).unwrap_or_else(|| out_of_memory_in_rust(log))
}

pub(crate) fn out_of_memory_in_rust(log: &str) -> bool {
    OUT_OF_MEMORY.iter().any(|mark| log.contains(mark))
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
    fn a_processor_that_fell_behind_is_named() {
        let log = "larp: unhandled exception: 0x80000003 at xsp.exe+0x8f67e7";
        assert_eq!(title(Some(STOPPED), log, ""), Some("Your processor could not keep up with the game."));
        assert_ne!(title(Some(STOPPED), "0x80000003 at xsp.exe+0x8f67e70", ""), Some("Your processor could not keep up with the game."));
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
            (0xC000_0409, "Something in the game stopped it at once, without saying what.", "report"),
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

    /// What a program that ends itself at once leaves: ours does it, and so do drivers.
    const AT_ONCE: i32 = 0xC000_0409_u32 as i32;

    #[test]
    fn the_driver_is_not_blamed_for_what_the_program_did_itself() {
        for line in [
            "ERROR larp: panic: panicked at crates/larp-gpu/src/queue.rs:10:5:",
            "larp: panic on thread \"larp-main\": panicked at x.rs:1:1",
            "larp: mouse look: a call returned that was never entered; ending the process",
            "larp: unimplemented import kernel32.dll!Nothing called",
        ] {
            let r = explain(Some(AT_ONCE), line, "").unwrap();
            assert_eq!(r.fix, Some("report"), "{line}");
            assert!(!r.title.contains("driver") && !r.todo.contains("driver"), "{line}: {r:?}");
        }
    }

    #[test]
    fn a_stop_nothing_explains_blames_nobody() {
        let r = explain(Some(AT_ONCE), "INFO x: fine\n", "").unwrap();
        assert_eq!(r.fix, Some("report"));
        assert!(!r.title.contains("driver"), "{r:?}");
    }

    #[test]
    fn a_stop_of_the_programs_own_is_read_from_a_log_without_a_number() {
        let log = "larp: mouse look: a call returned that was never entered; ending the process\n";
        assert_eq!(fix(None, log, ""), Some("report"));
    }

    /// The program ends with the number of a lost card whatever failed on the card.
    #[test]
    fn a_card_that_was_not_reset_is_not_said_to_be() {
        const LOST: i32 = 0x887A_0005_u32 as i32;
        let failed = "larp: host GPU failure: creating a root signature: The parameter is incorrect. (0x80070057); no debug layer messages\n";
        assert_eq!(fix(Some(LOST), failed, ""), Some("report"));
        let full = "larp: host GPU failure: creating a heap: Not enough memory resources are available. (0x8007000E); no debug layer messages\n";
        assert_eq!(fix(Some(LOST), full, ""), Some("presets"));
        let reset = "larp: host GPU failure: presenting: gone; device removed: The GPU will not respond (0x887A0006)\n";
        assert_eq!(title(Some(LOST), reset, ""), Some("Your graphics card was reset."));
        assert_eq!(title(Some(LOST), "", ""), Some("Your graphics card was reset."));
    }

    #[test]
    fn no_text_shows_an_exit_number() {
        for code in [STOPPED, ACCESS, 3, -1] {
            let r = explain(Some(code), "", "").unwrap();
            assert!(!r.title.contains("0x") && !r.todo.contains(&code.to_string()), "{r:?}");
        }
    }
}
