# The second engine (experimental)

LNX-xsp can start the game with another engine, LNX-native, made from the "Native" engine of the port Mandy ([where it comes from](../native/README.md)). Our own engine, LNX-legacy, stays
the usual one. Nothing of LNX-native is looked at unless it is asked for.

## Choosing it

In the launcher: Play, Engine, `LNX-native (experimental)`. That is the line `LNX_NATIVE=1` in `bin\extra-env.txt`. A safe start does not read that
file, so it always uses LNX-legacy.

If LNX-native cannot play (a file is missing, another version of the game, a card that lacks something, too little room on the drive), LNX-legacy
starts instead, and one line in the log says why: `LNX-native: not used: ...`. A game that already began and then crashed is not started again.

## Where it keeps its files

| | LNX-legacy | LNX-native |
|---|---|---|
| Cache | the folder chosen in the launcher | the same name with `-native` behind it |
| Saves and settings | `data` | `data-native`, beside it |

The first time, the saves are copied to `data-native`; the settings are not. A folder in one of our own is refused.

## Your saves

Your progress goes along to whichever engine you pick. Each still has a folder of its own, and before a start the two are made alike:

- If only one was played since they last had the same saves, the other gets a copy of its saves.
- If both were, or if nobody knows yet, the launcher asks which to go on with and says when each last saved. Until you choose nothing is changed, and
  "Cancel start" leaves it so. A start without the launcher does not ask: each engine keeps its own that time, and the log says so.
- Nothing is merged: one side's saves replace all of the other's (the folders `saves` and `storage`; settings are not touched).

Before any change both sides are copied to `save-backups`, beside `data`, and the copies are compared with the originals. They are in Help & tools, Restore a
save. The newest 20 of these copies stay, and those from a start where you chose stay for good. If the PC or the game stops in the middle of a change, the
next start puts the saves of before back; if it cannot, the game does not start and says where they are.

A restored save, or a game begun anew, counts as the side played last, so it goes to the other engine too. `LNX_SHARED_SAVES=0` in `extra-env.txt`: the two do
not know of each other, as before.

## The first start

LNX-native makes its own shaders from the game's files (one step, then a list of pipelines), which takes long and needs 11 GB free on the cache's
drive. The launcher's Play page shows the step, how far it is and the time left; the log says it too. Later starts use what is there, and
nothing is shown then.

## The game's files

LNX-native runs the game's own code with the game's own checks, so archives that were changed (mods) stop it at the start. For a player whose usual
folder has changed ones, `LNX_NATIVE_GAME_DIR` names another folder with the original files.

## Switches

| Switch | |
|---|---|
| `LNX_NATIVE=1` | asks for LNX-native |
| `LNX_NATIVE_GAME_DIR` | the game's folder for LNX-native |
| `LNX_NATIVE_FOLDER` | where its programs are, if not in `bin\native` |
| `LNX_NATIVE_CACHE_DIR`, `LNX_NATIVE_DATA_DIR` | its own folders |
| `LNX_SHARED_SAVES=0` | each engine keeps saves of its own (above) |
| `LNX_NATIVE_LOADING=0` | the launcher does not show how far the first start is |
| `LNX_NATIVE_MODS=1` | loads `.asi` and `.dll` mods from the mods folders |
| `LNX_LAUNCHER_ENGINE_PAGES=0` | the launcher's pages as they were before: LNX-legacy's settings and presets for both engines, no Custom, and what is chosen there is handed over to LNX-native |
| `LNX_NATIVE_F9=0` | its own frame-rate counter (F3) in the place of our F9 panel |
| `LNX_NATIVE_F10=0` | its own settings menu (F1) in the place of our F10 menu |
| `LNX_NATIVE_LESS_BLOOM=0` | the game's own bloom; without it 60% is taken away (F10, Effects, Bloom). Any part from 0 to 1 can be given |
| `LNX_NATIVE_SPEED_TEXTURES=0` | textures go coarser from 100 km/h on, as in the game; without it they do not while the video memory has room (F10, Textures) |
| `LNX_NATIVE_FULL_SHADOWS=1` | every pixel of the sun's shadows is computed, not one in two (F10, Shadows). Costs frames; how many was not measured |
| `LNX_NATIVE_STICKY_KEYS=0` | leaves Windows its shortcuts for Sticky, Filter and Toggle Keys; without it they are off while the game is in front (F10, Interface) |
| `LNX_NATIVE_ANTILAG=1` | AMD Anti-Lag 2, on AMD cards alone and while frame generation is off (F10, Frames, shown on AMD cards). Never tried on an AMD card |
| `LNX_NATIVE_DRIVER_PROFILE=1` | lets it give itself a profile in NVIDIA's settings (needs a start as administrator) |

It has many more of its own; they are in the documents under `native/engine/docs`. Of `extra-env.txt`, the places of
the DLSS, FSR and Streamline files, the frame generation unlocker, the recording threads and the texture cache on the drive are handed over; what is handed
over so counts before F10, which says so on the row.

## Settings and presets in the launcher

The launcher shows the settings and presets of the engine that is chosen on the Play page. With LNX-native these are the rows of its F10, written to the same
files, so the launcher and F10 say the same. Nothing goes from one engine to the other. Its keys are changed in F10.

| Preset for LNX-native | |
|---|---|
| Main | the one that was measured, on one PC: RTX 5060 Ti 8 GB, 2560x1440, DLSS Performance, rays on, Ray Reconstruction off, Series S, quality high, no cap: about 48 to 66 FPS, 5.5 of 6.5 GB video memory |
| Low, Medium, High, Ultra | made from that one by estimate, by the card and its memory; none was measured |

None turns frame generation on. A preset fills in the settings; they are written on Save, and the files as they were are kept (Help & tools, Files, Copies).

A setting changed by itself, in the launcher or with F10, makes the preset Custom. Custom keeps those settings when another preset is chosen, and choosing it
brings them back. What was changed in F10 is seen when the launcher reads the files again. Each engine has its own Custom, in `presets\lnx-native.ini` and
`presets\lnx-legacy.ini` in the folder of the saves and settings.

## F9 and F10

In the game F9 shows our panel (once: all of it, twice: the rates alone, three times: nothing) and F10 our settings menu, in the place of LNX-native's
own F3 and F1. A key of your own for either (F10, Controls, Keybinds) counts before these.

The rows of F10 are what LNX-native has, under our names where both engines have the same setting. A change goes to its own files in its data folder
(`settings.ini`, `menu_style.ini`, `controls.ini`, `native-settings.ini`), not to those of LNX-legacy, and a line there that only LNX-legacy knows has no row.
Ray tracing, for one, is on unless F10 turned it off here: `ray_tracing = off` in a `settings.ini` that came from LNX-legacy counts for nothing.
Space sets a row back, R the whole page (it asks first), F looks for a word.

- The same as ours: resolution, frame cap, upscaler, frame generation, Reflex, DLSS model, frame warp, HDR, picture effects, and the game's quality settings for
  shadows, light, rays, textures, distance and water.
- Only here: what suits your PC (and measuring it in the game), performance mode, the console, Ray Reconstruction, path tracing, colour looks and tints,
  people and cars in the streets, car detail distance, weather, field of view in vehicles, a cap for all frames with the generated ones, video memory limits, and
  the DualSense, Steam Controller, key and button pages.
- Not here, as it would do nothing: most of our fixes, FPS mode, the memory presets and our other memory settings, shader compile settings, the speckle
  filter, the steadier light and glass, the driving camera, mouse capture, extra sharpening, DLSS 5 quality, strength and layers (it has its own),
  the game's language, and a picture of your own as the background.

## What it does not have

Everything LNX-xsp has of its own is in LNX-legacy only: most fixes and switches of `extra-env.txt` and their settings, the video
memory work, DLSS 5 and frame warp as we made them, the key bindings of `bin\bindings.ini`, plugins, the light bar's colours, the
stutter and memory records, and the game add-ons of `LARP_OWNED`. It has its own answer to some of these.
Its own trainer menu (F4), playing together and Lua mods were taken out: F4 does nothing there.
