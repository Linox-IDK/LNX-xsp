# Changelog

## LNX-xsp 2.3.0 (1 Jan 2027)

**A second engine to try, LNX-native, and a new launcher.** LNX-native is experimental and has run on one PC (RTX 5060 Ti 8 GB, 6 cores). This package as a whole has not been tried in the game: back up your saves, and keep 2.2.0 until this one works for you.

LNX-native needs an RTX card or a Radeon RX 6000 or newer with 8 GB or more, and about 11 GB of free space. Its first start takes long, and new places can stutter the first time.

### Added
- A second engine, LNX-native (the "Native" engine of the port Mandy), to try (experimental, off): launcher, Play, Engine, or `LNX_NATIVE=1`. It has its own cache. If it cannot play, LNX-legacy (our own engine) starts and the log says why. While it makes its shaders and pipelines, the Play page shows the step, the percent and the time left (`LNX_NATIVE_LOADING=0`: not). What it lacks: [docs/native-engine.md](native-engine.md).
- LNX-native comes without a trainer (F4 does nothing there), without online play and without Lua mods; `.asi` and `.dll` mods load with `LNX_NATIVE_MODS=1`.
- LNX-native has our F9 panel (`LNX_NATIVE_F9=0`: its own F3) and an F10 menu with our look (`LNX_NATIVE_F10=0`: its own F1). F10 has every setting that works there and none that does not. Tested outside the game, not seen in it yet.
- Launcher (the one in Blood): the settings and presets are those of the engine that is chosen, each in its own files. LNX-native has the rows of its F10, and the presets Low, Medium, High, Ultra and Main; only Main was measured, on one PC. Both engines have a Custom preset: it takes every setting changed by itself, also in F10, and other presets do not change it. `LNX_LAUNCHER_ENGINE_PAGES=0`: the pages as before.
- LNX-native: less bloom, as in LNX-legacy, 60% taken away unless F10 or the launcher says otherwise (`LNX_NATIVE_LESS_BLOOM=0`: the game's own). Not seen in the game yet.
- LNX-legacy and LNX-native share your progress: before a start, the engine that was not played last gets the other's saves. The first time, and whenever both were played, the launcher shows which are newer and asks. Both sides are copied to `save-backups` before every change (`LNX_SHARED_SAVES=0`: each its own, as before). Tested with made-up saves, not with a real game yet. [More](native-engine.md#your-saves).
- LNX-native: textures stay sharp at high speed while the video memory has room, on 8 GB cards too (`LNX_NATIVE_SPEED_TEXTURES=0`: the game's own). LNX-native could do it already; it was off, and hidden on 8 GB. The memory it takes was not measured.
- LNX-native: sun shadows at full size, as in LNX-legacy, off by default because they cost frames (`LNX_NATIVE_FULL_SHADOWS=1`, F10 > Shadows). `LNX_FULL_SHADOWS` is for LNX-legacy alone. Not seen in the game yet.
- LNX-native: Windows no longer asks about Sticky, Filter or Toggle Keys during play, as in LNX-legacy (`LNX_NATIVE_STICKY_KEYS=0` leaves the shortcuts alone).
- LNX-native: AMD Anti-Lag 2, off by default and never tried on an AMD card (`LNX_NATIVE_ANTILAG=1`).
- Discord status, on by default: LNX-xsp, which engine, and for how long, while a game started from the launcher (the one in Blood) runs. Off: Play, Discord, or `LNX_DISCORD_RPC=0`. [What is sent](TUTORIAL.md#discord-status). Tested with a made-up Discord, not with the real one yet.
- A new icon.
- Glass look for the small panel a plugin shows low on the left, if the plugin asks for it: clear glass with round corners and a thin glossy edge. The game shows through it, bends near the edge and has a hint of a rainbow there. Edges, rings, shadow and picture are smooth at every screen size. In SDR, HDR10 and with frame generation. It works on the panel's own piece of the picture only. For a player of 300 by 156 it holds 192 KB of video memory at 1080p and 768 KB at 4K, only while the panel shows. `LNX_GLASS_CARD=0` (or `LARP_GLASS_CARD=0`) gives the plain panel back, and so does anything that goes wrong in making it. Tested on a card outside the game, this look not seen in the game yet.
- For plugins: a see-through panel low on the right (`show_low_right`), drawn over the game with no box behind it, beside the one low on the left. In SDR, HDR10 and with frame generation. A panel of 400 by 394 holds 0.7 MB of video memory at 1080p, 1.3 MB at 1440p and 2.6 MB at 4K, only while it shows, and takes the card about 0.01 to 0.03 ms a frame (RTX 5060 Ti). New shapes for it: any outline, a blurred disc and a soft shadow (`SHAPE`, `SOFT`, `SHADOW`). `LNX_CORNER_PANEL=0` keeps it away. Tested on a card outside the game, not seen in the game yet.
- For plugins: boxes, triangles and pictures with round corners, and round pieces of thicker glass (`ROUND`, `LENS`, `Host::draws`). Plugins and versions of LNX-xsp from before this go on working together.
- `LNX_POOL_USED=1` (experimental, off): the memory shared by the render targets is made for what past runs with the same settings used, and the rest only when the game asks for it. Without it the log says how much that would save. Tested on a card outside the game, not in the game yet.
- Frame-rate cap: a `no cap` choice (F10, or `LARP_FRAME_RATE=no cap`). It is a cap of 1000, the most the game itself takes; with none at all its clock would run too fast on a fast PC.
- `LNX_ANTILAG=1` (experimental, off; F10 "AMD Anti-Lag 2"): AMD's driver holds each game tick as Reflex does on NVIDIA. AMD cards only, off with frame generation and under Wine. Never tried on an AMD card.
- `LNX_DLSS_NR_LAYERS=3` (experimental, off): DLSS 5 a third time over its own result. About 400 MB of video memory a layer at 2560x1440. A layer that cannot be made or run is left out, and those before it stay.

## LNX-xsp 2.2.0 (29 Dec 2026)

**Hardly tried in the game.** Most of this was written and tested in the cloud, without the game. It has had only two short runs in the game, 2 and 8 minutes, on one PC (RTX 5060 Ti 8 GB, 6 cores). Neither crashed, and no FPS or picture was compared with 2.1.1. Most of what is below was barely met in those runs or not at all, also where an entry does not say so. AMD cards, other RTX cards and other processors were not tried. Back up your saves, and keep 2.1.1 until this one works for you.

It needs a processor with AVX2 (Intel from 2013, AMD Ryzen and newer), and it builds the shaders once more.

### Changed
- **Shaders are built again once after this update.** The first start takes as long as the very first one did. The old shaders are not used any more.
- The log (`play.log`) is laid out for reading, by a person or an AI. It opens with the version and source commit, Windows, processor, memory (and a single RAM stick), the command and the switches you set; every line of the program has its time and level, in the order it happened (before, the start lines had none and stood above all others); long lists are wrapped; a start that fails says so in an `ERROR` line; and it ends with how the run ended (normal or crash, how long, the exit code and what it means). A problem report keeps the top of a log too big to send whole.
- The program is built for processors with AVX2, BMI2 and FMA (x86-64-v3). It does not start on older ones; the launcher says so before a start, and itself still runs on them.
- The card's copy of the title's graphics heap (about 174 MB, read by every frame) is kept in video memory as firmly as the render targets, so a nearly full card does not move it to the PC's memory. `LNX_TITLE_HEAP_HIGH=0` turns it off.
- FPS mode is on by default (`LNX_FPS_MODE=1`): fewer people and cars, a shorter draw distance, local shadows, reflections and mirrors at their lowest, small objects not drawn. F10 > Extras > FPS mode > off brings all of it back. The Low-end PC and Performance presets set it to max, Quality and PS5 Pro set it off.
- DLSS picks its model by your card (new default, `Auto` in F10 > Upscaling > DLSS model): K on RTX 20 and 30, which pay more for M and L than they give back; on RTX 40 and newer K up to Balanced, M for Performance, L for Ultra Performance. Before, every card got M in every mode. A model you pick is still used as picked. `LNX_DLSS_AUTO=0` gives M again where nothing is picked.
- The game's program is `lnx.exe` now, not `larp.exe`. The launcher and `launch.ps1` still start a `larp.exe` where there is no `lnx.exe`. The compiled shaders are kept. The graphics driver has a cache of its own for each program path, so it starts that one again: expect some extra stutter at first. Windows' "strong card" choice and the NVIDIA setting go by the program's name, too: the launcher asks for the NVIDIA setting at the first start (`lnx.exe` is put into the profile that holds `larp.exe`, if there is one), and Help & tools, Check this PC sets the card.
- Shaders, NVIDIA cards: a thread group waits for itself less often. The console runs 64 lanes at once and NVIDIA 32, so the two halves swap values, with three waits each time where often one is enough. How many FPS it gives is not measured. `LARP_SWAP_STOPS=0` turns it off (that builds shaders again).
- Shaders, all cards: 63 of our replacement shaders read values that lie together in one go, not one by one (2,560 places). In the ray-traced lamp shadows, each see-through leaf, fence or hair card a ray meets costs about a third of the reads it did. The results are the same; the FPS gain is not measured.
- A new settings file caps the frame rate at 60, not 30. A file that exists keeps what it says.
- What FPS mode does now: the draw distance (objects and grass) is 80 % of your own setting when on, 65 % at max. On keeps 60 % of the people, 55 % of the traffic and 40 % of the parked cars; max 35 %, 35 % and 20 %. Max also lowers fog and light shafts and tessellation, to take work off the graphics card, and hides more small objects.
- Launcher: the warnings say no more than is known. The one about driver 621 is only for 621, not for every later driver, says it comes from crash reports, and no longer names a version to go back to. The processor warning names what is missing instead of always AVX2. One stick of RAM is still Extreme, with calmer words. The frame generation one says it looks at the main screen.
- The textures the game has unpacked are kept in at most 16 GB of the drive, not 256, and the cache always leaves 10 GB of the drive free. **A bigger cache is cut to 16 GB at the first start.** To keep more, raise the limit before that start: launcher > Settings, "Textures kept on the drive" (off, 4 to 256 GB; `texture_disk_cache` in options.ini). A full cache that is mostly of replaced game files starts over by itself.
- The warning that Windows is running out of memory now says the limit is RAM plus page file, and what to do.

### Added
- Launcher: before a start it says what the PC is short of, each marked Low, Medium, High or Extreme, with "Start anyway" and "Cancel start": a card without ray tracing (GTX), 6 GB of video memory or less, 12 GB of RAM or less, no page file, Resizable BAR off (RTX 30 and newer), an old or known-bad graphics driver, the NVIDIA driver setting not applied (with a button to its page), and a single stick of RAM (Extreme: the memory runs on one channel). Help & tools > Check this PC lists the same. The NVIDIA one replaces the separate question about the setting.
- Launcher: it updates the package. When GitHub has a newer release, the Play page offers it: the zip is downloaded, checked against GitHub's checksum and put into the same folder. Changed settings, keys, the game's folder, saves and the shader cache stay, and the replaced files are kept in `update-backup`. It works from the first release that has this; `LARP_NO_UPDATE_CHECK=1` turns the check off.
- Launcher: Website and Ko-fi buttons under the window's buttons.
- Launcher: Restore a save puts back one of the copies made before a start. The saves of now are copied first.
- Launcher: Copy my PC info copies the version, Windows, processor, memory, graphics card, driver, free space and last crash reason, to paste when asking for help.
- Launcher: when the game crashes, it says why in words and what to do, not the exit number, with a button for it (memory settings, a lighter preset, the NVIDIA setting, the driver, Check this PC or a report). Help & tools, Last run shows the same, also for the kept crash logs. A processor without AVX2 is named as such.
- Less RAM, after larp-more-better (off with `=0`; not measured here): the graphics driver's shader cache is taken out of the game's working set, pausing while pipelines are made (`LARP_DRIVER_CACHE_TRIM`), and the console's physical memory is charged as the game first maps it, not all at once (`LARP_XMEM_LAZY_COMMIT`).
- Launcher on Linux: it starts, with settings, presets, keys, logs and reports. The game itself starts on Windows only.
- An experiment, off by default: `LNX_DRIVER_CACHE_WARM=1` asks the NVIDIA driver to read its shader cache file (up to 16 GB) while the menu loads. In a few runs one shader held the game for 1 to 7 s, it seems for that file. Not shown to work yet; the log says whether the file was read.
- Sun shadows at full size, off by default: F10 or launcher > Shadows (`LNX_FULL_SHADOWS=1`). The game computes one pixel in two of most sun shadows and gives it to its neighbour, so edges go in steps two drawn pixels wide, four on the screen under DLSS Performance. With this the game's own full program runs in its place. It costs about 1 to 2 ms a frame at 1280x720 on an RTX 5060 Ti (estimated from the half program's measured time, 1 to 2 fps at 30) and no video memory. It ran in the game once; neither cost nor picture was compared.
- Steadier soft light on a still view, off by default: F10 or launcher > Lighting (`LNX_STEADY_LIGHT=1`). A pixel that has been in view for a while remembers its indirect light over up to 40 frames instead of 16. No cost in fps or video memory; light that changes over a still pixel settles more slowly (about 1 s at 30 fps). Needs the build's `shader-replace\steady` folder beside the program. Not seen in the game yet.
- Steadier reflections in glass, off by default: F10 or launcher > Lighting (`LNX_STEADY_GLASS=1`). In dark glass the game threw a pixel's past away though nothing had changed, so the reflection kept stirring; now a past within about a quarter of the brightness around it is kept. No cost in fps or video memory. It does not make reflections sharper. A build with this change builds the shaders once more, switch on or off. Not seen in the game yet.
- Fewer recording threads on small processors, off by default: `LNX_RECORD_THREADS_BY_CORES=1` runs half as many as the processor has threads, 6 to 8 (6 on 6 cores with 12 threads; 8 as before from 16). `LARP_SUBRENDER_WORKERS`, when set, goes before it. The log says the count and why. It can only help where the processor is the limit. It ran in the game once, with 6 threads; not compared.
- A stricter order for recording tasks, off by default: `LNX_PHASES_LONG_FIRST=1`. The layer already records every task longest first; with this only tasks of 1 ms or more go ahead, at most four at once, and never one that still waits for something, nor one that builds ray-tracing structures or needs the buffer pass ahead of an older one that does. `0` is the game's own order. The log says which is on, and with `1` what was moved, every 30 s. Not run in the game yet.
- Less empty video memory, two trials, off by default: `LNX_CARD_HEAP_MB=16` (shorter heaps for geometry and ray tracing, which go back to the system sooner) and `LNX_VRAM_WAITING=1` (nearly empty texture heaps are waited for up to 3 s so that they can be emptied). Not measured in the game. `LNX_VRAM_FULL=1` now also writes what holds each heap.
- On a full card, far textures leave first, off by default: `LNX_NEAR_KEEP=1`. Past its budget Windows moves memory from the card to the PC by itself and does not know which textures are near. With this it is told which blocks of streamed textures hold the least of what is near, and takes those first. Nothing is moved, freed or made coarser by us. Whether it helps depends on how well near and far lie apart in the blocks: the log's `near keep` line says so every 30 s. It ran in the game once, for 8 minutes: about 30 % of what lay in the blocks sent off first was near or not known, 84 % in the others. No FPS was compared. The idea is WingVIn's; written our own way.
- `LNX_CARD_DETILE=1` (experimental, off by default; launcher > Settings > Fixes > Switches): the graphics card rearranges large streamed textures into rows, not the processor. Checked byte for byte against the processor's result on a software graphics card, not in the game. The idea is Vodka's; written anew.
- `play.log` says how the run went: average FPS, the 1% low, shown FPS with frame generation and the most video memory used, at the end and every ten minutes.
- First-person view has a `vehicles` choice: first person only while in a vehicle (build 1.0.2.1).
- Launcher: a warning before a start when frame generation is 3x or more on a 60 Hz screen.
- Launcher: a warning before a start when the NVIDIA driver is a 621 and DLSS generates frames (RTX 40 and 50). The crash figures behind it are Vodka Continued's. On those cards a 617 driver is no longer called old.
- FPS mode has a `custom` choice (`LNX_FPS_MODE=3`): your own draw distance (50 to 100 %), traffic, parked cars and people (10 to 100 %), with four sliders in F10 > Extras or the launcher. Shadows, reflections and small objects are at their lowest, as with `on`.
- `LNX_DLSS_NR_LAYERS=2` (experimental, off by default; F10 "DLSS 5 layers"): DLSS 5 runs a second time over its own result, for a stronger change at a much higher FPS and video memory cost. Meant for 12 GB or more. If the second layer cannot be made or run, one layer stays. The idea of stacking layers is from OptiScaler; written our own way.
- Every fix of the game's own faults (under Fixed) has its own row in the settings (F10 and the launcher), on unless you turn it off.
- Textures keep their detail while driving fast (`LNX_SPEED_TEXTURES`, on; F10 or launcher > Textures). From 100 km/h the game gave signs and props their coarsest textures as they came near. They now keep up to half their full size, or all of it with 1 GB of video memory free. Not compared in the game. The finding is DarlingLucia's.
- With "Dynamic texture budget" on, a budget that shrank grows back with less memory free, 512 MB to 2 GB in place of 2 GB, and sooner on cards of 12 GB or more (`LNX_STREAM_BACK`, on; F10 or launcher > Video memory). Not compared in the game. The idea is larp-more-better's.
- The log names memory that took 20 ms or more to make (`LNX_SLOW_MAKE`, on, report only).
- The tests and fault-finding switches of this version are listed, turned off, under launcher > Settings > Fixes > Switches (`bin\extra-env.txt`): `LNX_NEAR_KEEP`, `LNX_CARD_HEAP_MB`, `LNX_VRAM_WAITING`, `LNX_RECORD_THREADS_BY_CORES`, `LNX_PHASES_LONG_FIRST`, `LNX_DRIVER_CACHE_WARM`, `LNX_VRAM_FULL` and `LNX_SLOW_MAKE`. The launcher's update adds no line that is off to a file you have.

### Fixed
- Launcher: while the game ran, the count of shaders still to be built could not show: those lines are in `play.log.err` until the game ends, and the launcher read `play.log`.
- With `LARP_OWNED` set, the log wrote the IDs of your owned add-ons on a line that problem reports did not strip. The log now writes only how many there are, and reports strip them from older logs too.
- Check this PC no longer asks an RTX 20 or older card to turn on Resizable BAR, which it does not have.
- The diagnostics build (`--features diagnostics`) compiles again.
- A shader no longer fails over its cache: a half-written file left by closing the game during a build, or an antivirus program holding an entry that was just written, is passed over. Where the cache cannot be written at all, the error now says where and why. Nothing is built again.
- With "Dynamic texture budget" on (or the 8 GB memory preset, which turns it on), a full texture pool while the game loads an area is now lent room, as with a budget lowered by hand, not refused. A refused hand-out could end the game with `0x80000003`.
- A graphics driver crash that could come with explosions: the game's program that prepares particle sprites can ask the card for more work than it finishes before Windows resets it. Such a dispatch is now cut to what the other work of this kind is held to (`LNX_PARTICLE_CAP=0` leaves it as the game made it). Found by the Vodka Continued project; not confirmed here in the game.
- Pressing Shift five times while playing no longer brings up Windows' Sticky Keys question over the game, and the same goes for Filter Keys and Toggle Keys. The three shortcuts are off only while the game is in front; a feature you use is left alone, and nothing is saved in Windows (`LNX_STICKY_KEYS=0` leaves them on).
- A save is no longer lost when an antivirus or a backup program has the save folder open for a moment: the game tries again for about a second (`LNX_SAVE_RETRY=0` for one try). An old copy that cannot be cleared at once no longer makes the save fail to load.
- With a Chinese, Japanese or Korean keyboard, the input method's box no longer opens over the game and takes the keys (`LNX_IME_BLOCK=0` leaves it). Other programs keep theirs.
- A crash (`0xC0000005`, read `0x28`) when the game asks a part of something in the world that is already gone: the part is now passed over (`LNX_CHILD_GUARD=0` leaves the game's code alone; build 1.0.2.1 only). The finding is larp-more-better's; not confirmed here in the game.
- On a PC whose playback device the game cannot set up, it stalled and stopped about 15 seconds in (`0x80000003`). It now runs on without sound, and the log says what to try (`LNX_AUDIO_UNLOCK=0` leaves the game's code alone; build 1.0.2.1 only). The finding and the fix are larp-more-better's; not confirmed here in the game.
- Ray-traced lamp shadows (Medium and higher): dark patches stayed behind moving people and cars, and half lit places could turn into black blocks. The shaders that write and read these shadows disagreed on what one byte means. Not seen in the game yet.
- AMD RX 9000: a ray that hits nothing is no longer asked which triangle it hit, which that driver answers with a crash. AMD RX 6000: a lamp's shadow ray is not traced through something that is no ray tracing structure, which could hang the card in the first frames. Neither tried on such a card.
- Shaders: the difference between neighbouring pixels could be worked out in the wrong place when a loop asked for it, which can show as wrong texture detail.
- Faults of the game's own that end it on a PC (build 1.0.2.1 only; none of them confirmed here in the game):
  - Very busy scenes: room for 40,000 draw records, not 20,000, and no crash when those are all in use (`LNX_BUSY_SCENES`).
  - An overloaded processor: four times the slots for the game's work, at least 16, and a wait instead of a crash when all are taken (`LNX_JOB_SLOTS`).
  - Too many visible objects: what the game has no room for is left out of that frame (`LNX_OBJECT_LIST`).
  - The title screen: a file the game does not find in its tables is no crash (`LNX_TITLE_SEARCH`).
  - Vehicles: a broken memory list is not walked for ever (`LNX_VEHICLE_LIST`). What breaks it was already fixed; this is for any other way.
  - Interiors that are not loaded yet (`LNX_INTERIOR_GUARD`) and missing body parts (`LNX_PART_GUARD`) are passed over.
- A game that has crashed closes by itself, at the latest 15 seconds after its report. Before, it could stay open, not responding (`LNX_CRASH_CLOSE`: seconds, `0` leaves it as it was).
- The phone: photos have no white veil above 30 FPS (`LNX_PHONE_PHOTO`), and the picture does not jump brighter or darker as the phone comes up or goes away (`LNX_PHONE_LIGHT`).
- Glass seen with the camera under water shows what is behind it, not black (`LNX_WATER_GLASS`).
- Without a frame limit the game told its missions it runs at 1,000 FPS, and some waited far too long. They now hear 60 (`LNX_MISSION_WAITS`).
- The crash report called a jump to address 0 a place in our own program. It now says `0x0`.
- A crash some seconds after starting (`0x80000003`), when the game asks one of its memory pools before the pool is there: the game now waits for it (`LNX_POOL_WAIT=0` leaves it as it was; build 1.0.2.1 only). The finding is paales' (Darner), by way of Vodka Continued; not confirmed here in the game.
- A shader that cannot be written to the shader cache (a full disk) is used all the same. Before, it failed.
- The shader cache is kept through edits to its own code and to the translator's comments, so later versions make you build shaders less often. This version still does, once (see Changed).
- The launcher and the log's last block blamed the graphics driver whenever something ended the game at once (`0xC0000409`), and said the card was reset whenever any step on it failed (`0x887A0005`). They now read the log: an error of the program's own, video memory that ran out and a real reset are told apart, and where nothing says what it was, nobody is blamed.
- Five places ended the game without a word when a hook lost its way back. They now write why to the log and the crash log, and give Windows' Sticky Keys shortcuts back first.
- The `memory:` line in the log: a look that Windows did not answer counted as 0 and showed billions of page faults. It is now `unknown`, as is any other figure that is not known.
- Launcher, Check this PC: a folder or file that could not be looked at is no longer passed as clean; an unfinished driver version and dates that do not exist are not read as real ones; a card's driver is found by the card's number, not its name, and is not judged where Windows lists several versions.
- Frame warp: after DLSS 5 had given up, frame warp stayed off and the frame's depth and motion were still copied every frame.
- Frame warp: a missing `nvngx_latewarp.dll` is now said in `play.log`; before, the switch did nothing without a word.
- Small render textures no longer share their memory with larger ones, which could wipe them while the game still read them (`LNX_SMALL_APART`, on; F10 or launcher > Fixes). It took 7 MB of video memory in one run at 1440p. The finding is DarlingLucia's; not compared in the game.

## LNX-xsp 2.1.1 (26 Dec 2026)

### Fixed
- The game closed about a second after starting, with no Direct3D 12 device (error `0x887E0003`): the 2.1.0 package had version 620 of Microsoft's D3D12 files in `bin\D3D12`, and the program needs 621. The package now has 621. Nothing else changed, and no shader is built again.

## LNX-xsp 2.1.0 (26 Dec 2026)
Every change of behaviour has its own switch. After 2.0.0 nothing here builds the shaders again, except two of the far trees' if "Sharper textures with upscaler" is on.

Seen in the game: a plugin's station, picture and small panel, and smooth sun shadows with an upscaler once the game's anti-aliasing is on. Not confirmed in the game yet: the fix for stutters while driving (`LNX_ROWS_FIRST`). The others have run, or passed their tests, without a comparison in the game.

### Added
- Launcher: a Mods page (2.0.0 has it too, without saying so). LNX-xsp can load one plugin of the user's own, `bin\mods\Acheron.dll`; the page lists what it can do and sets what is on from the start. No plugin is in this repository or in a package, and without the file nothing is loaded or changed (`LNX_MOD_MENU=0` keeps it from being loaded). See [plugins.md](plugins.md).
- Plugins can show pictures from the user's own copy of the game or from a file, a second panel beside their menu and a small one low on the left, and put a picture of the user's in place of one of the game's textures. No file of the game is changed.
- Launcher: a Photos page (Help & tools) with the photos taken with the phone in the game, each shown once, to look at and to export as `.jpg`. The game's files are only read.
- Launcher: a colour wheel for the light bar of a DualShock 4 or DualSense (Settings, Controls), shown while one is connected. The controller lights up in the colour while you pick it. The choice is the `LARP_DS_LIGHTBAR=RRGGBB` line of `bin\extra-env.txt` (`off` leaves the bar alone).
- The stutter recorder names the game's own background work (`game_jobs`) and says how long Reflex held each long frame. `LNX_STUTTERS_WHO=1` (off by default) also writes what every thread did in the middle of a stutter to `stutters.stacks.txt`. `LNX_JOB_TIME=1` (off by default) says in the log which of the game's jobs its main thread was waiting for.

### Fixed
- Stutters of 15 to 80 ms while driving into new places: a small table the game reads from a texture was fetched back from the graphics card, and the game's other background work stood waiting for it. The layer already had the same bytes in memory and now uses them (`LNX_ROWS_FIRST=0` for the old way). Not confirmed in the game yet.
- A crash as the first frames were drawn: a routine of ours placed in the middle of one of the game's functions was called with an uneven stack. Every such routine now gets an even one.
- Sun shadows are no longer ragged and grainy with DLSS, FSR or XeSS when "Temporal anti-aliasing" is 0 or "Skip the game's TAA" is on: both are ignored while an upscaler runs, because they stopped the camera jitter and the moving shadow noise it needs. Without an upscaler, 0 still turns it off (`LNX_TAA_GUARD=0` for the old way).
- A full queue of recording work waits for room instead of losing an entry, which froze the game until its watchdog closed it about 30 s later (`LNX_RECORD_QUEUE=0` for the old way). The log says how full the queue gets.
- After a graphics driver crash (lost device), the next start deletes the compiled pipelines written in the 3 minutes before it and builds them again, so that a bad one cannot crash every start (`LNX_CRASH_CLEAN=0` keeps them). Nothing else in the cache is touched, and never the saves.
- The light bar goes back to the colour you chose when the police lights are over, not to a dark blue (`LNX_PAD_COLOUR_KEEP=0` for the old way).

### Changed
- Far trees get the same sharpness as the rest with "Sharper textures with upscaler": their shaders carry a texture filter of their own that the setting did not reach, and one finer level of their pictures is loaded (`LNX_FAR_TREES=0` turns it off). Only the far trees' two shaders are built again.
- "Sharper textures with upscaler" (`LARP_MIP_BIAS=auto-soft` or `auto`) now does something: the game makes nearly all its samplers before the upscaler starts, so the bias was 0. It goes by the settings' render scale until then (`LNX_MIP_BIAS_EARLY=0` for the old way). Still off unless chosen; no shader is built again.
- Launcher: four places now (Play, Settings, Mods, Help & tools).

### Removed
- The `.cmd` files, which the 2.0.0 package still has, and the scripts only they used (`menu`, `configure`, `fix-gpu`, `report-issue`, `send-logs`, `shaders`, `share`).

In the 2.0.0 package but not in 2.1.0: the licence of every library put into the package, and the Low-end PC preset as the suggested one on a GeForce GTX.

## LNX-xsp 2.0.0 (24 Dec 2026)
Handed on privately. Every new fix has its own switch, named with it or under F10 and the launcher's Settings. The first start builds the shaders once.

### Added
Picture:
- Water, glass and reflections: textures the game discarded read as zero, as on the console, so no more white patches (`LNX_ALIAS_ZERO=0` off); water and reflection programs keep the console's exact multiply (`LNX_WATER_EXACT=0`, `LNX_REFLECT_EXACT=0` off); the faster multiply no longer loses values that are not finite (`LNX_NEAR_FOLLOWS=0` off).
- Shadows on 16-bit depth are scaled as they should be: no speckles or black lines (`LNX_D16_BIAS=0` off). Hair has its own shadow in the sun (`LNX_HAIR_SHADOWS=0` off).
- Sharper surfaces seen at an angle: anisotropic filtering, 8x or 16x (`LNX_ANISO`, off by default), and an automatic texture detail bias that works.
- Textures that lost their finest level are repaired and kept whole (`LNX_MIP_REPAIR=0` off).
- No rings on the road under headlights. Six replacement shaders their authors withdrew are no longer used.
- Raw reflections (`LNX_RAW_REFLECTIONS`, off by default): ray-traced reflections at full size, cleaned by DLSS Ray Reconstruction.

Smoothness and input:
- Frame warp (`LNX_FRAME_WARP`, off by default): the picture is turned to the newest camera position right before it is shown. Needs an RTX card and NVIDIA's `nvngx_latewarp.dll` in `bin\dlss` (not shipped). Not together with frame generation.
- FPS mode (`LNX_FPS_MODE`, off by default): fewer people and cars, cheaper reflections and local shadows.
- Frame pacing (`LNX_FRAME_PACING`, off by default): even frames where the cap is not reached.
- Intel XeSS as an upscaler (untested; needs Intel's `libxess.dll`, not shipped).
- The first use of a pipeline is taken one at a time, around an NVIDIA driver fault (`LNX_FIRST_BIND_LOCK=0` off), and streaming reads in the order the game asked (`LNX_STREAM_FIFO=0` off).
- Shaders are built on all processor threads (`compile_threads` sets fewer).
- The light bar of a DualShock 4 works like the DualSense's, and colours fade.
- A stutter recorder names the most likely cause of each stutter in the log (`LNX_STUTTERS=0` off).

Memory:
- "Fit video memory" (F10, on by itself for cards under 10 GB): less empty space held on the card, and only while the game stays over its video memory, distant textures drop one level a little nearer than usual; the nearest keep full detail (`LNX_VRAM_FIT=0` turns it off).
- The log says once a minute, and at exit, who holds the RAM: the title, the layer, the graphics driver, D3D12, and what nobody names (`LNX_RAM_REPORT=0` turns it off). Report only.
- Save video memory (`save_vram`, off by default): small buffers and geometry are packed tighter. Loading is slower for it.
- A target for the card's memory: `LNX_CARD_TARGET_PCT` (percent of the budget) or `LNX_CARD_CAP_MB`.

The launcher and the menus:
- F10, F9 and the shader progress are drawn anew.
- The launcher does what the `.cmd` files did, and is what a package starts from (`LNX-xsp.exe`): folders, a safe start, a start with a detailed log, the intro video, the ultrawide mod, checks and fixes for this PC, the NVIDIA driver setting, when shaders are built and how long is left, settings as a file, a summary of each run, and problem reports.
- Launcher: a key bindings page, and help.
- Launcher: moving the shader cache copies every file and compares it with the original before the old one is removed. A stop or a fault leaves the old cache in use. A folder that already holds a cache can be used as it is.
- `launcher/package.ps1` puts a Windows package together, with the licence of every library in it, and checks that nothing private is in.
- Launcher: on a GeForce GTX the Low-end PC preset is the suggested one (FSR, no ray tracing).

### Changed
- Less RAM: memory the program freed after a load, and upload heaps that stand empty, go back to Windows instead of being held (`LNX_HEAP_TIDY=0` for the old way).
- Less RAM: shaders are kept compressed in memory once the start has made its pipelines, and unpacked when one is needed again (`LNX_SHADER_PACK=0` keeps them plain). Nothing goes to disk.
- Less RAM: the start makes only the fade variants of pipelines that were really drawn in earlier runs, not one for every pipeline that could need it. A new one is made when it is first drawn, then kept and remembered (`LNX_DRAWN_VARIANTS=0` for the old way).
- F10 and the launcher have the same six sections: Basics, Picture, World & light, Speed & memory, Controls, Fixes. Basics opens with the most used settings, each category says what is in it, and the settings most people change come first. Every setting is still there.
- F10: F finds a setting by typing. Left/Right goes to the next category, Tab, Page Up/Down or LB/RB to the next section.
- Launcher: three places (Play, Settings, Help & tools), a Back button, and a search over settings, keys and tools.
- Going to another page or category is a blade passing over it (0.24 s; the next page can be picked at any moment). With Windows' animation effects off, F10 changes at once and the launcher fades. In F10 the blade only copies pictures already drawn.
- The launcher needs the Microsoft Edge WebView2 Runtime (part of Windows 11), and says so if it is missing.
- `launch.ps1` asks nothing any more, and reads the game's program and title ID from its `MicrosoftGame.config`. The NVIDIA driver setting is looked at by the launcher, which says what it changes before Windows asks for administrator rights.
- A safe start renames another mod's `bin\dxgi.dll` to `dxgi.dll.off` instead of deleting it.
- The `.cmd` files are still there for a PC where the launcher does not start. `play-safe.cmd` starts as a Series S, and `play.cmd` asks for the folders if they were not chosen yet.
- The log names the release (2.0.0), not the inner version.

## LNX-xsp 1.2.0 (16 Dec 2026)
Every change has its own switch.

### Added
- `LNX_DLSS_NR=1` (experimental, off by default): DLSS 5 Neural Rendering (NVIDIA NGX feature, RTX 50) over the finished picture, from the frame's depth and motion vectors; also when the picture is drawn (speckle filter, exposure). Needs the DLSS upscaler, frame generation off, SDR, and NVIDIA's `nvngx_dlssnr.dll` in the DLSS model folder (not shipped). Learned from Vodka's NR module, written our own way.
- `LNX_DLSS_NR_INTENSITY` (0..1): DLSS 5 strength; F10 "DLSS 5 strength" low/medium/high/full.
- `LNX_DLSS_NR_SCALE` (1, 0.75, 0.5): DLSS 5 working size; below 1 the model runs on a smaller copy and its change of light is laid on the full-size picture. F10 "DLSS 5 quality" full/balanced/fast.
- `LNX_TEX_BLOCK_MB=<8..256>`: the streamed textures' heap size apart from `LARP_TEX_PACK`, so small heaps go with `tighter` packing too (the 8 GB preset left 64 MB heaps). Shipped at 32. Idea seen in SHADDER, written our own way.
- F10: an Upscaling tab (upscaler, mode, sharpening, DLSS model, TAA, frame generation, DLSS 5).

### Changed
- F10: a switch left at default shows its value (`default (on)`), not "extra-env.txt"; switches read at the start say "next start". The ray tracing tab is "RT".

## LNX-xsp 1.1.0 (15 Dec 2026)
Every change has its own switch. The new `LNX_` ones are on in the shipped `bin/extra-env.txt`; delete a line (or put `#` in front) to turn it off. The first start compiles shaders once.

### Added
- `LNX_GPU`: picks the graphics card on PCs with two (`fast` = the high-performance one, a number, or part of its name). Unset = Windows' default, as before.
- LNX-vram: texture heap holes measured (`LNX_VRAM=report`) and compacted (`LNX_VRAM=1`): textures move out of near-empty heaps so whole heaps can be released; only heaps whose textures can all move are drained; the governor also counts what compaction could free. `LNX_VRAM_CALM=1` compacts only near or past the budget.
- `LNX_LIST_PRIORITY=demand`: list translators run above normal priority only while a submission waits for them.
- `LNX_RAIN_FIX=1`: falling rain in free roam (drops, wet ground); `LNX_RAIN_FIX=full` also points dry wet-weather presets at their rain preset (streaks, rain sky).
- `LNX_COPY_SYNC=1`: one global barrier before the card copy of constants the title's shaders wrote (particle counters), so the copy reads finished values. Idea seen in Vodka 0.7.4, written our own way.
- `LNX_EXPOSURE_GUARD=1` (off by default, experimental): the CPU's reads of small float targets (exposure values) see only finite values of a copy that has run; each case is logged.
- `LNX_RT_OFF_FREE=1`: with ray tracing off, no bottom-level structures are built (about 50 MB).
- `shaders.cmd`: whether the next start compiles shaders, and progress while it runs.
- Launcher: a warning when Re-BAR is off on NVIDIA cards.
- `LNX_` names are accepted for every `LARP_` switch.

### Changed
- Memory presets (8 GB, 12 GB) no longer turn on `LARP_DYNAMIC_VRAM`: it blurred cars and nearby textures two levels for about 100 MB, with the same FPS without it. The release's `extra-env.txt` sets it off; LNX's own `LNX_VRAM` stays on and never lowers detail.
- The switches 1.0.4 and 1.0.5 shipped in `extra-env.txt` are built-in defaults now (each takes `0` as off).
- Three swap-chain back buffers by default.
- Low RAM: trim turns on with Memory Saver, and spare upload arenas are let go at once.
- Cold title-memory copies leave the card while it is over budget.
- F10: the frame generation queue lock says it also cuts idle time.

### Fixed
- Water: colored dots at waterlines (missed rays in the water resolve's fallback taps are rejected).

## LNX-xsp 1.0.5 (15 Dec 2026)
Every change has its own switch; the value shown turns it off (or on, where it says so).

### Added
- Vodka 0.7 shader optimizer passes (`bitcode/opt.rs`): integer bounds and cast chains (128), native idioms (1024), select-side guards (2048), reads reused across dominated blocks (8192), on by default as `LARP_SHADER_OPT` bits (`LARP_SHADER_OPT=127` for the old passes only). Wide loads and wave scans (4096) are in but off by default. Float algebra stays off.
- Vodka 0.7 loop shaping for vkd3d-proton on Linux (`LARP_LOOP_SHAPE=1`, off by default).
- 13 of Vodka 0.7's replacement shaders in `shaders/replace` (hair, clouds, fog, foliage G-buffer, volumetric march) (`LARP_VODKA_SHADERS=0`); `LARP_SHADER_SKIP=hash,...` skips any replacement.
- libdeflate 1.27 for zlib data (`crates/larp-deflate`; `LARP_INFLATE=zlib-rs` for the old one).
- Fast BC7 packer (`LARP_BCPACK_BC7=fast`, off by default), checked byte for byte against the scalar one.
- F10 menu in Spanish, Portuguese (Brazil), German and Italian. The menu font draws ñ ã õ ò ì ß ¿ ¡ and their capitals.
- Launcher: stops with a message when started from inside the zip; a hint when game files look modded; crash logs are kept; F10 shows when an update is out; the F9 panel and the compiling screen are translated.

### Changed
- `nvidia-profile.ps1` says why the driver setting is missing (no profile, wrong value, or not kept after saving: NVIDIA App optimize, antivirus) and gives the manual fix.
- F9 "hitches /min" counts frames over twice the mean of the 8 frames before them, not the minute's median (`LARP_HITCH_GLOBAL=1` for the old count).
- play.cmd: Series S at 1920x1080 is the default when you press Enter.

## LNX-xsp 1.0.41 (14 Dec 2026)

### Added
- F10 menu in French and Romanian: F10 > Settings > Menu language (english, french, romanian; saved in options.ini as `menu_language`). Texts are in `crates/larp-gpu/src/overlay/lang/*.txt` (English where a line is missing). The menu font draws é è ê ë à â ç î ï ô ù û ü œ ă ș ț and their capitals.

### Fixed
- The stream loan (the 8 GB teleport freeze fix) and `LARP_STREAM_FOLLOW` no longer overwrite each other's pool budget: the follow step waits while a loan is out, and a loan is paid back down to the budget the follow step set.
- `LARP_HEAP_TIGHT` reads a flag set at the card memory check instead of taking its lock on every heap free.
- F9 "hitches /min" no longer copies and sorts the last minute of frames on each draw.
- Unit tests for the loan math.

## LNX-xsp 1.0.4 (14 Dec 2026)
Every change has its own switch; the value shown turns it off (or on, where it says so).

### Added
- MVFG frame generation (LarpCity 8f9b63f): the layer's own, from motion vectors, on any card, up to 4x. F10 > Frame generator: mvfg (`LARP_FRAME_GENERATOR=mvfg`).
- F9 panel: "CPU (game)" (the game's share of all cores), "limited by" (GPU or CPU / sync, from the GPU's load) and "hitches /min" (frames over twice the median in the last minute).
- F10 > LNX fixes: Dynamic texture budget (`LARP_STREAM_FOLLOW`), Halo and outline fix (`LARP_ALIAS_OVERLAP_LIMIT`, off by default: costs 0.5-0.9 GB). F10 > Settings > Game language (`LARP_GAME_LANGUAGE`, from Vodka).
- Decoded zlib cache for zoom (`LARP_INFLATE_CACHE_MB`, 256; Vodka 0.6.x).

### Changed
- Ray tracing structures are built with `PREFER_FAST_TRACE` by default (MiniXS 2.2, #5498; `LARP_RT_FAST_TRACE=off`).
- 8 GB cards: an emptied card heap goes back at once when use is past the target on a card under 9 GB (MiniXS 2.2; `LARP_HEAP_TIGHT=0`); empty card heaps go back when over budget by more than 1 GB (`LARP_FREE_EMPTY_OVER_GB=0`); 32 MB texture heaps on a card under 10 GB or with under 4 GB left (Vodka 0.7.0; `LARP_TEX_PACK_AUTO=0`); game-data copies held under 72% of the budget (`LARP_PLACE_LINE=72` in `bin\extra-env.txt`).
- Empty heaps are released on a worker thread (`LARP_HEAP_RELEASE_THREAD`), texture read buffers are reused (`LARP_MIPS_READ_POOL`) (Vodka 0.6.x).
- Mouse raw input on its own thread (Vodka 0.5.3; `LARP_MOUSE_RAW_THREAD=0`).
- The menu takes input while startup pipelines are made (Vodka 0.6.3; `LARP_MENU_INPUT_EARLY=0`).
- DLAA renders the output's own size (1080, not 1072 lines; Vodka 0.6.3).
- The startup pipeline memory guard also watches free physical RAM and drops to one worker under 1 GiB (Vodka 0.7.0; `LARP_PIPELINE_PHYS_GUARD=0`).
- LarpCity perf: table fill region checks batched (#5409), mip lock released before reading upload memory (#4448), zero-lock TLS cache for subrender (#2697).
- Everything visible says LNX-xsp: window title, F10 header, menu background picker, launcher banner and launch check.

### Fixed
- Squares of sunlight on the ground: the sun shadow tile count shader is replaced (LarpCity #4602).
- Cascade shadows: the tile list is read and marked as R32_UINT words (LarpCity #6313).
- Grainy columns or blocks in local RT shadows: allocations reuse the ballot that reserved the slots (LarpCity #3958, via Vodka 0.7.0).
- A freeze when the stream pool is full while the game waits for streaming (after a teleport): the budget is lent in that pause and steps back after (MiniXS 2.2; `LARP_STREAM_LOAN=0`; only with a lowered stream budget).
- A translator panic fails one shader instead of stopping the pipeline worker and its waiters (LarpCity #1586, core part).
- An outside close (End task, taskkill) ends the game cleanly (Vodka 0.7.0; `LARP_CLOSE_EXTERNAL=0`).
- Shoreline fringe (`LARP_SHORELINE_FIX`, Vodka); CPU fence waits never start the device.
- LarpCity stability: RT meshlet bounds and NaN vertices (#2004), Through layout validation (#1998), 3D slab mips (#3845), BVH prebuild null guard (#4927), a placed-buffer heap refused for lack of memory tried again after 2 s (#4620, `LARP_HEAP_OOM_RETRY`).

### Not supported
- GTX cards (1050, 1060, 1660 and others): no ray tracing or mesh shaders. An RTX 20 series or newer is needed.

## LNX-xsp 1.0.3 (11 Dec 2026)

### Added
- F9 panel: an "upscaler" row (DLSS, DLSS RR, FSR or native, with the render scale), "RAM (commit)", "VRAM used" and "aim / budget" rows.
- F9 panel: when VRAM used is over the system's budget, the rows turn red with "OVER BUDGET BY" the amount, the largest pool and "lower textures or res".
- `LARP_TEX_PACK` (F10 > LNX fixes > Texture memory packing): `off` (default), `blocks` (32 MB texture heaps instead of 64 MB) or `tighter` (the allocator's best-fit strategy, `ALLOCATION_FLAG_STRATEGY_MIN_MEMORY`). Measured on an 8 GB card at the same spot: off 1% low 23 fps, longest frame 54 ms; tighter 15 fps, 95 ms; blocks 13 fps, 143 ms; at most about 30 MB saved. Kept for testing; leave it off.

### Changed
- F9 panel: "heaps' free space" is now "reserved, empty", and "named by no pool" is now "driver, DLSS, other". The last row shows the LNX-xsp version and the Gimzzy base.

## LNX-xsp 1.0.2 (11 Dec 2026)
The first release with a Windows package. The first start compiles every pipeline at the menu.

### Added
- F10 > LNX fixes: every switch of `bin\extra-env.txt` as an option. Default keeps what the file says; on or off wins over it, at the next start.
- F10 > Picture > Upscaler mode > native (DLAA): DLAA with DLSS, native anti-aliasing with FSR. The DLSS code already took a ratio of 0.98 or more as DLAA; the menu did not offer it.

### Changed
- F10: the "Untested" tab (the game's own quality settings) is split into Shadows, Lighting, Textures, Detail, Water, Ray tracing and Engine, on a second row of tabs. `graphics = ultra`, `performance` and `low` still set all of them, and an existing `settings.ini` keeps its values.

### Docs
- README: a Performance section (Series S and Series X profiles: FPS, 1% low, VRAM, RAM, crashes), added after the release.

### Fixed
- Squares in the sky while the camera turns: typed buffer views reach 4 KiB past their last element (still inside their copy), so the fog's ray-tile list keeps the 80 entries it writes past its view in open sky (`LARP_VIEW_SLACK=0` turns this off). From LarpCity (e9ff69c, #5522).
- A shadow copy is registered for card uploads before other threads can find it; a write in between was never sent to the card. From LarpCity (1af474e, #5561).

## LNX-xsp 1.0.1 (11 Dec 2026)

### Fixed
- Saves: a version whose manifest was cut short (a crash or power loss while saving) is not taken as complete. Each save version also gets a `blobs` file with its blob count, written before the manifest; a version whose count does not match is passed over and the last complete one is read (`LARP_SAVE_BLOB_COUNT=0` turns this off). Versions saved before this have no count and read as before. From LarpCity (aa24b01, #5264).
- Frame generation: DLSS-G is given the back buffer's part the picture fills (all of it: the picture is stretched, with no bars) as a `kBufferTypeBackbuffer` tag (`LARP_SLFG_BACKBUFFER_TAG=0` turns it off). From LarpCity (8f2fc93, e3bf530).

- `launcher/bin/extra-env.txt` is in the repository now: 1.0's `.gitignore` left it out, so a launcher folder made from `launcher/` had none of the fixes the README lists as on.

### Changed
- The shipped `bin\extra-env.txt` turns on `LARP_SAVE_NEWEST=1`: the newest complete save version is read and only older ones are removed, instead of reading the newest whatever its state and removing every older one.

## LNX-xsp 1.0 (Gimzzy Larp V4.5.2 + fixes)
LNX-xsp is now this fork. The VIctory-based code that was here is on the `deprecated` branch.
The first start compiles every pipeline at the menu. Use a new shader cache folder.

### Added (each behind its own switch; the shipped `bin\extra-env.txt` turns on the tested ones)
- List calls are recorded and translated on worker threads (`LARP_DEFER_LISTS=1`, from Vodka). In a 5.5-hour test: no crash, smoother play.
- Tiled shadows as lane pairs, against square and 16x16 stair-step shadows on NVIDIA (`LARP_TILED_SHADOWS=pairs`, from LarpCity).
- Tiered video-memory residency priorities: frame targets stay in VRAM, cold memory leaves first (`LARP_RESIDENCY_TIERS=1`, from LarpCity).
- Frame generation: one graphics-queue submit or present at a time, against a driver crash (`LARP_GRAPHICS_QUEUE_LOCK=1`, from LarpCity).
- Streamed texture detail follows VRAM pressure: one or two levels lower while the card stays full, back when there is room (`LARP_DYNAMIC_VRAM=1`, after MiniXS).
- Texture LOD bias from the upscaler's render scale (`LARP_MIP_BIAS=auto-soft`, `auto` or a number; from Vodka). Off: not tested in game yet.
- F9 full view: why DLSS frame generation is off while it waits.
- The launcher reads the game's executable and title ID from its `MicrosoftGame.config`.

### Fixed
- NaN guards in three replacement shaders (colour grading, projected decals, decal classify): no purple dots or outlines (from upstream larp by way of Vodka).
- Frame generation: the reason it is off is logged, and it starts again after menus and maps (`LARP_FG_WHY=0`, `LARP_FG_RESUME=0`). Streamline's out-of-VRAM warning no longer counts as a failure.
- No "stock ran dry" copy error at startup: the copy-slab worker runs above the pipeline compilers while the game is held at its menu (`LARP_SLAB_HOLD_PRIORITY=0` keeps the old priority).
- Streamline's three harmless startup warnings are logged at debug level (`LARP_STREAMLINE_QUIET=0` keeps them as warnings).
- Ten crash and race fixes from LarpCity (each commit names its source): descriptor `Shifts` keeps its resource alive; removed shadows are retired outside the buffer lock; streamed windows can no longer be read torn; twin copies and `HostTexture` subresources are clamped to the texture; table fills guard zero-length writes and order their stores; stream shader bytecode is read unaligned; async completions keep their queue and callback; read-lock unlocks no longer drop a write lock; copy-backs check their footprints.

Ported from Vodka (skuza-oss), LarpCity (larpcity/larp) and MiniXS (Androtim), all GPL-3.0.

## Gimzzy Larp, unreleased after V4.5.2
The first start rebuilds the shader cache once.

### Added
- Mouse and keyboard at the wheel: W and S are gas and brake, Space is the handbrake (`KeyboardDriving = 0` in `bindings.ini` or `LARP_KEYBOARD_DRIVING=0` turns it off).
- F10 has a Quit game button.
- F10 > Misc > Field of view: 10% to 300% of the game's own, typed or with Left/Right (`LARP_FOV`).
- A warning on screen when the PC has under 2 GB of memory left to give (`LARP_MEMORY_WARNING=0` turns it off).
- The screen is kept awake while the game runs (`LARP_KEEP_AWAKE=0` turns it off).
- A memory line in the log when the frame rate falls apart (`LARP_MEMORY_WATCH=0` turns it off).
- `LARP_KEPT_TIERS=1`: kept textures are dropped finest level first (off unless set).

### Changed
- New settings start with ray-traced local shadows high (less glow in hair). An existing `settings.ini` is left as it is: change it in F10.
- Release packages leave `LARP_F16_NATIVE` off, as before V4.5.2. It is not shown to cause anything: a report of smoke and black floor patches was clean with a fresh shader cache either way.
- Sound decoding is back to how V4.0.4 did it, against clipping.
- Large textures are untiled on several threads (`LARP_DETILE_THREADS=1` for one).
- Less video memory on some NVIDIA drivers: render targets are placed where the driver takes extra memory for committed ones, and render targets stay on the card first; a smaller texture reserve on cards under 14 GB.

### Fixed
- Broken car reflections at global illumination high and ultra (from Nerr 5.1). Not yet confirmed in game.
- Shader compiling waits when the PC is nearly out of memory (`LARP_PIPELINE_COMMIT_GUARD=0` turns it off; from vodka).
- Launcher: a crash from running out of memory says so, instead of blaming the graphics driver.
- Launcher: turning ultrawide off removes the mod's `dxgi.dll` again.
- DLSS and Ray Reconstruction get the game's reactive mask (fog, particles), against striping in moving fog (`LARP_DLSS_REACTIVE=0` for the old way). From the Atlas Package's Loom. Not yet confirmed in game.
- A quick key or mouse press between two reads of the game is no longer lost.
- Dark squares on sunlit ground with soft shadows.
- A crash in AMD's shader compiler (`amdxc64.dll`); not yet confirmed on an AMD card.
- Launcher: the leftover `-Precompile` switch of `launch.ps1` is gone. It ran `larp.exe precompile`, a command `larp.exe` does not have (`precompile.cmd` was already removed).
- The full-warm stamp (`shaders-ready.txt`) now reads the replacement shaders from the folder they are loaded from (`LARP_SHADER_REPLACE`, or the build tree's `target\shader-replace`), not only from `shader-replace` beside `larp.exe`. With `LARP_WARM=auto`, a changed replacement in a source build now makes the next start do the full warm again.
- F10 > Keybinds > Put the shipped keys back writes `Y = F, E`, as the package's `bin\bindings.ini` has it. It wrote `Y = F`, so a reset dropped E.
- `launcher/` has the package's `options.ini` and `bin/bindings.ini`. A folder made from `launcher/` for a source build had neither, so mouse and keyboard stayed off (issue #4).
- F10 > Keybinds with mouse and keyboard off also says how to turn it on without the launcher (`LARP_MNK_BINDINGS`), as when `larp.exe` is run straight from a source build (issue #4).
- Launcher: the NVIDIA driver setting is checked at every start again, as the V4.5 notes say, and set again with one administrator prompt if a clean driver install removed it. The 4.5.2 launcher only asked once (`nvidia-asked.txt`).
- Mouse and keyboard: with `keyboard = on` and no `bin\bindings.ini` (a source build, a deleted file), the shipped keys are written there and used. Before, mouse and keyboard stayed off with only a log line (#4).
- Launcher: a game folder with `[` or `]` in its name (as `My Game [Xbox]`) is accepted. configure.cmd said there was no game in it, and play.cmd said there was no game, because PowerShell read the brackets as wildcards.
- Settings: a `settings.ini` saved as ANSI (not UTF-8), as with an accented letter in a comment, is read with those characters replaced. It was read as empty, so the next change in F10 wrote a file of that one value over every other setting.

Includes Atlas Package (Atlas, Mid-Layer, Loom) — GPL-3.0-or-later. Also fixes and ideas from vodka (skuza-oss), Liveleek, LarpCity, Larp City All-in-One, larp-winner and Nerr (GPL-3.0-or-later).

## Gimzzy Larp V4.5.2
The first start rebuilds the shader cache once.

### Known
- Do not use NVIDIA driver 635.05 (the developer driver): it refuses the ray tracing replacement shaders. A normal GeForce driver builds them.
- Some places (shop interiors) can show square blocks in the lighting with local and soft shadows at high.

### Fixed
- A compute shader the graphics card refused at every start on 32-lane GPUs (`eae3498e6553afa8`) now builds.
- Textures are sharper under an upscaler: the game's second mip bias was dropped.
- The linear samplers past the game's own in the sampler heap are no longer overwritten by point samplers.
- Less ghosting on fast camera turns: the game's limit on the camera's turn between frames, which shortened motion vectors, is taken out (`LARP_TURN_LIMIT=1` keeps it).
- DLSS frame generation: the HUD-less picture matches the shown one when the speckle filter or an exposure offset is on; a camera with non-finite numbers is never given.
- DLSS starts its history anew after a pause or loading screen.
- Frame generation by DLSS and by Skodar is given the game's camera and its move since the last frame, not one standing still: less ghosting of reflections and edges (`LARP_SLFG_MATRICES=0` for the still one).
- One-time character and lighting bake draws wait for their shader instead of being skipped.
- A 12-byte buffer view in the first lines of the fed heap is no longer left empty.
- Audio: two XMA decoder fixes (a packet without a frame start; a possible endless loop), phone call audio (rate conversion).
- Signed 32-bit add and subtract set the overflow flag; ray queries start at zero or later.
- Saves and settings are kept in `%APPDATA%\GimzzyLarp\data` also when `larp.exe` is started without a launch script. Saves in `%LOCALAPPDATA%\larp\data` are copied there on the first start (the old folder is left as it is).
- A crash at 4K with every quality option at ultra (alias pool too small).
- Freed staged descriptors are cleared before their slots are used again; the card memory budget check can no longer be passed by two threads at once; an empty shader cache file left by a crash is rebuilt.

### Changed
- Updated the Windows launcher guide to match the shipped commands and explain how to use them from a source build.
- Moved the tutorial, changelog, copyright notice and third-party notices into `docs/`.
- The NVIDIA driver profile made for the program is named `GIMZZY`.
- New settings start with: 30 fps cap with 2x frame generation, soft shadows low, RT local shadows low, RT dynamic shadows off (the high ones showed square blocks). An existing `settings.ini` is left as it is.
- Each new shader is compiled once on a cold start, not by several workers at the same time (LarpCity #4434).
- Recording tasks run longest first (`LARP_RECORD_ORDER=0` for the old order); root signatures are kept between runs.
- Ray tracing uses Shader Model 6.10 triangle positions where the driver offers it (`LARP_SM_6_10=0` turns it off).
- Direct3D 12 Agility SDK 1.621.
- The package turns on `LARP_SLFG_MATRICES=1` (no flicker on car bumpers and wheels with frame generation) and `LARP_F16_NATIVE=1` (shorter 16-bit float conversion with identical results) in `bin\extra-env.txt`.

Includes fixes and ideas from LarpCity, larp-winner, SAS, harp, larp-frontier, mythical, larp-amd and homie larp (GPL-3.0-or-later).

## V4.5.1 (test build)
Xbox Series files, build 1.0.2.1. Windows 10/11. NVIDIA RTX 40+ is the tested card.

### Fixed
- Show the same release version across the overlays, size the compact F9 panel to its label, and keep the F10 Restart button clear of the title.
- Honor DLSS frame generation settings up to 6x when Streamline reports support.
- Correct HDR menu colors and expose HDR calibration and effective luminance values in F10.
- Sun and local-light shadow masks now translate exactly on 32-lane GPUs (the wave64 "fold" in `larp-shader`). Fewer blocky 8x8 shadow squares.
- Reciprocals that feed a rounding are rounded correctly, so SSR reflections on water, boats and glass stop resolving in 4x4 squares (LarpCity #3251). May also help colored edges on water at night.
- Descriptor table lists are rebuilt from scratch when their words or places do not match (a record could be written past the end; LarpCity #3844).
- Rectangle draws check their vertex range in 64 bits, so a wrapped range is refused.


### Known problems
| Problem | What helps |
|---|---|
| Blocky floor shadows in some rooms (sun through windows, lamps) | `rt_local_shadows` medium or low |
| Flicker in some shops | none yet |
| Memory grows in long sessions | restart after a few hours |
| Water edges at night | being checked |

### Notes
- Expanded the README with first-run instructions, a feature reference, and troubleshooting.
- Shaders recompile on the first start (15 to 25 minutes). Wait at the compile screen.
- Reports go through `report-issue.cmd`. In this public build it saves a zip next to the game instead of posting it.

## V4.5
- `play.cmd` starts at once. `play-settings.cmd`, `report-issue.cmd`, `configure.cmd`.
- F10 menu: DLSS/FSR, frame generation, Reflex, fullscreen, fps cap, texture cache, key rebinding.
- Button icons: `off` is now `xbox`.
- Black floor patches and hair shadows fixed; sun cascade shadows restored.
- Background pipeline compiling, driver cache trimmed from RAM, mimalloc, per-thread DirectStorage.
- The NVIDIA crash-fix setting is checked at every start and re-applied (one admin prompt) if a clean driver install wiped it.

## Older
V4.0 to V4.0.5: a fork of larp with keyboard and mouse, DLSS and frame generation options, ultrawide and first person view.
