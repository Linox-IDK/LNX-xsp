# What to do next, on the PC

For the session on the main PC. Written 27 Dec 2026 from a cloud session, which could build and test under Wine but never ran the game. Read `ENGINE_MAP.md` too.

## Before anything

1. Unpushed work on the PC goes to its own branch first.
2. Then `git fetch origin` and work from `main`: everything below is on it. The pre-release is `v2.2.0-pre1`, release 2.1.1 is `v2.1.1`.
3. Do not push to `main`, open a pull request or release unless asked. `docs/` is the live website.
4. Commit under the owner's name, `Linox-IDK <236849285+Linox-IDK@users.noreply.github.com>`, with no `Co-Authored-By` or `Claude-Session` lines.
5. The owner wants this file and `ENGINE_MAP.md` deleted once you are done with them.

## In 2.2.0-pre1, not run in the game yet

`git log v2.1.1..main` has each one.

- Crashes and annoyances: particle sprites at explosions, a missing part of a thing in the world, a playback device that cannot be set up, a save while another program holds the folder, the Sticky Keys question, the input method box, a shader failing over its cache file.
- DLSS model chosen by the card (new).
- FPS mode on by default, at max in the Low-end PC and Performance presets (new).
- Launcher warnings before a start, with one stick of RAM as Extreme; the same list in Check this PC (new).
- `play.log` rewritten to be read: a header about the PC and build, every line timed, how the run ended (new).
- The documentation marks all of this "2.2.0 pre-release": drop those marks in the full release. The website is unchanged.
- Built for newer processors, and the title's graphics heap kept in video memory (new).
- Less RAM: driver shader cache trimmed, console memory charged on first use.
- Launcher: updates the package, says why the game crashed, restores a save, copies PC info, Website and Ko-fi buttons.

**Players on 2.1.1 have none of this.**

## Step 1: try it in the game

- Log has `child guard:` and `audio: without a usable playback device`, neither says `not put in`.
- Log line starting `NGX core` ends its preset part with `K (Quality) and K (Performance)` on RTX 20/30, `K (Quality) and M (Performance)` on RTX 40/50.
- F10 > Upscaling > DLSS model shows `default (auto)`. Compare FPS and picture between auto and `M` on the same route.
- FPS mode: F10 > Extras shows `default (on)`, the streets have fewer people and cars, `off` brings them back after a restart. Check that reflections and mirrors at their lowest are acceptable.
- Launcher warnings: on your PC, Play should go straight in unless ReBAR is off or the driver is over 6 months old. Thresholds are in `launcher/app/src/warn.rs`.
- The log: it opens with `this run:`, has your processor and RAM right, and ends with `how it ended:`. Close the game once normally and once from Task Manager.
- While shaders build at the start, the launcher shows how many are left (it could not before).
- Check this PC lists the warnings. If you can, start once with one stick of RAM, or ask someone who has one.
- Press Shift five times: no Sticky Keys question.
- Load a save, save, restart, load.
- Big explosions, a long drive.
- Launcher: restore a save on a copy of your saves first.

## Step 2: the two new speed changes

Both are on now. Neither has been measured.

- **Newer processor instructions** (`.cargo/config.toml`, x86-64-v3). A `RUSTFLAGS` variable on your PC replaces the file, so clear it before a release build. Check FPS against 2.1.1 on the same route. A processor without AVX2 cannot run the program.
- **The 174 MB kept in video memory** (`LNX_TITLE_HEAP_HIGH`). The log says `the title's graphics heap is kept at HIGH`. It only matters with the card nearly full: compare there, with `LNX_TITLE_HEAP_HIGH=0` and without. Vodka saw 47 FPS become 61 in their run.

## Step 3: a tester

Ask for the FPS in the same place before and after, the processor, the card, and `play.log`.

## Step 4: release

After the tests. Add AVX2 to the website's requirements (`docs/tutorial.html`; it is live and still describes 2.1.1). Raise `LNX_VERSION` in `crates/larp-gpu/src/overlay.rs`, give the changelog's 2.2.0 pre-release entry its final heading, build, package, publish.

## Later, bigger

- **Tuning from recorded play (PGO).** Build with `-Cprofile-generate`, play several places, merge with `llvm-profdata`, build with `-Cprofile-use`. Vodka's `scripts/build-release.ps1` warns that rustc 1.98 (LLVM 22) can stall on Fat LTO with PGO, which is our toolchain.
- **Draw distance setting.** We have FPS mode (fewer people and cars, cheaper shadows and reflections) but no draw distance control. Vodka's presets lower draw distance, crowds and traffic; their own test on 6 cores: 74 FPS in place of about 60.
- **Crash reports players agree to send.** Vodka collects them through a small relay, so they see crashes from many PCs. Ask first, show what is sent, send nothing without a yes.

## Not on `main` yet: two DLSS 5 layers

On the branch `claude/zen-dirac-4fik2d`, never run in the game. F10 > Upscaling > "DLSS 5 layers", or `LNX_DLSS_NR_LAYERS=2`.

- In `play.log`, "feature made" should say `layers=2`. "one layer only" means NVIDIA's DLL would not make a second one.
- Compare 1 and 2 at the same spot: picture, FPS, video memory. Merge only if 2 works and is worth offering.

## Not on `main` yet: reworked FPS mode

Same branch. On (the default) now draws 80 % as far and max 65 %, with fewer parked cars than traffic. Not seen in the game.

- Same spot with `LNX_FPS_MODE` 0, 1, 2: FPS, 1% low, and whether far buildings, trees or cars pop in too close.
- Max also lowers fog, light shafts and tessellation; these options were never confirmed to do anything here. Check that they do, and look right.

## Not on `main` yet: 60 FPS, FPS summary, first person in vehicles, frame gen warning

Same branch. Unit tested only.

- A new `settings.ini` says `frame_rate = 60`.
- After a run, `play.log` has a `fps this run:` line. Check it against F9.
- F10 > First-person view > vehicles: first person on getting in, third on getting out, no flicker behind the pause menu. F6 off and back.
- With `frame_generation = 3x` on a 60 Hz screen the launcher warns before the start.

## Not on `main` yet: pool crash, driver 621, custom FPS mode, two frame warp fixes

Same branch. Unit tested only; the crash fix also against a real breakpoint under Wine.

- Log at the start has `pool wait: a memory pool asked too early is waited for`. A later `pool wait:` line means the crash was met and passed: say so if the game then runs on.
- F10 > Extras > FPS mode > custom, move the four sliders, restart: the streets and the draw distance follow. 100 % on all four should look like the game's own, apart from shadows, reflections and small objects.
- With a 621 driver and DLSS frame generation on, the launcher warns before the start.
- Frame warp with `nvngx_latewarp.dll` missing: `play.log` says so.
- Not done, needs the game: frame warp is not told when a cutscene or minigame locks the camera (`framewarp::set_look_locked` has no caller). Vodka reads the lock from the look block in `mouselook.rs`.

## Not on `main` yet: outside review, wrong blame, silent stops, shader cache

Same branch. Unit tested only (under Wine), the start script's words with PowerShell on Linux.

- Shaders build again once now (the shader changes below). From then on an edit to the cache's own code, or to a comment, must not start another build.
- Check this PC: your card is listed once with the right driver, and no note about several versions. If a driver was updated over an old one, look whether the note shows up for no reason.
- Check this PC still says "No file is marked as downloaded" on a clean folder, and finds the mark on an unzipped download.
- `memory:` lines in `play.log` have numbers, not `unknown`.

## Not on `main` yet: texture cache limit, textures rearranged by the card

Same branch. The cache is unit tested. The card's work was compared byte for byte with the processor's on a software card under Wine; neither ran in the game.

- **First start cuts an unpacked-texture cache over 16 GB down to 16 GB.** To keep it, set the launcher's "Textures kept on the drive" higher first. Compare loading and fast driving at 16 and at a higher limit: if 16 is clearly worse, raise `DEFAULT_CAP_GB` in `dstorage/store.rs`.
- `LNX_CARD_DETILE=1` (Fixes > Switches): `play.log` must say "the card puts the first ... levels in rows now". Only "ready" means none of the game's textures qualified. Look for scrambled or blocky textures, above all just after they sharpen. Then the same drive with it off and on: 1% low, processor and card use. On by default only if it is better.
- `carddetile::tests::the_card_and_the_cpu_agree` on the real card: `cargo test -p larp-gpu --lib carddetile -- --nocapture` must say "compared 64 levels", not "NOT RUN".

## Not on `main` yet: crashes of the game's own, phone, water glass

Same branch. Every fix was run on stand-in code under Wine, with the game's own bytes where it patches; none in the game.

- `play.log` at the start: one line `game fix: ...: on` for each of the 11, and none that says `not put in`. A `not put in` means the bytes differ: that fix does nothing, the game is as before.
- Also there: `busy scenes: 40000 draw records in place of 20000` and `job slots: ... in place of ...`. If the first is missing the regions did not grow. **Watch the start and the first loading most of all: this one changes the game's memory layout.** If the game does not start, try `LNX_BUSY_SCENES=0` first.
- At the end and in a crash report: `game fix: <n> ...` lines count what was caught. Any number above 0 is a crash that did not happen: note where.
- Take a phone photo at 60 FPS and more (day and night), with and without flash of the shutter: no white veil, and the photo comes at once. Phone up and away against a dark and a bright scene: no jump.
- Camera under water looking at a window or a boat's glass. A mission with a timed wait, without a frame limit.
- Crash on purpose only if it happens anyway: the game must be gone 15 seconds after the report, with `crashes.log` and the dump complete.

## Not on `main` yet: the shader changes

Same branch. **The first start builds every shader again**; let it finish before judging FPS. Tested under Wine and on random data, never on a card.

- NVIDIA, the main one: the same drive with `LARP_SWAP_STOPS=1` (as it is) and `0`. Each change builds shaders again. Compare average and 1% low, and card use. At the end `play.log` says `fewer stops in compute shaders ... programs=.. written=.. left=..`. If the picture breaks (blocks, flicker, noise in lighting) and `0` cures it, turn it off by default (`swap_stops` in `emit/mod.rs`) and note the scene.
- Ray-traced local shadows at Medium and High, at night under street lamps: people and cars walk and drive through the light. No dark patch may stay behind them, no black blocks at the soft edges. Also a lamp behind leaves and a fence.
- The rest of the lighting, reflections and glass once at night and once by day: 66 replacement shaders were touched, all to give the same picture as before.
- A tester with an RX 9000 and one with an RX 6000: does it start and stay up with ray tracing on?

## Not on `main` yet: `host.rs`, `lower.rs` and `submit()` in parts

Same branch. The two 15,000-line files are now one file per job (`crates/larp-gpu/src/host/`, `crates/larp-shader/src/emit/lower/`), the code itself moved word for word. `submit()`, 689 lines, is a short list of named steps. If your own work touches those files, commit it before merging: git cannot follow code into other files, so your edits have to be put in by hand.

- One normal drive of ten minutes with nothing new to see: no flicker, no freeze, no black textures. It was tested on a software card with made-up work, never with the game.
- The first line of the frame summary should not show more `preparing` time than before (a little less if anything).
- Every log line of the graphics part now names the file it comes from (`larp_gpu::host::trail:`). Only the FPS line keeps `larp_gpu::host:`, because the launcher looks for it.

## Else worth a look

From Vodka Continued 1.1.2. Seen in their notes; none of these was checked against our code.

- Picture: shader data read from the frame's own copy (their pull 262), geometry read as zeros (259), more room for views in busy scenes.
- Freezes and loading: one second of shader waiting shared by a whole frame; a finished shader shown before it is written to disk; a waiter for upload memory woken at once.
- A title screen exit over one missing check (their pull 206).
- Switches on by default there, whose names our code does not have (some may be done otherwise here): `LARP_ALIAS_LET_GO`, `LARP_COALESCE_LIST_BARRIERS`, `LARP_COALESCE_MIXED_BARRIERS`, `LARP_TRANSITION_RUNS`, `LARP_DLSS_MASK_COMBINE`, `LARP_RESET_TARGET_VIEWS`, `LARP_RESIDENCY_ALIAS_POOL`, `LARP_RR_IN_ORDER`, `LARP_RR_PREWARM_SR`, `LARP_RR_SPECULAR_MOTION`, `LARP_UHD_PACK`.
- Features: deeper raw reflections, full-detail reflections, XeSS frame generation, AMD Anti-Lag 2, the FSR frame generation car smear fix.

## Small things

- 12 tests fail under Wine (list in `ENGINE_MAP.md`); run them on Windows.
- Comments in the code that say "off unless set" are often wrong: `apps/larp/src/defaults.rs` turns many of them on. Look there for what is really on.

## Waiting on you

- The wallpaper picture for the website's tutorial page.
- Your own work on larp-more-better's two other features, and the GitHub mirror talk.
