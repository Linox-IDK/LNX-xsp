# The launcher's work, in Blood

An experiment: most of what the launcher decides, and most of what it does to files, is written in [Blood](https://github.com/anomalyco/blood) 0.0.28.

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
| `model.blood` | the settings page's rows and what a save writes to the three files |
| `store.blood` | reading and writing files; a save with its copies of what was there |
| `scrub.blood` | taking names and addresses out of logs; a log's first and last lines |
| `cache.blood` | listing, moving and removing shader caches |
| `saves.blood` | listing and restoring save copies |
| `update.blood` | finding, downloading, checking and putting in an update; the ultrawide mod |
| `files.blood` | paths, copying and removing |
| `shared.blood` | small helpers the others use |

Still in Rust: the window (`ui/`) and its commands, starting the game, the calls to Windows (registry, processes, controllers, file dialogs), the bug report's zip and upload, listing photos, the downloaded-file marks, and the table of the game's options (`larp_game`), which the game shares: Rust hands it to Blood.

`export.blood` is where Rust comes in, and `../src/blood.rs` calls it. The Rust that did each job is still there and answers when the DLL does not. `LNX_BLOOD=0` turns it off. `LNX_BLOOD_FILES=0` keeps Rust for whatever reads, changes or downloads files (the cache, saves, updates, saving settings); Blood still decides the rest. A change that Blood stops in the middle of is reported, never done a second time by Rust. The window's header says `(blood)` while it is on.

Build and test, from `launcher/app/blood` (Windows):

    blood test
    blood build launcher --emit cdylib -o lnx_blood.dll

Put `lnx_blood.dll` beside `LNX-xsp.exe` or in `bin\`. Blood against Rust on made-up input:

    set LNX_BLOOD_DLL=<full path>\lnx_blood.dll
    cargo test -- --include-ignored
