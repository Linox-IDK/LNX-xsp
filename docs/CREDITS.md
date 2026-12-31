# Credits

What LNX-xsp owes to others: every outside source of what was added since version 1.2.0 on the main branch, and
where the replacement shaders come from. Older parts are credited in the [README](../README.md#credits), the
[changelog](CHANGELOG.md), the [third-party notices](THIRD-PARTY-NOTICES.txt) and the source files.

Three words are used with care:

- **Taken**: files or code of the other project are in this repository, changed or not.
- **Learned**: the idea, the method or the finding is theirs; the code here was written for LNX-xsp.
- **Used**: a library or tool this program is built with or loads.

Projects are named by the handle they are published under. The licence is the one the project's own files state.
What could not be established is [listed at the end](#not-established), not guessed.

## Projects

| Project | By | Licence | Where |
|---|---|---|---|
| Gimzzy Larp V4.5.2, the base of this program | GIMZZY | GPL-3.0-or-later | [notice](COPYRIGHT-GIMZZY.txt) |
| larp / LarpCity | larpcity and contributors | GPL-3.0-or-later | `larpcity/larp` |
| VODKA | skuza-oss and contributors | GPL-3.0-or-later | `skuza-oss/vodka` |
| Vodka Continued | ClemEsBot1 and contributors | GPL-3.0-or-later | `codefloe.com/ClemEsBot1/vodka-continued` |
| Mandy | MandyFR and contributors | GPL-3.0-or-later | `MandyFR/mandy` |
| Darner | trustno1-coder (TrustNo1) and contributors | GPL-3.0-or-later | `TrustNo1/Darner` |
| Hustler | CoinTosser | GPL-3.0-or-later | `skodar/CoinTosser` |
| Suspect | DKSus17 and contributors; the parts used here come from Coroq and others, named below | GPL-3.0-or-later | `DKSus17/suspect` |
| larp-more-better (LMB, LarpMoreBetter) | larp-more-better, on larp-frontier by CuddlyBlanket | GPL-3.0-or-later | `larp-more-better/larp-more-better` |
| VIctory Bogdy | victory-bogdy | **GPL-3.0-only** | `victory-bogdy/victory-bogdy` |
| PengVIn | PengVIn project (`joshdude/PengVIn`, `lobomfz/pengvin`) | GPL-3.0-or-later | as named |
| vodka-fw, a frame warp patch for VODKA | tomk134 | GPL-3.0-or-later | `tomk134/vodka-fw` |
| reflex2-framewarp-reshade | chasmlol | MIT, copyright (c) 2026 chasmlol | `chasmlol/reflex2-framewarp-reshade` |
| WingVIn, on PengVIn | wingvindev | GPL-3.0-or-later | its Radicle repository |
| SHADDER | shadder6 | GPL-3.0-or-later | `shadder6/SHADDER` |
| tequila | recompdev | GPL-3.0-or-later | `recompdev/tequila` |
| Clancy, Polka, Coroq, Kelvaroq-Resurrectum, DropItLikeItsHot, mythical-larp, VIne-xmem | ka1qux, tomk134, ParkerMcI (DropItLikeItsHot) and others | GPL-3.0-or-later, as Suspect and PengVIn name them | findings only, read in Suspect and PengVIn |

VIctory Bogdy is offered under version 3 of the GPL only. Code taken from it (the frame warp) is therefore under
version 3 only here too, and so is a program built with it, whatever "or later" other files say.

## Taken

### The second engine (`native/`, `LNX_NATIVE=1`)

- **Mandy** `14598e8` (GPL-3.0-or-later): the whole of `native/`, with names changed and what is said in its
  [README](../native/README.md); and the way it is started (`apps/larp/src/native.rs`), changed so that it has folders of its own.
- Mandy made it from **Darner** `b71ed859` by trustno1-coder, and that from **Hustler** by CoinTosser, **larp** by CNF and
  **LarpCity**, and **VODKA** by skuza. In it are also parts of **Tequila**, **PengVIn**, **larp-more-better** and
  **VI-Ultrawide** (MIT), the forms of script functions as ScriptHook by modpapi has them (CC BY 4.0), and others. Who did what is in its
  [notice](../native/NOTICE.md) and in Mandy's own [credits](../native/CREDITS.md). Its trainer, online play and Lua mods, and with them
  the parts of others in those, are not here.
- Its libraries (libopus, libdeflate, mimalloc, fast-bcpack and more):
  [their licences](../native/THIRD-PARTY-NOTICES.txt).
- Added to it from our own engine, with the same sources as there (the tables below): less bloom (VI-Patch by ZiZc3, and Darner), full-size sun shadows
  (DarlingLucia), the Sticky Keys shortcuts (Coroq, by way of Suspect) and Anti-Lag 2 (AMD's header, MIT). The shared saves are ours (`apps/larp/src/shared_saves.rs`).

### Discord status (`LNX_DISCORD_RPC`)

Ours: what is shown is by Linox, and the way to Discord follows an earlier script of theirs. The messages are those of Discord's public RPC.

### Frame warp (`frame_warp`, `LNX_FRAME_WARP`)

Files: `crates/larp-gpu/src/framewarp.rs`, `framewarp/field.rs`, `framewarp/margin.rs` and their tests.

- **VIctory Bogdy** (GPL-3.0-only): the module as a whole. It is close to VODKA's module of the same name; `field.rs`
  is the same in both but for names.
- **tomk134/vodka-fw** v0.7.0-fw4, `02792df` (GPL-3.0-or-later): the camera controls, the mirrored borders
  (`margin.rs`) and the distortion field (`field.rs`), which came with the module.
- **chasmlol/reflex2-framewarp-reshade** (MIT, [notice](THIRD-PARTY-NOTICES.txt)): the online axis calibrator with its
  trust gate, which came with the module.
- **NVIDIA**: the frame warp itself is NVIDIA's `nvngx_latewarp.dll`, not shipped here. The field follows the
  Streamline 2.14.16 programming guide.

Written for LNX-xsp: the wiring to the frames shown, the filled border (`edges.rs`), the steady lead (`steady.rs`)
and the measurements. The three ideas of the steady lead were reached first by larp-more-better and VODKA, both after
tomk134/vodka-fw.

### Less RAM

- **larp-more-better** v0.9.1, `8e9044a` (GPL-3.0-or-later): both ideas, written here on this program's own code. The
  pause of the driver's shader-cache trim while pipelines are made (`drivercache.rs`), and charging the console's
  physical memory as it is first mapped, on by default (`xmem.rs`). The trim itself and the commit on mapping were
  here already.

### Road without rings under headlights

- **VODKA** `1951ae2f` (GPL-3.0-or-later): `shaders/replace/d4f7cbbbf181e452.pixel.hlsl`. Comments were added here;
  the program is theirs.

## Learned

From commit messages and source comments. For anisotropic filtering, the list scratch and the copy heaps these name no
source; our working notes, written before that work, do.

| Feature | From | What |
|---|---|---|
| The title's graphics heap kept at high residency priority (`LNX_TITLE_HEAP_HIGH`) | Vodka Continued, after Darner pull request 1180 by Baphomet | the finding and the fix; here as a tier of our own priorities |
| DLSS model by card and mode (`LNX_DLSS_AUTO`) | Vodka Continued | the rule: K for cards without FP8, else K, M or L by the mode; here the card is told by its PCI device id |
| FPS mode (`LNX_FPS_MODE`) | VIctory Bogdy, after upstream larp #2563 | the idea, the factors and the addresses of the density functions |
| Hair shadow in the sun (`LNX_HAIR_SHADOWS`) | larp-more-better (`hair.rs`, its issue 12) | the finding of the draw flag the shadow hangs on; patched another way here |
| Textures discarded read zero (`LNX_ALIAS_ZERO`, `LNX_ALIAS_ZERO_MIPS`) | larp-more-better and VIctory Bogdy; Bogdy's notice credits larp #6026 and #6271 (aptenstudio, yahiake, mihalij and another) | that such textures must read zero, and mip by mip |
| Which of them need it | PengVIn | its measurements of each class of texture |
| A memory pool asked too early is waited for (`LNX_POOL_WAIT`) | paales (Darner `94172d25ee`, reported by trustno1-coder), by way of Vodka Continued 1.1.3 | the fault, the place and that waiting gets past it; our own code |
| Fewer stops where two halves of a console wave swap values (`LARP_SWAP_STOPS`) | larp-more-better and Vodka | that the stops around these swaps can be left out in part; here a pass of our own that proves it for each one |
| Lamp shadows whose age is kept in the lighting's own picture | DexterZoo (JaxeMaster/Jaxe pull 364) | that the readers need the age; the byte's layout is ours |
| No question about the triangle of a ray that missed (AMD RDNA 4) | slashkeyvalue (vodka-rdna), ddxsuperman, FrancescoGrazioso and Vados2343, by way of Vodka Continued | the crash and its cause |
| Only slots marked as structures are traced (AMD RDNA 2) | larp-amd, by way of Vodka Continued | the mark and the check |
| Lamp shadow rays: reads joined, one look-up a view | ZerefDragnee1l (larpcity/larp pull 3765), by way of Vodka Continued | that it is worth doing there; written anew, and done in the other replacements too |
| Differences between neighbouring pixels stay in their loop | Nik1313132 (Vodka pull 4695) | the fault |
| Cap on the particle sprites' dispatches (`LNX_PARTICLE_CAP`) | Vodka Continued (its issue 17, the fix by samblian) | which program ends in a driver crash during explosions, and that it must be held whether run directly or indirectly; our own code |
| No Sticky Keys question over the game (`LNX_STICKY_KEYS`) | Coroq, by way of Suspect | to turn the three shortcuts off while the game is in front, leave features in use alone, and repair what a killed game left; our own code, watching the window in front |
| A save tried again while another program holds its folder (`LNX_SAVE_RETRY`) | Suspect | that antivirus makes the rename fail, and waiting about a second; our own code |
| No input method box over the game (`LNX_IME_BLOCK`) | larp-more-better | that the box of a Chinese input method takes the game's keys, and that the window needs none; our own code |
| A part that is gone is passed over (`LNX_CHILD_GUARD`) | larp-more-better (`crashguard.rs`) | the fault, the two places and the way past them; our own code, with a count of how often it happens |
| Very busy scenes (`LNX_BUSY_SCENES`) | larp-more-better (`poolfix.rs`); sanleesam, VODKA pull request 3802, by way of Suspect | the larger pools and their limit; what to do when they are full; our own code |
| An overloaded processor (`LNX_JOB_SLOTS`) | larp-more-better (`jobpool.rs`); mythical-larp, by way of PengVIn; tequila and VODKA (`frame_batch_take.rs`) | the larger pool, 16 as its least, and that waiting gets past an empty one; our own code |
| Too many visible objects (`LNX_OBJECT_LIST`) | grosterr and sanleesam, VODKA pull requests 96 and 3217 (reported by 0-afk620), by way of Suspect | the two functions and the lists' sizes; our own code, which also counts what other threads are about to add |
| The title screen (`LNX_TITLE_SEARCH`) | tomk134 (Polka) and ka1qux (Clancy), by way of Suspect | the search, its second reader, and the caller to leave alone; our own code |
| A broken vehicle list (`LNX_VEHICLE_LIST`) | larp-more-better (`vehfree.rs`) | how the game walks the list; our own code, without its repairs |
| Interiors and body parts (`LNX_INTERIOR_GUARD`, `LNX_PART_GUARD`) | PengVIn (`x3d_fixes.rs`), the interiors after mythical-larp and VIne-xmem | the places and what to answer; our own code, with a count |
| A crashed game closes (`LNX_CRASH_CLOSE`) | ParkerMcI (DropItLikeItsHot), by way of Suspect | to end the process from a thread made beforehand; our own code |
| The phone (`LNX_PHONE_PHOTO`, `LNX_PHONE_LIGHT`) | PengVIn (`photo_flash.rs`, `phone_exposure.rs`) | both faults and their places; our own code, with a longer wait for the flash above 225 FPS |
| Glass under water (`LNX_WATER_GLASS`) | Kelvaroq-Resurrectum, after Coroq, by way of Suspect | the test and the eight bytes in its place |
| Mission waits (`LNX_MISSION_WAITS`) | Coroq, by way of Suspect | the question scripts ask and that 60 is the answer; our own code |
| No stall without a usable playback device (`LNX_AUDIO_UNLOCK`) | larp-more-better (`hooks.rs`, `audio_mix_unlock`) | the leaked lock, the offsets and the way out that gives it back; our own code, and what the log advises |
| Exact multiply for reflection filters (`LNX_REFLECT_EXACT`) | larp-more-better | which 57 programs these are |
| Values taken out of a loop (`LNX_UNIFORM_LOOPS`) | VODKA and larp-more-better | comparing with their analysis showed the fault |
| First bind of a pipeline (`LNX_FIRST_BIND_LOCK`) | VODKA `42d8d128` | the driver fault and the way around it |
| Kept table rows served first (`LNX_ROWS_FIRST`) | larp-dilih 1.1 (GPL-3.0-or-later) | that the kept bytes can be served before asking the card; our own code |
| Driver cache mapped ahead (`LNX_DRIVER_CACHE_WARM`) | DarlingLucia `f6634bc` (GPL-3.0) | the idea: the driver maps its cache late, and a program unknown to it may bring that forward; our own code |
| Streaming in order (`LNX_STREAM_FIFO`) | VODKA `e06be485` | the fault and the fix |
| Texture detail while driving fast (`LNX_SPEED_TEXTURES`) | DarlingLucia (GPL-3.0) | which function of the title lowers it, and that half size is enough at speed; our own code |
| Texture repair (`LNX_MIP_REPAIR`) | larp-more-better, from VODKA #4020 by Htaie | the method |
| On a full card far textures leave first (`LNX_NEAR_KEEP`) | WingVIn 0.1.17 (`246e034a`, GPL-3.0-or-later) | the aim: a full card keeps what is near. There streamed models keep a share of the card; here heaps of streamed textures are ranked for Windows by the title's own distances, our own code |
| Texture budgets that come back sooner (`LNX_STREAM_BACK`) | larp-more-better 0.8.1 | that a card of 12 GB or more should get its texture detail back while near its target; another mechanism here, our own code |
| 16-bit depth bias (`LNX_D16_BIAS`) | larp-more-better, which credits "Beer" | the method |
| Compacted ray tracing structures (`LNX_RT_COMPACT`) | larp-more-better | the method |
| Nearly empty ray tracing memory given back (`LNX_RT_THIN`) | WingVIn (`602a0a24`, GPL-3.0-or-later) | the idea: close the thinnest pool, move its rest out in small steps, open it again after a time; our own code |
| Far textures to the PC's memory before the card is full (`LNX_EARLY_ROOM`) | WingVIn (`d9896dbd`, `602a0a24`, GPL-3.0-or-later) | that room is best made before the budget is passed, and not on a PC short of memory. There the driver places new memory; here the layer moves far textures, our own code |
| One-tap point samplers (`LNX_ONE_TAP_POINT`) | larp-more-better and VODKA | the idea |
| AMD Anti-Lag 2 (`LNX_ANTILAG`) | AMD, the public header of the Anti-Lag 2 SDK (MIT, Copyright (c) 2024 Advanced Micro Devices, Inc.) | the driver interface: its id, its one call and the structure it takes; our own code, and nothing of AMD's is shipped |
| Small textures of the alias pool apart (`LNX_SMALL_APART`) | DarlingLucia (GPL-3.0) | that a neighbour laid over a small texture clears it; our own code |
| Sun shadows at full size (`LNX_FULL_SHADOWS`) | DarlingLucia (GPL-3.0) | that the title's full shadow program can run in place of its half one; the pair with see-through casters is ours, and our own code |
| Recording threads by the processor (`LNX_RECORD_THREADS_BY_CORES`) | Mandy, after skuza-oss/vodka v0.7.3 (GPL-3.0) | the rule: half the processor's threads, 6 to 8; our own code |
| Long recording tasks ahead by rules (`LNX_PHASES_LONG_FIRST`) | Mandy, after skuza-oss/vodka v0.7.6 (GPL-3.0) | the choice as a thread takes a task, what must hold one back, and where the title keeps a task's number; our own code |
| Steadier soft light (`LNX_STEADY_LIGHT`) | DarlingLucia (GPL-3.0) | that the light's pattern is longer than the 16 frames of memory, and to weigh the past more; the weights and the code are ours |
| Steadier reflections in glass (`LNX_STEADY_GLASS`) | DarlingLucia (GPL-3.0) | that the past is dropped where the rays agree, and to hold their spread to a quarter of the mean; our own code |
| Anisotropic filtering (`LNX_ANISO`) | VIctory Bogdy | the idea of the option |
| Frame pacing (`LNX_FRAME_PACING`) | VODKA (its pacer names MiB119 and LarpedChimera, #2566) | the need for one; the controller here is another |
| Unused list scratch goes back (`LNX_SCRATCH_TRIM`), empty copy heaps go back (`LNX_SLAB_TRIM`) | VIctory Bogdy | the idea |
| Six replacement shaders no longer used (`LNX_WITHDRAWN_SHADERS`) | VODKA issues 16, 31, 63, 109, 663, 675 | that their authors withdrew them, and why |

## Replacement shaders

None of the shader files under `shaders/` carries a licence or copyright header. They came with GPL-3.0 projects and
are kept under that licence. Hashes are the file names without the stage.

| Files | From |
|---|---|
| `replace/`: `0908c3a85098c08c`, `2d0cace65bc05bb2`, `2dc364df5d3278b8`, `34fb51b8a0312e82`, `43e24028d4a1faef`, `43fc2af1f70920f1`, `6539386abadf88c7`, `64ea0f3428db6a24`, `6697dff15287e544`, `940c2635dc1312f4`, `a25ed0e3d4d521ba`, `b1317a69b11072be`, `f0c91b4d2578f5bf` | VODKA 0.7, seen by way of SHADDER |
| `replace/d4f7cbbbf181e452` | VODKA `1951ae2f` (above) |
| `replace/eae3498e6553afa8` | LarpCity #4602, by the changelog |
| `replace/7c649c422f6208e4`, `c4183d3cbee28e8e`, `b96880482a17f632`: only their guards against values that are not finite | upstream larp #1418, as VODKA ported it |
| `replace-vodka/`: all files | VODKA. Its changelog names four of the mesh programs (`89a622617919c92a`, `a6a6702e5c2a8ba9`, `adc5c689b0552cc2`, `b7a81f5b96f4ca93`) as its own from 0.4.6, withdrawn since |
| `replace/`: the rest, with their `.views` and `.interface` files and the README | the larp and Gimzzy base this program was made from |

The README of that folder says how they are made: by hand, or from the translation of the program they replace.

## Used

### Upscaling and frame generation

None of these vendors' libraries is in this repository.

| What | By | Licence and use |
|---|---|---|
| DLSS (Super Resolution, Ray Reconstruction, Frame Generation, Neural Rendering), Reflex, frame warp, Streamline | NVIDIA | NVIDIA's own terms; loaded at run time |
| FidelityFX: FSR upscaling and frame generation | AMD | AMD's terms; loaded at run time |
| XeSS (`upscaler = xess`) | Intel | Intel's terms; the player adds `libxess.dll`. `xess.rs` declares the interface of Intel's `xess.h` and `xess_d3d12.h` again in Rust and follows its developer guide |
| NVIDIA Image Scaling | NVIDIA | MIT; source in `crates/larp-gpu/src/nis` |

Raw reflections (`LNX_RAW_REFLECTIONS`) are cleaned by NVIDIA's Ray Reconstruction. For the idea see
[below](#not-established).

### The launcher

| What | Licence |
|---|---|
| Tauri (`tauri`, `tauri-build`, `wry`) | Apache-2.0 or MIT |
| `tao` | Apache-2.0 |
| `rfd`, `webview2-com` | MIT |
| `serde`, `serde_json`, `regex`, `windows`, `sha2`, `tempfile` (tests) | MIT or Apache-2.0 |
| `zune-jpeg` (the Photos page) | MIT, Apache-2.0 or Zlib |
| Microsoft Edge WebView2, part of Windows | Microsoft's terms |

The other crates are in `launcher/app/Cargo.lock`, each under its own licence. The page uses no web framework. The
launcher's code, page and icon were made for LNX-xsp.

### Fonts

No font file is in this repository or in a package. The launcher and the panels over the game ask Windows for the fonts
it has: Segoe UI and its Semibold, Black and Variable forms, Yu Gothic, Meiryo, Cascadia Mono, Consolas and Arial Black
(Microsoft and their designers, under Windows' terms). The launcher's title asks for Bodoni Moda, Bodoni MT or Didot
first, and both Noto Sans families are named as substitutes, where the player has them. The font that stands in when
one is missing (`overlay/font.rs`) is drawn by hand in the source.

### Already in the source

D3D12 Memory Allocator (AMD, MIT), libdeflate 1.27 (MIT), the opcode names from Mesa (Valve Corporation, MIT) and the
texture layout after AMD's addrlib as shipped in Mesa (MIT). Each keeps its notice beside the code. The BC7 block tables
(`bcn.rs`) are from bcpack-rs (Ahmet Dedeler, MIT or Apache-2.0); the format of the texture stores a plugin's pictures
come from (`overlay/store.rs`) is known from it and from ttpf-viewer (paryzius).

## Not established

- **Raw reflections.** larp-more-better (which credits "Beer") and VODKA had the feature first. Neither the commit nor
  the source says whether anything was learned from them.
- **Small copies packed together** (`LNX_TIGHT_BUFFERS`). larp-more-better and VODKA pack buffers too. The commit
  names no source.
- **Who first wrote each shader of the base set.** The files say nothing, and they entered this repository in one
  import without their history.
- **`foliage_mesh_common.hlsli` and the four mesh programs named above.** No copy of VODKA at hand holds them, so
  they could not be compared; the four are named in its changelog, the shared file is not.
- **The pull request behind FPS mode** (#2563). The number is from a comment in our source. Whose work it was is not
  recorded.

Commits that name no source, in their message or in the code, are not listed. If your work is here without your name, or
under the wrong one, please [open an issue](https://github.com/Linox-IDK/LNX-xsp/issues).
