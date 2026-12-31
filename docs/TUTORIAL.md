# 📘 LNX-xsp tutorial

[Play on Windows](#play-on-windows) &nbsp; | &nbsp; [Back up and update](#update-without-losing-your-progress) &nbsp; | &nbsp; [Warnings](warnings.md) &nbsp; | &nbsp; [Reading the log](log.md) &nbsp; | &nbsp; [Build from source](#build-from-source) &nbsp; | &nbsp; [Get help](#get-help) &nbsp; | &nbsp; [Back to the README](../README.md)

## Play on Windows

### 1. Get a build

Download the ready-to-run Windows package from the [GitHub releases](https://github.com/Linox-IDK/LNX-xsp/releases) and extract it into a folder of its own (not inside the game's folder, and not over an old Gimzzy or LNX-xsp folder). You can also [build it](#build-from-source) and make a launcher folder from [`launcher/`](../launcher/).

You need an **NVIDIA RTX card (20 series or newer)**. GTX cards (1050, 1060, 1660 and others) are not supported: none has ray tracing hardware, and the GTX 10 series also lacks mesh shaders. Some antiviruses flag the zip (BitDefender "Boxter"): that is a false positive.

Also check:

- **Processor:** AVX2 is needed (Intel from 2013, AMD Ryzen and its last processors before it).
- **RAM:** two sticks, 16 GB or more. One stick runs at half the speed, and 12 GB or less stutters.
- **BIOS:** turn on Resizable BAR ("Re-Size BAR Support" and "Above 4G Decoding") on an RTX 30 card or newer.
- **Saves:** back them up.

### 2. Point LNX-xsp to your game

You need your own Xbox Series game files for build **1.0.2.1**. Start `LNX-xsp.exe` in the extracted folder, press **Choose the game**, and select the directory that directly contains the game's `MicrosoftGame.config`. The launcher reads the game's executable and title ID from that file. Keep the game files together.

If you move the game files later, choose their new location under **Help & tools, Files**. The launcher then asks where the shader cache goes. To move it later, close the game and use **Help & tools, Shaders**: every file is copied and checked before the old ones are removed. A folder that already holds a cache can be picked too.

The launcher's window needs the Microsoft Edge WebView2 Runtime. Windows 11 has it, and so do most Windows 10 PCs. Without it the launcher says so and opens Microsoft's download page.

### 3. Start the game

Pick the console and resolution on the **Play** page (they are kept) and press **Play**. The game holds at its menu, taking no input, until every pipeline is compiled: minutes on the first start, seconds after.

The game needs one setting in the NVIDIA driver, and Windows asks for administrator rights to set it. It is one of the [warnings before you play](warnings.md), with a **Fix NVIDIA setting** button.

### 4. Change settings and check performance

- **F10** opens settings and key bindings. Use Up/Down to move, Left/Right for the next category, Tab (or LB/RB) for the next section, F to find a setting by typing, Enter to edit and Esc to close. In Keybinds, Enter starts binding, Delete clears it and Esc cancels the edit. If the Windows package shows Keybinds as disabled, turn on **Mouse and keyboard** in the launcher (Settings, Start) and restart. Start with the defaults and change one setting at a time. Restart when the menu says a setting takes effect on the next start.
- **F9** cycles the performance display. **FPS** counts rendered frames. **FG FPS** includes generated frames. The full view also shows 1% lows, **CPU (game)**, **limited by** (GPU or CPU / sync), **hitches /min**, RAM and VRAM; VRAM turns red when over budget (lower textures one step, then reflections). While DLSS frame generation is waiting to start, it says why.
- **Frame generation:** DLSS FG on RTX 40/50, or **MVFG** on any card (F10 > Frame generator: mvfg, up to 4x).
- **F2** frees the mouse pointer. **F6** toggles first-person view.
- **DLSS model:** F10 > Upscaling > DLSS model. `Auto` picks K on RTX 20 and 30; on newer cards K up to Balanced, M for Performance and L for Ultra Performance. A model you pick is used as picked.
- **FPS mode** (on by default): F10 > Extras. Fewer people and cars, a shorter draw distance, simpler local shadows, reflections and mirrors, small objects not drawn. `off` brings them back.
- **Recording threads** (launcher, Settings): the threads the game prepares its drawing on. The default is 8, and 5 on Intel Core Ultra. If the game freezes for seconds in busy places, try 5. On a 6-core processor you can compare 6 with the default on the same route: watch the 1% low in F9.
- **Compare fairly:** change one thing at a time, restart, and drive the same route.
- **Upscaler and anti-aliasing:** while DLSS, FSR or XeSS runs, the game's own anti-aliasing stays on, whatever **Temporal anti-aliasing** and **Skip the game's TAA** say. Without it sun shadows turn grainy (`LNX_TAA_GUARD=0` obeys them).
- **PlayStation light bar:** with a DualShock 4 or DualSense connected, the launcher (Settings, Controls) has a colour wheel for it. The controller shows the colour while you pick. In the game the police lights take over during a chase, then your colour comes back.
- **Photos:** what you took with the phone in the game is under **Help & tools, Photos** in the launcher, to look at and to export as `.jpg`. The game's own files are only read.
- **Mods:** this page is for one plugin of your own in `bin\mods`. None comes with LNX-xsp. See [plugins](plugins.md).

See the [README](../README.md) for the available controls and for the fixes this fork adds. The fixes are switched in `bin\extra-env.txt`, one `NAME=value` per line (the names begin with `LARP_` or `LNX_`): delete a line to turn that fix off, or use **Safe start** in the launcher to try without any of them. Back up your saves before changing versions or trying the weather fix.

## Saves, settings, logs and cache

Windows packages can choose their own folders. Use the paths printed by the launcher or listed in the package instructions. In a source build, `.\target\release\lnx.exe config` shows the configured data and cache paths for the current environment. A launcher can set different paths when it starts the game.

| What to find | Where to look |
| --- | --- |
| Saves and game data | The title's subfolder under the data directory. Back up the entire title folder with the game closed. If its `saves` folder is a junction or symlink, include the actual saved files in the backup. |
| F10 settings | `settings.ini` in the same title subfolder. |
| Custom keyboard and mouse bindings | The active `bindings.ini` file, whose path is set by `LARP_MNK_BINDINGS` when configured. It can sit beside the launcher instead of in the data directory. |
| Custom menu background | When `LARP_DATA_DIR` is set, back up `background.txt` in that directory and the image it points to. Also keep any `background.*` file the launcher uses beside its executable or in the parent folder. |
| Logs | `%APPDATA%\GimzzyLarp\logs`. **Help & tools, Last run** shows them, and **Help & tools, Report a problem** makes a ZIP of them. See [reading the log](log.md). |
| Shader cache | The cache directory reported by the launcher. Shaders can be rebuilt from the game files. |

When no launcher overrides them, the Windows defaults are `%APPDATA%\GimzzyLarp\data` for saves and settings and `%LOCALAPPDATA%\larp\cache` for the cache. Saves that earlier builds left in `%LOCALAPPDATA%\larp\data` are copied to the new folder on the first start, if it does not exist yet. Packages can override them with `LARP_DATA_DIR` and `LARP_CACHE_DIR`.

## Discord status

When you start the game from the launcher (the one in Blood) and the Discord app runs on your PC, your Discord profile shows LNX-xsp, the
line "Playing on LNX-legacy" or "Playing on LNX-native", and how long you have played. It goes away when the game ends.

LNX-xsp gives this to the Discord app on your PC, and to nothing else: the ID of our Discord application, that line, the time the game
started, and the process number of the small program that sends it (Discord asks for one). No name, setting, save or place in the game is sent.
Discord then shows it to whoever may see your activity there. What Discord answers is not kept.

To switch it off: launcher, Play, Discord, Off, then Save, or the line `LNX_DISCORD_RPC=0` in `bin\extra-env.txt`. During a game it takes up to five
seconds. Without Discord nothing happens. The sender is the launcher's own program without a window; it looks every five seconds what
runs, and ends with the game.

## Update without losing your progress

1. Close the game and back up the active title data folder, including its saves and `settings.ini`. Back up your active `bindings.ini` and your custom menu background files separately if you use them.
2. Read the [changelog](CHANGELOG.md). Build or extract the new version into a new folder. Keep your previous installation until you verify the upgrade.
3. Reuse the existing data directory if the new launcher is configured to use it. If the launcher creates a different data directory, follow the package's migration instructions or restore the backed-up title folder there before playing. Restore the custom bindings and background to the locations used by the new launcher if those locations changed. Choose the game folder again in the new launcher (Files).
4. **Start with a fresh shader cache on each update unless the release notes say it can be reused.** Follow any cache instructions in the changelog. Select a new empty cache folder if the package allows it, and keep the previous cache for rollback. If the launcher requires the same cache path, move the old cache aside before restarting. The first run may compile shaders again.
5. Check that your progress and F10 settings are visible in the new build before removing the old package or backup.

## Build from source

You need Windows 10 or 11 x64, Rust with the repository's pinned toolchain, the MSVC build tools with C++17 support, and a Windows SDK containing `dxc.exe`.

1. If you already downloaded a source archive, extract it and open PowerShell in the extracted folder containing `Cargo.toml`. Otherwise, use Git to clone the repository and enter its folder.

   ```powershell
   git clone https://github.com/Linox-IDK/LNX-xsp.git
   Set-Location LNX-xsp
   ```

2. Build the release executable.

   The program is built for processors with AVX2, BMI2 and FMA: [`.cargo/config.toml`](../.cargo/config.toml) says so. A `RUSTFLAGS` variable in your shell replaces that file, so clear it first. Building from a git clone also puts the commit into the log's header.

   ```powershell
   cargo build --release -p larp
   ```

   The build looks for the compiler named by `DXC`, then in the Windows Kits, then on `PATH`. If it cannot find `dxc.exe`, install it through the Windows SDK or set `DXC` to its full path.

3. Set up the Direct3D 12 runtime. Extract the [Microsoft.Direct3D.D3D12 1.621.0 NuGet package](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.621.0) and copy `D3D12Core.dll` and `d3d12SDKLayers.dll` from `build/native/bin/x64` into `target/release/D3D12`, so that the `D3D12` folder sits beside `lnx.exe`.

4. If you want keyboard and mouse gameplay, copy the default bindings outside the source checkout and set the binding path in the current PowerShell session. Skip these commands if you plan to use a controller.

   ```powershell
   $bindingsDir = Join-Path $env:LOCALAPPDATA 'larp'
   New-Item -ItemType Directory -Force $bindingsDir | Out-Null
   $env:LARP_MNK_BINDINGS = Join-Path $bindingsDir 'bindings.ini'
   if (-not (Test-Path -LiteralPath $env:LARP_MNK_BINDINGS)) {
       Copy-Item .\crates\larp-hle\src\modules\gameinput\default-bindings.ini $env:LARP_MNK_BINDINGS
   }
   ```

5. Point the launcher at the shader replacements from the build. Then run the executable with the full path to your copy of the game executable.

   ```powershell
   $env:LARP_SHADER_REPLACE = (Resolve-Path .\target\shader-replace).Path
   .\target\release\lnx.exe run "D:\Games\YourGameFolder\<the exe named in MicrosoftGame.config>" --execute
   ```

   Replace the example path with your own. The first run may compile shaders. Building from source does not bundle optional SDL3, DLSS or FSR runtime libraries. See [Third-party notices](THIRD-PARTY-NOTICES.txt) for the components used by packaged builds. Without SDL3, controller fallback uses XInput. For direct DualShock 4 or DualSense input, put `SDL3.dll` beside `lnx.exe` or set `LARP_SDL_PATH` to its folder.

   If the NVIDIA profile check reports that its shader-heap setting needs administrator rights, run `.\target\release\lnx.exe nvprofile` once from an elevated PowerShell. Launch the game normally afterwards.

For pull requests, see the [contribution guide](../CONTRIBUTING.md) for branch, testing and changelog requirements.

### Make a Windows package

[`launcher/`](../launcher/) has all of a package that is ours: the launcher's source (`app/`), the scripts it runs (`bin/launch.ps1`, `bin/game-config.ps1`, `bin/nvidia-profile.ps1`), `options.ini`, the shipped `bin/bindings.ini` and `bin/extra-env.txt`, and the package's `README.txt`. `package.ps1` builds the launcher and puts the package together, with the launcher as `LNX-xsp.exe` in its root: that is what players start. The launcher is built for any 64-bit processor, with the C++ runtime inside it ([`launcher/app/.cargo/config.toml`](../launcher/app/.cargo/config.toml)); a `RUSTFLAGS` variable would undo both.

```powershell
cargo build --release -p larp
powershell -ExecutionPolicy Bypass -File launcher\package.ps1 -Version <version> -Runtime <folder> -Out <folder>
```

`-Runtime` is a folder with what is not ours, laid out as in `bin\`: `SDL3.dll`, `D3D12\D3D12Core.dll`, the Visual C++ files (`vcruntime140.dll`, `vcruntime140_1.dll`, `msvcp140.dll`), and the optional `streamline\` (NVIDIA Streamline, for DLSS frame generation and Reflex), `dlss\` and `fsr\`. The script stops if a needed file is missing or a private one is in. The launcher uses the PC's own WebView2 Runtime, which is not in the package.

To use the launcher with a source build and no package, build it (`cargo build --release` in `launcher/app`), copy it into a folder with `launcher/bin` and `launcher/options.ini`, and put your `lnx.exe`, `D3D12` folder, `shader-replace` folder and any runtime DLLs in its `bin`.

To take settings to another installation, use **Help & tools, Share settings**: it saves them as a file, and shows what a file would change before it is used. Resolution and the two MFG Unlocker switches are left out, and game saves are backed up separately.

## Get help

First: **Help & tools, Check this PC** lists the [warnings](warnings.md) for your PC, and **Help & tools, Last run** says why the game closed.

If the game stutters, the end of the log says what caused most of it: see [the stutter recorder](stutters.md).

If the game closes at once, open **Help & tools, Check this PC** in the launcher. It looks at Windows, the package's files, the graphics cards and their settings, and offers a button for what it can fix. **Help & tools, NVIDIA setting** sets the driver setting the game needs; it says what it changes and Windows asks for administrator rights.

Check the [troubleshooting table](../README.md#troubleshooting). For help, ask on the [Discord server](https://discord.gg/sogatech).

If the issue persists, use **Help & tools, Report a problem** to make a report. Read it before you share it, then say what you were doing, how often it happens and the steps to reproduce it. The log opens with the version, commit, processor, memory and switches, so you do not have to type them. [Open an issue on GitHub](https://github.com/Linox-IDK/LNX-xsp/issues).
