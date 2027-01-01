<div align="center">

# LNX-xsp

**An improved fork of Gimzzy Larp: an Xbox Series compatibility layer for Windows, written in Rust.**

[Player and developer guide](docs/TUTORIAL.md) &nbsp; | &nbsp; [What's new](docs/CHANGELOG.md) &nbsp; | &nbsp; [Warnings](docs/warnings.md) &nbsp; | &nbsp; [Reading the log](docs/log.md) &nbsp; | &nbsp; [Report a bug](https://github.com/Linox-IDK/LNX-xsp/issues) &nbsp; | &nbsp; [Discord for help](https://discord.gg/sogatech) &nbsp; | &nbsp; [Credits](#credits)

[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4)](docs/TUTORIAL.md) [![Rust 1.98.1](https://img.shields.io/badge/Rust-1.98.1-ce422b)](rust-toolchain.toml) [![License GPL-3.0-or-later](https://img.shields.io/badge/License-GPL--3.0--or--later-6c47b3)](LICENSE) [![Discord](https://img.shields.io/badge/Discord-help-5865F2?logo=discord&logoColor=white)](https://discord.gg/sogatech) [![Old Discord](https://img.shields.io/badge/Discord-old%20server-5865F2?logo=discord&logoColor=white)](https://discord.gg/aq5DzdxgRJ) [![Website](https://img.shields.io/badge/Website-LNX--xsp-c6263e)](https://linox-idk.github.io/LNX-xsp/) [![Support me on Ko-fi](https://img.shields.io/badge/Ko--fi-support%20me-FF5E5B?logo=kofi&logoColor=white)](https://ko-fi.com/lnxidk)

</div>

## Launcher preview

The new launcher, the one written in Blood. It is not in a release yet.

![The LNX-XSP launcher](docs/launcher-preview.png)


LNX-xsp runs your own copy of a supported Xbox Series title (build 1.0.2.1) on Windows. It is Gimzzy Larp V4.5.2 with fixes ported from other larp-based projects (Vodka, LarpCity, MiniXS), each behind its own switch so it can be turned off. It was tested on an NVIDIA RTX 5060 Ti 8 GB with a 6-core Ryzen.

> [!WARNING]
> LNX-xsp is made by **Linox** (GitHub: Linox-IDK, Discord: reubeuparterre). Anyone else who says they made or own this port is lying. The only official downloads are on this GitHub page.

There are two engines to choose from in the new launcher (or with a line in `bin\extra-env.txt`): **LNX-legacy**, our own and the usual one, and **LNX-native**, a second one to try (experimental, off by default). See [the second engine](docs/native-engine.md).

The previous LNX-xsp code (the VIctory-based one) is kept on the [`deprecated`](https://github.com/Linox-IDK/LNX-xsp/tree/deprecated) branch.

## What's new

**LNX-xsp 2.2.0** (29 Dec 2026), with a ready-to-run Windows package. **Hardly tried in the game:** most of it was written and tested in the cloud, and it has had two short runs (2 and 8 minutes) on one PC with an RTX 5060 Ti 8 GB. Back up your saves, and keep 2.1.1 until this one works for you. It needs a processor with AVX2, and the first start builds the shaders once more.

- **Warnings before you play:** what the PC is short of, from Low to [Extreme](https://github.com/Linox-IDK/LNX-xsp/blob/main/docs/warnings.md), with a fix button where there is one.
- **FPS mode on by default:** fewer people and cars and a shorter draw distance, with an `off`, a `max` and your own amounts. F10 > Extras > FPS mode > off brings everything back.
- **DLSS model picked by your card** (`Auto`): K on RTX 20 and 30; on newer cards K, M or L by the quality mode.
- **Fixes for crashes of the game's own:** explosions, very busy scenes, an overloaded processor, missing parts and interiors. Each can be turned off. None was confirmed in the game.
- **Phone, water and missions:** photos without a white veil, clear glass under water, no endless waits without a frame limit.
- **Textures keep their detail at high speed**, and the texture cache on the drive is held to 16 GB in place of 256.
- **To try, off by default:** full-size sun shadows, steadier soft light and steadier glass reflections, under Shadows and Lighting in F10.
- **A log you can read:** which build on what PC, every line timed, and [how the run ended](https://github.com/Linox-IDK/LNX-xsp/blob/main/docs/log.md).
- **Launcher:** updates the package, says why the game crashed, restores a save, copies your PC's details.

Older updates and every detail: **[full changelog](docs/CHANGELOG.md)**.

## Performance

With 1.0.4 on the same PC (Series S profile, 1440p, DLSS Performance): about 20 FPS, 57-61 with frame generation, close to the console. The tables below were measured in game on an RTX 5060 Ti 8 GB with a Ryzen 5 9600X, with an earlier LNX-xsp test build (Gimzzy with the first ports from Vodka). Numbers are from the F9 panel. RAM is the panel's "Commit": memory the game holds, in RAM and page file. Newer builds should do at least as well. Click a section to open it.

<details>
<summary><b>Series S profile</b>: 1080p, DLSS Quality, frame generation on, no crashes</summary>

<br>

Black car at the parking garage, four shots.

<img src="docs/perf/series-s.svg" alt="Series S profile FPS chart" width="100%">

| Shot | FPS | With frame gen | 1% low | VRAM (8 GB card) | RAM (commit) | Crashed |
|---|---|---|---|---|---|---|
| 1 | 31 | 63 | 13 | 6.7 GB | 23.3 GB | No |
| 2 | 32 | 64 | | | | No |
| 3 | 31 | 63 | | | | No |
| 4 | 30 | 60 | | | | No |

</details>

<details>
<summary><b>Series X profile</b>: 1440p, no crashes</summary>

<br>

The boat, the prison and the city at night. The 1440p Series X profile asks more than an 8 GB card has: VRAM runs past the budget, which is where the low 1% lows come from.

<img src="docs/perf/series-x.svg" alt="Series X profile FPS chart" width="100%">

| Place | FPS | With frame gen | 1% low | VRAM (8 GB card) | RAM (commit) | Crashed |
|---|---|---|---|---|---|---|
| Boat | 20 | off | 6 | 9.0 GB | 27.7 GB | No |
| Prison corridor | 25 | 50 | 7 | 7.9 GB | 24.4 GB | No |
| Prison cell | 24 | off | 4 | 9.7 GB | 28.4 GB | No |
| City at night | about 7 | | | | | No |

</details>

No crash happened in any of these sessions.

## What this fork adds

| Fix | From | Switch (in `bin\extra-env.txt`) | Shipped |
| --- | --- | --- | --- |
| The game's list calls are recorded and translated on worker threads: smoother play, much better 1% lows on 6-core CPUs | Vodka | `LARP_DEFER_LISTS=1` | on |
| Tiled shadows as lane pairs: no square or 16x16 stair-step shadows on hair and objects (NVIDIA) | LarpCity | `LARP_TILED_SHADOWS=pairs` | on |
| Tiered video-memory residency: Windows evicts cold memory first, not frame targets | LarpCity | `LARP_RESIDENCY_TIERS=1` | on |
| Frame generation: one graphics-queue submit or present at a time (avoids a driver crash) | LarpCity | `LARP_GRAPHICS_QUEUE_LOCK=1` | on |
| Streamed texture detail steps down while VRAM stays full and back up when there is room (8 GB cards) | MiniXS | `LARP_DYNAMIC_VRAM=1` | off (it blurred cars and nearby textures) |
| "Fit video memory": less empty space held on the card, then distant textures one level lower, never the nearest | this fork | `LNX_VRAM_FIT=0` turns it off, `1` on for any card | on for cards under 10 GB |
| FPS mode: fewer people and cars, shorter draw distance, local shadows, reflections and mirrors at their lowest | VIctory Bogdy's idea, this fork | `LNX_FPS_MODE=0` off, `2` max, `3` your own amounts (F10 > Extras) | on (off in 2.1.1) |
| DLSS model chosen by the card and quality mode | this fork | `LNX_DLSS_AUTO=0` uses M, F10 > Upscaling > DLSS model | on |
| The title's graphics heap (about 174 MB, read every frame) kept in video memory | Vodka's finding, this fork | `LNX_TITLE_HEAP_HIGH=0` turns it off | on |
| Particle sprite dispatches capped: a driver crash at explosions | Vodka Continued's finding, this fork | `LNX_PARTICLE_CAP=0` turns it off | on |
| A part of something that is already gone is passed over, not a crash | larp-more-better's finding, this fork | `LNX_CHILD_GUARD=0` turns it off | on |
| Crashes of the game's own: very busy scenes, an overloaded processor, too many objects, the title screen, a broken vehicle list, unloaded interiors, missing body parts | larp-more-better, VODKA, PengVIn, tequila and others ([credits](docs/CREDITS.md)), this fork | F10 or launcher > Fixes, one switch each | on |
| A crashed game closes by itself instead of staying open | DropItLikeItsHot's idea, this fork | `LNX_CRASH_CLOSE=0` turns it off | on |
| Phone photos without a white veil, steady brightness with the phone, clear glass under water, mission waits without a frame limit | PengVIn, Coroq, Kelvaroq-Resurrectum, this fork | F10 or launcher > Picture effects, Water, Fixes | on |
| A playback device that cannot be set up: the game runs on without sound | larp-more-better's finding and fix, this fork | `LNX_AUDIO_UNLOCK=0` turns it off | on |
| Saving is tried again while another program holds the folder | this fork | `LNX_SAVE_RETRY=0` turns it off | on |
| No Sticky Keys question and no input method box over the game | this fork | `LNX_STICKY_KEYS=0`, `LNX_IME_BLOCK=0` | on |
| Less RAM: the driver's shader cache out of the working set, the console's memory charged as it is used | larp-more-better, this fork | `LARP_DRIVER_CACHE_TRIM=0`, `LARP_XMEM_LAZY_COMMIT=0` | on |
| Less RAM: free memory goes back to Windows after a load, shaders are kept compressed, and only the pipeline variants really drawn are made at the start | this fork | `LNX_HEAP_TIDY=0`, `LNX_SHADER_PACK=0`, `LNX_DRAWN_VARIANTS=0` | on |
| Sharper textures under DLSS/FSR (texture LOD bias from the render scale) | Vodka | `LARP_MIP_BIAS=auto-soft` (or `auto`, or a number) | off |
| Far trees sharpened with it | this fork | `LNX_FAR_TREES=0` turns it off | on with the line above |
| No grainy sun shadows: the game's anti-aliasing stays on while DLSS, FSR or XeSS runs | this fork | `LNX_TAA_GUARD=0` turns it off | on |
| Sun shadows with every pixel computed, not one in two: finer edges, for about 1 to 2 fps at 30 (estimated, not compared in the game) | this fork, idea from DarlingLucia | `LNX_FULL_SHADOWS=1`, F10 > Shadows | off |
| Steadier soft light on a still view; changing light settles more slowly (not seen in the game yet) | this fork, idea from DarlingLucia | `LNX_STEADY_LIGHT=1`, F10 > Lighting | off |
| Steadier reflections in dark glass (not seen in the game yet) | this fork, finding from DarlingLucia | `LNX_STEADY_GLASS=1`, F10 > Lighting | off |
| Textures keep more of their detail from 100 km/h on (not compared in the game) | this fork, finding from DarlingLucia | `LNX_SPEED_TEXTURES=0` turns it off, F10 > Textures | on |
| A shrunken texture budget grows back sooner, with "Dynamic texture budget" on (not compared in the game) | this fork, idea from larp-more-better | `LNX_STREAM_BACK=0` turns it off, F10 > Video memory | on |
| Small render textures share their memory with nothing, so a larger one cannot wipe them (not compared in the game) | this fork, finding from DarlingLucia | `LNX_SMALL_APART=0` turns it off, F10 > Fixes | on |
| On a full card, blocks of far textures leave video memory first (ran once, not compared) | this fork, aim from WingVIn | `LNX_NEAR_KEEP=1` | off |
| No wait for the card when the game reads a small table from a texture: fewer stutters while driving (not confirmed in the game yet) | this fork, order from larp-dilih | `LNX_ROWS_FIRST=0` turns it off | on |
| Asks the NVIDIA driver to read its shader cache file while the menu loads, against rare freezes of seconds. An experiment: not shown to work yet | this fork, idea from DarlingLucia | `LNX_DRIVER_CACHE_WARM=1` | off |
| A full recording queue waits for room instead of freezing the game | this fork | `LNX_RECORD_QUEUE=0` turns it off | on |
| Recording threads by the processor: 6 instead of 8 on 6 cores (ran once, not compared) | this fork, idea from Mandy and Vodka | `LNX_RECORD_THREADS_BY_CORES=1` | off |
| Only long recording tasks start ahead of their turn, by rules that keep the order where it matters (not measured) | this fork, idea from Mandy and Vodka | `LNX_PHASES_LONG_FIRST=1`; `0`: the game's own order; unset: longest first, all of them | unset |
| After a driver crash, the pipelines written around it are built again at the next start | this fork | `LNX_CRASH_CLEAN=0` turns it off | on |
| Stutter recorder: the most likely cause of each stutter ([how to read it](docs/stutters.md)); who holds the RAM, once a minute in the log | this fork | `LNX_STUTTERS=0`, `LNX_RAM_REPORT=0` turn them off | on |
| NaN guards in three replacement shaders: no purple dots or outlines | Vodka, upstream larp | always on | on |
| Frame generation: the reason it is off is logged and shown in F9; it resumes after menus and maps; Streamline's out-of-VRAM warning no longer counts as a failure | this fork | `LARP_FG_WHY=0`, `LARP_FG_RESUME=0` turn it off | on |
| Ten crash and race fixes (descriptor, shadow, streaming, texture bounds, locks, copies) | LarpCity | always on | on |
| No "stock ran dry" error at startup: the copy-slab worker keeps up while pipelines compile | this fork | `LARP_SLAB_HOLD_PRIORITY=0` turns it off | on |
| Streamline's three harmless startup warnings are logged at debug level | this fork | `LARP_STREAMLINE_QUIET=0` keeps them | on |
| No squares in the sky: typed buffer views reach 4 KiB past their last element, so the fog's ray-tile list is not cut short in open sky | LarpCity | `LARP_VIEW_SLACK=0` turns it off | on |
| Safer saves: the newest *complete* save is loaded, and a save cut off mid-write is recognised by its blob count and skipped, not taken over the last good one | LarpCity, Gimzzy | `LARP_SAVE_NEWEST=1`; `LARP_SAVE_BLOB_COUNT=0` turns the count off | on |
| Frame generation is told which part of the back buffer the picture fills | LarpCity | `LARP_SLFG_BACKBUFFER_TAG=0` | on |
| The launcher reads the game's executable and title ID from `MicrosoftGame.config` | this fork | | on |
| MVFG: the layer's own frame generation from motion vectors, any GPU, up to 4x | LarpCity | F10 > Frame generator: mvfg (`LARP_FRAME_GENERATOR=mvfg`) | off, pick it in F10 |
| No squares of sunlight on the ground; cascade shadows read their tile list as words; no grainy blocks in local RT shadows | LarpCity, Vodka | replacement shaders (`LARP_SHADER_REPLACE=0` turns all off) | on |
| 8 GB cards: game-data copies held under 72% of the VRAM budget | MiniXS | `LARP_PLACE_LINE=72` | on |
| 8 GB cards: empty card heaps go back under pressure (under 9 GB, or over budget by 1 GB); 32 MB texture heaps on small cards | MiniXS, Vodka, this fork | `LARP_HEAP_TIGHT=0`, `LARP_FREE_EMPTY_OVER_GB=0`, `LARP_TEX_PACK_AUTO=0` | on |
| No freeze when the stream pool is full while the game waits for streaming (with a lowered or "Dynamic" texture budget) | MiniXS, this fork | `LARP_STREAM_LOAN=0` | on |
| Ray tracing structures built for faster tracing | MiniXS, LarpCity | `LARP_RT_FAST_TRACE=off` | on |
| A shader that crashes the translator fails alone, not the whole pipeline worker | LarpCity | always on | on |
| End task or taskkill closes the game cleanly | Vodka | `LARP_CLOSE_EXTERNAL=0` | on |
| Mouse raw input on its own thread; the menu takes input while pipelines compile | Vodka | `LARP_MOUSE_RAW_THREAD=0`, `LARP_MENU_INPUT_EARLY=0` | on |
| Startup compiling watches free RAM and slows down under 1 GiB (16 GB PCs) | Vodka | `LARP_PIPELINE_PHYS_GUARD=0` | on |
| Shoreline fringe fix, decoded zlib cache for zoom, empty heaps released on a worker | Vodka | `LARP_SHORELINE_FIX`, `LARP_INFLATE_CACHE_MB`, `LARP_HEAP_RELEASE_THREAD` | on |
| Halo and outline fix for water (costs 0.5-0.9 GB of VRAM) | this fork | `LARP_ALIAS_OVERLAP_LIMIT=1`, F10 > Fixes | off |

Many of these can also be turned on or off in game: **F10 > Fixes** (it takes effect at the next start). A fix marked "on" is on because a line in the shipped `bin\extra-env.txt` or a default turns it on. Delete the line, or set the switch shown, to go back to Gimzzy's behaviour. **Safe start** in the launcher starts with every default switch off and ignores `extra-env.txt`.

## Before you start

- **Windows 10 or 11, 64-bit.**
- **A processor with AVX2** (Intel from 2013, AMD Ryzen and its last processors before it). On an older one the game does not start.
- **RAM in two sticks, 16 GB or more.** One stick means about half the memory bandwidth. With 12 GB or less, expect stutter.
- **An NVIDIA RTX card (20 series or newer).** That is the tested GPU; AMD and Intel are untested. **GTX cards (1050, 1060, 1660 and others) are not supported:** none has ray tracing hardware, and the GTX 10 series also lacks mesh shaders. Expect crashes, black screens or very low FPS there.
- **Microsoft Edge WebView2 Runtime**, for the launcher's window. Windows 11 has it, and so do most Windows 10 PCs. Without it the launcher says so and opens [Microsoft's download page](https://developer.microsoft.com/microsoft-edge/webview2/).
- **Your own Xbox Series game files, build 1.0.2.1.** Keep them together in one folder, with its `MicrosoftGame.config`.
- **A backup of your saves.** This is an experimental build.

This repository has no game files, keys or assets, and never will.

## First launch

1. Download the Windows package from the [releases page](https://github.com/Linox-IDK/LNX-xsp/releases) and extract it into a folder of its own (or build from source: see the [tutorial](docs/TUTORIAL.md#build-from-source)).
2. Start **`LNX-xsp.exe`**, the launcher, and choose the game's folder (the one with `MicrosoftGame.config`) and a folder for the shader cache.
3. Press **Play**. The first start compiles every pipeline at the menu: the game takes no input until that is done (minutes on a cold cache, seconds after).
4. Press **F10** for settings and **F9** for performance.

## The launcher

Everything is in `LNX-xsp.exe`. There are no `.cmd` files any more.

| Place | What is there |
| --- | --- |
| **Play** | Starts the game: console, resolution, frame cap, intro video, preset. It first says [what the PC is short of](docs/warnings.md), if anything. Safe start (every default switch off, no `extra-env.txt`) and a start with a detailed log. |
| **Settings** | Six sections, the same as in the F10 menu: Basics (most used settings, presets), Picture, World & light, Speed & memory, Controls (with the key bindings, and the light bar's colour while a DualShock 4 or DualSense is connected) and Fixes (with the switches of `bin\extra-env.txt`). |
| **Mods** | What a plugin of your own in `bin\mods` can do, and what of it is on from the start. No plugin comes with LNX-xsp, and the game runs the same without one. See [plugins](docs/plugins.md). |
| **Help & tools** | A guide; checks for this PC, the NVIDIA driver setting, how the last run went, problem reports; folders and versions, shaders and moving their cache, settings as a file to share, the ultrawide mod; and the photos you took with the phone in the game, to look at and export. |

The search box (Ctrl+F) finds any setting, key or tool. Back (Alt+Left) goes to where you were.

Anything that needs administrator rights asks first and says what it changes. Nothing is sent without a click and a second one to confirm.

### The launcher on Linux

The launcher builds and starts on Linux, for settings, presets, keys, logs and reports. **The game does not start on Linux.** It needs Rust 1.88 or newer and, on Ubuntu:

```sh
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libarchive-tools xdg-utils
cd launcher/app
cargo run --release -- --root /path/to/the/unzipped/package
```

## Keys in the game

| Key | What it does |
| --- | --- |
| **F2** | Frees the mouse pointer. |
| **F6** | First-person view. F10 also has `vehicles`: only while you are in one. |
| **F9** | Performance overlay: full, compact, off. The full view shows FPS and 1% lows, game CPU use, whether the GPU or the CPU limits, hitches per minute, RAM and VRAM (red when over budget), and why frame generation is off while it waits. |
| **F10** | In-game settings and key bindings. |

The F10 settings are listed in [`crates/larp-game/src/settings.rs`](crates/larp-game/src/settings.rs). Start with the defaults and change one setting at a time. On an 8 GB card, `reflection_quality = high` and `upscaler = dlss-rr` (DLSS Ray Reconstruction) in `settings.ini` gave much cleaner reflections in testing.

## Troubleshooting

| What you see | What to check |
| --- | --- |
| Launch fails after moving the game | Launcher, Files: choose the folder with `MicrosoftGame.config` again. |
| First start stays at the menu | Pipelines are compiling. Leave it running. |
| Dark blocks in shadows on foliage or clothes | Delete `LARP_TILED_SHADOWS=pairs` from `bin\extra-env.txt`. |
| Anything new after updating | Try a safe start (launcher, Play). If that fixes it, turn the switches back on one at a time. |
| Grainy or speckled sun shadows with DLSS or FSR | In 1.2.0 and 2.0.0, set F10 > Temporal anti-aliasing above 0 and "Skip the game's TAA" off. Newer builds do it by themselves. |
| Stutters | The log says at the end what caused most of them: [the stutter recorder](docs/stutters.md). |
| Memory use rises in long sessions | Restart the game. |
| A warning appears when you press Play | [What each one means](docs/warnings.md). |
| Much lower FPS than others with the same card | Check for one stick of RAM, Resizable BAR off, or a card that is not the one you think (Help & tools, Check this PC). |
| The game closed and you do not know why | Help & tools, Last run. `play.log` ends with [how it ended](docs/log.md#the-end-how-it-ended). |
| F9 says OVER BUDGET, stutters, low 1% lows | Lower texture quality one step, then reflections (F10). |
| GTX card: crash, black screen or very low FPS | GTX cards are not supported (no ray tracing hardware). An RTX 20 series or newer is needed. |
| Antivirus flags the zip (`Heur...Boxter`) | False positive. It is one BitDefender heuristic, and other AVs that use its engine (Arcabit, Emsisoft, GData, VIPRE) repeat it. The exe is unsigned and hooks into the game, which heuristics dislike. The source is public, so you can build it yourself if unsure. |

## Help

For help with setup, settings or a problem, join the [Discord server](https://discord.gg/sogatech).

For a bug report, use **Help & tools, Report a problem** in the launcher, save the zip and [open an issue](https://github.com/Linox-IDK/LNX-xsp/issues). Say what you were doing and how often it happens. The ZIP has your settings and switches, and the log opens with the build, processor and memory. Review it for private paths first.

## What is written in what

- **[Blood](https://github.com/anomalyco/blood):** the launcher in the picture: its window and pages, the settings and presets for each engine, and the Discord status. A small file in C talks to Windows for it; there is no Rust in it. The older launcher is still here too: a web page in a Rust program, with most of its decisions in Blood.
- **Rust:** both engines, LNX-legacy and LNX-native: the graphics and the game layer, the F9 and F10 panels in the game, and the saves they share. The programs for the graphics card are in HLSL.

## Build from source

See the [tutorial](docs/TUTORIAL.md#build-from-source).

## Credits

Every source of the newer parts, feature by feature, with licences and what is not established: **[docs/CREDITS.md](docs/CREDITS.md)**.

- **[Gimzzy Larp](docs/COPYRIGHT-GIMZZY.txt)** (V4.5.2) is the base of this fork, and **larp** and **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and contributors are the base of Gimzzy.
- **Vodka** (skuza-oss, GPL-3.0): threaded list recording, the mip bias, the NaN guards, the frame generation ideas, raw mouse thread, early menu input, clean external close, the RAM guard for compiling and small texture heaps.
- **LarpCity** (larpcity/larp and its pull request authors, GPL-3.0): tiled-shadow lane pairs, residency tiers, the graphics-queue lock, MVFG frame generation, the sun and cascade shadow fixes, translator panic recovery and many crash fixes. Each ported commit names its source.
- **MiniXS** (Androtim, GPL-3.0): the dynamic VRAM governor, the 72% placement line, tight heaps on 8 GB cards, the streaming-pause loan and fast-trace RT builds.
- **larp-more-better** (LMB, GPL-3.0-or-later): the methods of texture repair, 16-bit depth bias and compacted ray tracing structures, and the findings behind the hair shadows, exact reflection filters and discarded textures.
- **VIctory Bogdy** (GPL-3.0-only): the frame warp module, and the ideas of FPS mode and several memory savers.
- **tomk134** (vodka-fw, GPL-3.0-or-later) and **chasmlol** (reflex2-framewarp-reshade, MIT): parts of the frame warp.
- **PengVIn** (GPL-3.0-or-later): measurements of which textures must read zero.
- **SHADDER** (shadder6, GPL-3.0-or-later): where VODKA's replacement shaders were first seen.
- **NVIDIA** (DLSS, Reflex, Streamline), **AMD** (FidelityFX FSR) and **Intel** (XeSS): their libraries, under their own terms. **Tauri** (Apache-2.0 or MIT): the launcher's window.
- Gimzzy's own credits are kept: XCL (ivall), Darner (TrustNo1), Atlas Package, CNF (Oryx89), larp-dilih (RicerBoy), DelusionFix (DelusionalWizard), SAS CNF launcher (SASKOMANDO), larp-amd (iceboerg00), larp-weather-fix (sov87), Larp City All-in-One, larp-winner, Liveleek and Nerr. See the [third-party notices](docs/THIRD-PARTY-NOTICES.txt).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE), the [Gimzzy copyright notice](docs/COPYRIGHT-GIMZZY.txt) and the [third-party notices](docs/THIRD-PARTY-NOTICES.txt). The frame warp (experimental) is under GPL version 3 only, and so is a build that contains it.

This project does not distribute game files or assets. It is not affiliated with or endorsed by the game's publisher, Microsoft, NVIDIA, AMD or Intel.
