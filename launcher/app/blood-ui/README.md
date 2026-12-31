# The launcher's window, in Blood

An experiment: the launcher's window drawn by [Blood](https://github.com/anomalyco/blood) 0.0.28 itself, with its own `ui` and `ui.app` packages, instead of a web page in a webview. It is a program of its own, `LNX-xsp-blood.exe`. The launcher in `..` is not changed by it and does not need it.

There is no Rust in it, and no web page. The work under the window is the Blood code of `../blood`, used directly. What Blood's `std` has no call for goes to Windows through `app/win.c`.

## Build and run

Needed: Windows, Blood 0.0.28, and Visual Studio's C++ build tools (run this from their command prompt).

    build.cmd <path of blood.exe>

This copies `..\blood\*.blood` to `logic\` (see `sync.cmd` for why) and builds `LNX-xsp-blood.exe` here. Put it in the package's folder, or say where the package is:

    LNX-xsp-blood.exe --root "D:\games\LNX-xsp" --page settings

`--page` takes `play`, `settings`, `mods`, `help`, `presets`, `keys`, `tools`, `log`, `files`, `shaders`, `report`, `photos`, or a page's own name.

Tests, from this folder:

    blood test launcher_ui
    blood test launcher

`app/table.blood` is the list of the game's options, made from the Rust table by `table/` (`cargo run` there writes it, `cargo run -- --check` says whether it is still right). Make it again when the options, the presets' order or the version change.

## What is in the window

Every page and action of the launcher's window. All of them are there and were opened in the running window with a made-up package; what was not tried is said below the list.

| Page | What can be done there |
|---|---|
| Play | start, safe start, start with a detailed log, which engine, console, resolution, frame cap, intro video, to the presets, update, choose the game, choose the cache's folder, PC info, why the last run ended and what to do about it, shaders left to build |
| No package yet | choose its folder |
| Settings: Most used, and each category | lists, buttons, numbers, sliders, "Default", what a setting does, what is locked and why |
| Settings: Presets | the cards of the engine that is chosen, what each changes, use one; Custom, the player's own |
| Settings: Keybinds | add and remove keys, mouse settings, back to the usual keys, open the file |
| Settings: Switches | on, off and value of each line of `extra-env.txt` |
| Light bar | colour wheel, brightness, magenta, off; shown on the controller at once |
| Mods | what the mod menu starts with, look again, open the folder |
| Search | pages, settings, keys, switches, mods, then explanations |
| Guide | the text and its links |
| Check this PC | warnings, checks, each fix |
| NVIDIA setting | ask, set, take out |
| Last run | choose a run, its facts, its log, only warnings and errors, copy, save whole, open the folder |
| Restore a save | list, restore, open the copies |
| Report a problem | write it, make it, look at it, save the zip, send it |
| Files | every folder and file, change or open it, DLSS and FSR files, what the last start found |
| Shaders | what the next start builds, move the cache, another folder, stop a move |
| Share settings | save to a file, use a file |
| Ultrawide mod | download, on, off, its page and settings |
| Photos | small pictures, one large, pick several, export |
| Everywhere | Back, what is not saved, Save, Discard, questions, messages, Website, Ko-fi, Ctrl+S, Ctrl+F, Alt+Left, the mouse's back button, Escape |

What is different from the other launcher:

- The two boxes of a report are one line each; the package has no field of several lines. What is written is shown whole under them.
- The names on the closed presets go down letter by letter. Text cannot be turned here.
- Another page or category is there at once: no blade goes across and nothing fades in.
- The scrollbar only shows where the page stands. It cannot be dragged.
- It says "LNX-XSP (blood)" in the head, so that the two are not mistaken for each other.

What was not tried:

- the real game, a real update, sending a report, setting or removing the NVIDIA setting, downloading the ultrawide mod
- the light bar with a controller connected
- a screen with another scale than 100 %, and screen readers

## How it is made

| File | What it does |
|---|---|
| `main.blood` | the program: the window's loop and three workers |
| `state.blood` | what the window knows, what can happen, what workers are asked and answer |
| `update.blood` | what each click, key and answer does; reads and writes nothing itself |
| `look.blood` | colours, texts, buttons, lists, slanted shapes |
| `shell.blood` | the head, the background, open lists, questions, messages |
| `play.blood`, `settings.blood`, `help.blood` | the pages |
| `places.blood` | the pages by name, and what is chosen but not saved |
| `work.blood`, `pc.blood`, `photos.blood`, `install.blood` | the workers' jobs: what the Rust commands do in the other launcher |
| `engines.blood` | the two engines: whose settings and presets are shown, which preset is in use, LNX-native's files |
| `native.blood` | the rows of LNX-native's F10; written by a test of `native/engine/crates/lnx-native-menu` (`LNX_NATIVE_TABLE=1`), not by hand |
| `discord.blood` | the Discord status: `LNX-xsp-blood.exe --discord <number>`, a run without a window that Play starts and that ends with the game |
| `win.c`, `win.blood` | calls to Windows |

The window's thread never reads a file or waits for a program. Quick jobs (load, save, start, status), slow ones (file dialogs, checks, photos) and long ones (moving the cache, updates) have a worker each.
