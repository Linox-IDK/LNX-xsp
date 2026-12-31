# The launcher's decisions, in Blood

An experiment: some of what the launcher decides is written in [Blood](https://github.com/anomalyco/blood) 0.0.28.

| File | What it decides |
|---|---|
| `version.blood` | whether a release is newer |
| `card.blood` | the card's family, Resizable BAR, memory as sold |
| `presets.blood` | what each graphics preset sets |
| `crash.blood` | what a run that ended left in its log |

`export.blood` is where Rust comes in, and `../src/blood.rs` calls it. The Rust that did each job is still there and answers when the DLL does not. `LNX_BLOOD=0` turns it off. The window's header says `(blood)` while it is on.

Build and test, from `launcher/app/blood` (Windows):

    blood test
    blood build launcher --emit cdylib -o lnx_blood.dll

Put `lnx_blood.dll` beside `LNX-xsp.exe` or in `bin\`. Blood against Rust on made-up input:

    set LNX_BLOOD_DLL=<full path>\lnx_blood.dll
    cargo test -- --include-ignored
