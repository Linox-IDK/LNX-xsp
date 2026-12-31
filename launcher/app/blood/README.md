# The launcher's decisions, in Blood

An experiment: some of what the launcher decides is written in [Blood](https://github.com/anomalyco/blood) 0.0.28.

| File | What it does |
|---|---|
| `version.blood` | whether a release is newer |
| `card.blood` | the card's family, Resizable BAR, memory as sold |
| `presets.blood` | what each graphics preset sets |
| `crash.blood` | what a run that ended left in its log |
| `reasons.blood` | the words that explain a crash |
| `warnings.blood` | the warnings about this PC |
| `pcinfo.blood` | the "Copy my PC info" text |
| `options.blood` | reading and writing `options.ini` |
| `switches.blood` | reading and writing `extra-env.txt` |
| `keys.blood` | key names, actions and checking a binding |
| `share.blood` | exporting settings and merging an update's new ones |
| `play.blood` | the start arguments and what the next start does about shaders |
| `summary.blood` | the "Last run" facts, from the log |
| `report.blood` | whether a bug report says enough |
| `checks.blood` | driver age and advice, downloaded-file marks, upscaler notes, preset words, save names, mod settings |
| `findings.blood` | the "Check this PC" lines, controller names, photo files |
| `script.blood` | reading `launch.ps1` and the game's config |
| `shared.blood` | small helpers the others use |

Still in Rust: the window (`ui/`), everything that calls Windows or reads and writes files, the settings page's model (it is built on the game's own table), the shader cache mover, the scrubbing of logs, downloads and updates.

`export.blood` is where Rust comes in, and `../src/blood.rs` calls it. The Rust that did each job is still there and answers when the DLL does not. `LNX_BLOOD=0` turns it off. The window's header says `(blood)` while it is on.

Build and test, from `launcher/app/blood` (Windows):

    blood test
    blood build launcher --emit cdylib -o lnx_blood.dll

Put `lnx_blood.dll` beside `LNX-xsp.exe` or in `bin\`. Blood against Rust on made-up input:

    set LNX_BLOOD_DLL=<full path>\lnx_blood.dll
    cargo test -- --include-ignored
