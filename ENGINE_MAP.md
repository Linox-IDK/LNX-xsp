# LNX-xsp engine map

For whoever works on this next, the session on the main PC included: what each part is, how big it is, what passes today and in which order to rewrite. Read it before changing anything. Line counts are of `.rs` and `.hlsl` files, tests included.

## Read this first

- **What to do next** is in `NEXT_ON_PC.md`, beside this file.

- **Branches.** Everything is on `main`. It is ahead of release 2.1.1 (tag `v2.1.1`) by what went into the pre-release 2.2.0-pre1. Do not push to `main`, open a pull request or make a release unless asked.
- **Commits** are under the owner's name, `Linox-IDK <236849285+Linox-IDK@users.noreply.github.com>`, with no `Co-Authored-By` or `Claude-Session` lines.
- **In 2.2.0-pre1, not run in the game yet:** six engine fixes (particle sprite limits, Sticky Keys, save retry, no input method box, missing-part crash, audio device stall), the RAM changes and the launcher features. `git log v2.1.1..main` lists them.
- **Unpushed work on the main PC:** commit it to its own branch before updating `main`.
- **`docs/` is the live website.** GitHub Pages publishes it from the branch picked in Settings > Pages (being moved to `main`), so treat any push of `docs/` as publishing it.
- **Game build supported:** 1.0.2.1 (BLAKE3 starts `b99f876b74d4a77f`). Patches of the game's code check the hash and the bytes first. Keep it that way.
- **Shader rebuilds:** the translator's sources (`larp_shader::sources`) are part of the shader cache's key. An edit to their code makes every player build shaders again (about half an hour); comments and empty lines do not count. The next version does so once: its key is not the one releases 2.1.0 to 2.2.0-pre1 made. `crates/larp-gpu/src/shader_cache.rs` can be edited freely; raise its `ENTRY` when a kept shader is stored or made differently. Gather translator changes and ship them together.
- **No game files, keys or private paths in the repository.**
- Many files use CRLF line endings. Keep what a file has.

## How we work

1. Read the part, ours and the other port's, until you can say what it must do.
2. Learn from it and rewrite what is needed in our own way, on our current core. No copy and paste.
3. Improve what you find wrong on the way, and say what you changed.
4. Test first: write the test, watch it fail, then make it pass.
5. A change in behaviour gets its own `LNX_` switch, so `LNX_X=0` turns it off (`CONTRIBUTING.md` still says `LARP_`).
6. Credit the source in `docs/CREDITS.md`; add a line at the top of `docs/CHANGELOG.md`, under "Not released yet".

The code is GPL-3.0-or-later (frame warp: GPL-3.0-only). Rewriting a file after reading it does not remove its authors: keep the existing notices.

## Where it comes from

The source arrived in commit `e744c74` ("Gimzzy Larp V4.5.2 with ported fixes"). Most lines are still from that import; about one in seven was added since. `git diff --stat e744c74 HEAD -- crates apps` shows what.

## How a run goes

```
launcher/app (Tauri)  starts  apps/larp
apps/larp             loads the game and places hooks in its code
  larp-loader         maps the game's x86-64 program; it runs natively, nothing is emulated
  larp-hle            answers the game's Xbox system calls
  larp-gpu            turns D3D12.X into PC D3D12
  larp-shader         turns Xbox shaders into PC shaders (cached through larp-pipeline)
```

## The parts

338,738 lines in all. The launcher is a separate Cargo workspace in `launcher/app` and is not counted.

| Part | Lines | Uses | What it does |
|---|---:|---|---|
| `larp-gpu` | 181,053 | core, deflate, formats, pipeline, shader, tracy | Graphics |
| `larp-shader` | 68,169 | tracy | Shader translation |
| `larp-hle` | 46,856 | core, deflate, formats, game, gpu, loader, pe, simd, tracy | Xbox system API |
| `apps/larp` | 15,442 | core, game, hle, loader, pe, shader, tracy | The program and its game hooks |
| `larp-game` | 8,991 | core, formats, loader | What is specific to the game: builds, hooks, settings |
| `larp-formats` | 7,814 | - | Textures, audio codecs, BCPack |
| `larp-loader` | 7,304 | core, pe, tracy | Loads and patches the game's program |
| `larp-core` | 945 | - | Paths, logging, Windows shortcuts |
| `larp-simd` | 802 | - | Fast comparisons and audio arithmetic |
| `larp-pe` | 601 | - | Reads program files |
| `larp-tracy` | 516 | - | Profiler hooks |
| `larp-deflate` | 134 | - | Wrapper around libdeflate |
| `larp-pipeline` | 111 | core, tracy | Cache of converted data |

### larp-gpu

- **The translation itself** (66,482): `host` 18,194, `descriptor` 10,686, `pipeline` 9,684, `draw` 7,951, `list` 5,588, `resource` 3,570, `barriers` 2,658, `queue` 2,158, and 13 more. The game's D3D12.X calls turned into PC D3D12. Start reading at `lib.rs`, then `list`, `draw`, `queue`.
- **Copies of the game's memory** (19,741): `shadow` 5,876, `copyback` 2,588, `heapfeed` 2,025, `copyslab` 1,978, `watch` 1,830, `pieces` 1,796, `bufobj` 1,765, `wcheap` 1,629, and 1 more. The console has one memory, a PC has two. These keep the card's copies up to date.
- **Card memory and streaming** (24,541): `texevents` 5,398, `mips` 4,629, `poolheap` 2,304, `cardmem` 1,996, `pager` 1,808, `texheap` 1,666, `memman` 1,458, `cardzones` 1,414, and 4 more. Where textures and buffers live, `carddetile` puts streamed textures in rows on the card (`LNX_CARD_DETILE=1`), and what gives way when the card is full.
- **Ray tracing** (7,302): `rt` 6,973, `bvh` 329.
- **Upscaling, frame generation, latency** (18,461): `framewarp` 4,325, `reflex` 3,599, `dlssfg` 2,462, `dlss` 1,917, `skodar` 1,690, `mvfg` 1,062, `streamline` 1,050, `xess` 608, and 4 more. Optional NVIDIA and AMD features.
- **On-screen menus and panels** (4,043): `overlay` 4,043. F9 and F10.
- **Measuring and debugging** (9,480): `passrec` 2,080, `stallstacks` 1,809, `capture` 1,809, `copystat` 1,579, `stutters` 1,209, `askwhy` 994. Mostly off unless a switch is set.
- **Everything else** (31,003): many small files, one job each.

`host` is the largest of them and is one file per job under `host/`: `submit` (a submission from the title's lists to the card and back), `list` (a title list's host list), `flights` (submissions sent ahead), `landing` (their results into the game's memory), `sends` (what is copied ahead of them), `card_compare` (which bytes shaders wrote), `present` and `meter` (the frame and the log's frame line), `trail` (what the log says when the card is lost). `host.rs` itself holds `Host` and what several of them share.

Comments mention numbered "decisions" (0003, 0007). Those documents are not in this repository.

### larp-shader

`emit` (53,025) writes the PC shaders, with per-shader fixes under `emit/by_hash`. `emit/lower.rs` goes through a program instruction by instruction; what each kind becomes is under `emit/lower/` (`vector`, `scalar`, `image`, `buffer`, `loads`, `lds`, `outputs`), with `across` for sums and swaps over a wave, `handles` for descriptors and `flow` for loops. A new file there goes into `larp_shader::sources` (a test says so). Before `emit`: `gfx10` (the console's machine code), `ir`, `resource`, `structure`, `fold`, `native`. `emit/bitcode` is the shader's output and its optimiser: `opt` (clean-up), `loops`, `pairs` (two 32-lane halves of a console wave) and `swaps` (fewer stops between them). Replacement shaders are in `shaders/`. A change here makes every player build shaders again, except data-only entries under `emit/by_hash`.

### larp-hle

- `modules/` (32,515): one file per system area. The big ones: `xasync`, `audio`, `dstorage`, `gameinput`, `xmem`, `files`, `xgamesave`.
- `dstorage/store`: the unpacked textures kept on the drive, 16 GB unless `LARP_DSTORAGE_CACHE_GB` says otherwise.
- `settings` (2,753): the in-game settings menu.
- Game patches and guards: `mouselook`, `vehicle`, `firstperson`, `fov`, `childguard`, `gamefix` (ten more, one table in `gamefix.rs`, a module for each kind), `audiolock`, `rawreflect`, `rainrange`, `recguard`, `joinwake`, `rangelock`.
- `plugin`: loads one DLL, `mods\Acheron.dll`, if the user has it (`docs/plugins.md`).

### apps/larp and the rest

- `apps/larp`: `run` starts a session; `hooks`, `mips`, `heap_events`, `weather`, `subrender`, `pieces`, `copyback`, `rain` replace or watch game functions; `translate` translates all shaders ahead.
- `larp-loader`: `windows` maps the image, `detour` and `callhook` place hooks, `crash` names the faulting code, `console_insn` does in software what the PC's processor lacks.
- `larp-formats`: `texture`, `bcpack`, `xma`, `gfx`, `bcn`.
- `larp-game`: `prompts` (button pictures), `hooks` (addresses by build), `settings`.

## Build and test

Windows: Rust 1.98.1 (`rust-toolchain.toml`), MSVC build tools, the Windows SDK's `dxc.exe`.

```
cargo build --release -p larp
cargo test -p <crate>
```

The package is made with `launcher/package.ps1` after the build.

In a Linux cloud session: `cargo xwin test --target x86_64-pc-windows-msvc -p <crate>` with Wine as the runner. `larp-loader` needs `-- --test-threads=1`; the window test in `larp-core` needs a virtual screen (`xvfb-run`).

Tests that need a card run in the cloud too, on Mesa's software one: put `d3d12.dll` and `d3d12core.dll` of `vkd3d-proton` (3.2 used) beside the test program and start it in Wine with a virtual screen, `WINEDLLOVERRIDES=d3d12,d3d12core=n`, `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json` and `VKD3D_FEATURE_LEVEL=12_0`. `--include-ignored a_submission` sends 120 submissions, both ways, on both queues, each reading what the one before it hands back; run it after a change under `host/`. Shaders that ask for 32 lanes do not run there.

### What passes today (under Wine, not on Windows)

| Part | Pass | Fail | Skipped |
|---|---:|---:|---:|
| `larp-gpu` | 429 | 9 | 16 |
| `larp-hle` | 194 | 2 | 3 |
| `larp-shader` | 138 | 0 | 4 |
| `larp-game` | 76 | 1 | 0 |
| `larp-formats` | 34 | 0 | 3 |
| `larp (app)` | 27 | 0 | 0 |
| `larp-loader` | 27 | 0 | 1 |
| `larp-core` | 12 | 0 | 0 |
| `larp-simd` | 9 | 0 | 0 |
| `larp-deflate` | 1 | 0 | 0 |
| `larp-pipeline` | 7 | 0 | 0 |
| `larp-pe` | 3 | 0 | 0 |
| `larp-tracy` | 0 | 0 | 0 |

The failures, to check again on real Windows (Wine may be the cause; not established):

- `larp-gpu`: five shader compile tests (`framewarp` two, `postfx`, `rt` two; only Wine's compiler fails them, with Microsoft's `d3dcompiler_47.dll` they pass), `memwatch::the_system_answers`, `ramreport::a_pass_tells_the_heaps_apart`, `stallstacks::sample::a_look_finds`, `texheap::a_texture_that_must_fit`.
- `larp-hle`: `jobtime::work_inside_work_counts_once`, `files::unbuffered_opens_for_reading_are_buffered_with_the_switch_only`.
- `larp-game`: `prompts::font::the_host_font_outlines_every_label_character_within_its_advance`.

## Order to rewrite

One part at a time, the game still running after each. Small parts that tests can judge come first; what only the game can judge comes last.

| Step | Parts | Can be judged by | Why here |
|---|---|---|---|
| 1 (done) | `larp-pipeline` rewritten; `larp-pe` given tests and left as it was; `larp-deflate` is a thin wrapper, nothing to do | tests | tiny, few callers |
| 2 | `larp-core`, `larp-simd`, `larp-tracy` | tests | small, self-contained |
| 3 | `larp-formats`, one codec or layout at a time | tests against the old code's output | pure data in, data out |
| 4 | `larp-hle` modules, one at a time: saves, files, input, audio | tests, then the game | clear edges |
| 5 | `larp-loader`, `larp-game`, `apps/larp` hooks | tests with stand-in code, then the game | a mistake crashes the game |
| 6 | `larp-shader`, then `larp-gpu` area by area | the game, side by side with the old picture | largest; players rebuild shaders |

For each part: write tests against the old code until they pass, rewrite, run the same tests, then play.

Once the translator has changed and its release is out, `crates/larp-gpu/src/shader_cache/released.txt` and the branch that reads it can go.

To end the process on purpose, call `larp_loader::stop("why")`, never `abort` alone: it writes why to both logs, and the launcher then does not blame the player's driver.

## To check in the game

1. The log has `child guard:` and `audio: without a usable playback device`, and neither says `not put in`.
2. Press Shift five times: no Sticky Keys question.
3. Load a save, save, restart, load.
4. Big explosions, then a long drive.

## Seen elsewhere, not done

- Launcher warnings are done (`launcher/app/src/warn.rs`), except that none of them looks at frame generation.
- Suspect 3.0.0: a mods folder for any mod; two small memory fixes (their notes: not measured in game); its second engine is Darner, renamed.
- Darner: not yet read for fixes we lack.
