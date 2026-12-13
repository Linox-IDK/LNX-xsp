# 📘 LNX-xsp tutorial

[Play on Windows](#play-on-windows) &nbsp; | &nbsp; [Back up and update](#update-without-losing-your-progress) &nbsp; | &nbsp; [Build from source](#build-from-source) &nbsp; | &nbsp; [Get help](#get-help) &nbsp; | &nbsp; [Back to the README](../README.md)

## Play on Windows

### 1. Get a build

Download the ready-to-run Windows package from the [GitHub releases](https://github.com/Linox-IDK/LNX-xsp/releases) and extract it into a folder of its own (not inside the game's folder, and not over an old Gimzzy or LNX-xsp folder). You can also [build it](#build-from-source) and make a launcher folder from [`launcher/`](../launcher/).

You need an **NVIDIA RTX card (20 series or newer)**. GTX cards (1050, 1060, 1660 and others) are not supported: they have no hardware ray tracing or mesh shaders. Some antiviruses flag the zip (BitDefender "Boxter"): that is a false positive.

### 2. Point LNX-xsp to your game

You need your own Xbox Series game files for build **1.0.2.1**. Open the extracted launcher folder, double-click `configure.cmd`, and select the directory that directly contains the game's `MicrosoftGame.config`. The launcher reads the game's executable and title ID from that file. Keep the game files together.

If you move the game files later, run `configure.cmd` again and select their new location. If configuration asks for a shader cache location, choose where the shaders should be stored. To change only the cache location later, close the game and run `change-cache.cmd` if included.

### 3. Start the game

Double-click `play.cmd` to use the saved choices, or Series X at a resolution that fits your screen on first use. Run `choose-settings.cmd` to pick a different console or startup resolution. The game holds at its menu, taking no input, until every pipeline is compiled: minutes on the first start, seconds after. If the NVIDIA profile check asks for administrator approval, the request is for the driver's shader-heap setting.

### 4. Change settings and check performance

- **F10** opens settings and key bindings. Use Up/Down to move, Left/Right to switch tabs, Enter to edit and Esc to close. In Keybinds, Enter starts binding, Delete clears it and Esc cancels the edit. If the Windows package shows Keybinds as disabled, set `keyboard = on` in its `options.ini` and restart. Start with the defaults and change one setting at a time. Restart when the menu says a setting takes effect on the next start.
- **F9** cycles the performance display. **FPS** counts rendered frames. **FG FPS** includes generated frames. The full view also shows 1% lows, **CPU (game)**, **limited by** (GPU or CPU / sync), **hitches /min**, RAM and VRAM; VRAM turns red when over budget (lower textures one step, then reflections). While DLSS frame generation is waiting to start, it says why.
- **Frame generation:** DLSS FG on RTX 40/50, or **MVFG** on any card (F10 > Frame generator: mvfg, up to 4x).
- **F2** frees the mouse pointer. **F6** toggles first-person view.

See the [README](../README.md) for the available controls and for the fixes this fork adds. The fixes are switched in `bin\extra-env.txt`, one `LARP_NAME=value` per line: delete a line to turn that fix off, or start with `play-safe.cmd` to try without any of them. Back up your saves before changing versions or trying the weather fix.

## Saves, settings, logs and cache

Windows packages can choose their own folders. Use the paths printed by the launcher or listed in the package instructions. In a source build, `.\target\release\larp.exe config` shows the configured data and cache paths for the current environment. A launcher can set different paths when it starts the game.

| What to find | Where to look |
| --- | --- |
| Saves and game data | The title's subfolder under the data directory. Back up the entire title folder with the game closed. If its `saves` folder is a junction or symlink, include the actual saved files in the backup. |
| F10 settings | `settings.ini` in the same title subfolder. |
| Custom keyboard and mouse bindings | The active `bindings.ini` file, whose path is set by `LARP_MNK_BINDINGS` when configured. It can sit beside the launcher instead of in the data directory. |
| Custom menu background | When `LARP_DATA_DIR` is set, back up `background.txt` in that directory and the image it points to. Also keep any `background.*` file the launcher uses beside its executable or in the parent folder. |
| Logs | Use the path shown by the launcher. `send-logs.cmd` creates a local report ZIP on the Desktop. |
| Shader cache | The cache directory reported by the launcher. Shaders can be rebuilt from the game files. |

When no launcher overrides them, the Windows defaults are `%APPDATA%\GimzzyLarp\data` for saves and settings and `%LOCALAPPDATA%\larp\cache` for the cache. Saves that earlier builds left in `%LOCALAPPDATA%\larp\data` are copied to the new folder on the first start, if it does not exist yet. Packages can override them with `LARP_DATA_DIR` and `LARP_CACHE_DIR`.

## Update without losing your progress

1. Close the game and back up the active title data folder, including its saves and `settings.ini`. Back up your active `bindings.ini` and your custom menu background files separately if you use them.
2. Read the [changelog](CHANGELOG.md). Build or extract the new version into a new folder. Keep your previous installation until you verify the upgrade.
3. Reuse the existing data directory if the new launcher is configured to use it. If the launcher creates a different data directory, follow the package's migration instructions or restore the backed-up title folder there before playing. Restore the custom bindings and background to the locations used by the new launcher if those locations changed. Run `configure.cmd` if the new package needs the game path.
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

   ```powershell
   cargo build --release -p larp
   ```

   The build looks for the compiler named by `DXC`, then in the Windows Kits, then on `PATH`. If it cannot find `dxc.exe`, install it through the Windows SDK or set `DXC` to its full path.

3. Set up the Direct3D 12 runtime. Extract the [Microsoft.Direct3D.D3D12 1.621.0 NuGet package](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.621.0) and copy `D3D12Core.dll` and `d3d12SDKLayers.dll` from `build/native/bin/x64` into `target/release/D3D12`, so that the `D3D12` folder sits beside `larp.exe`.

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
   .\target\release\larp.exe run "D:\Games\YourGameFolder\<the exe named in MicrosoftGame.config>" --execute
   ```

   Replace the example path with your own. The first run may compile shaders. Building from source does not bundle optional SDL3, DLSS or FSR runtime libraries. See [Third-party notices](THIRD-PARTY-NOTICES.txt) for the components used by packaged builds. Without SDL3, controller fallback uses XInput. For direct DualShock 4 or DualSense input, put `SDL3.dll` beside `larp.exe` or set `LARP_SDL_PATH` to its folder.

   If the NVIDIA profile check reports that its shader-heap setting needs administrator rights, run `.\target\release\larp.exe nvprofile` once from an elevated PowerShell. Launch the game normally afterwards.

For pull requests, see the [contribution guide](../CONTRIBUTING.md) for branch, testing and changelog requirements.

The Windows `.cmd` files and PowerShell scripts are in [`launcher/`](../launcher/). To use the launchers with a source build, copy the contents of `launcher/` into a new folder. Put your compiled `larp.exe`, `D3D12` folder and any optional runtime DLLs in its `bin` folder. Copy `target/shader-replace` to `bin/shader-replace`. `launcher/` has the package's `options.ini` and `bin/bindings.ini`, so `keyboard = on` and mouse and keyboard work as in the package. `launcher/bin/extra-env.txt` turns on this fork's tested fixes. A release package, when there is one, also supplies runtime DLLs and text guides. Use the packaged files if you want its presets and runtime setup.

To transfer settings between installations, run `export-settings.cmd`, then drag the exported INI onto `import-settings.cmd` with the game closed. The export includes shareable settings and available bindings. Resolution and the two MFG Unlocker switches are excluded, and game saves are backed up separately.

## Get help

If the Windows package includes `fix-gpu.cmd`, use it for GPU startup troubleshooting. On NVIDIA, `nvidia-profile.cmd` runs the package’s NVIDIA profile helper and may ask for administrator rights. These helpers are separate from `play.cmd`.

Check the [troubleshooting table](../README.md#troubleshooting). For help, ask on the [Discord server](https://discord.gg/sogatech).

If the issue persists, use `send-logs.cmd` to create a report ZIP on your Desktop. Review the report before sharing it, then include your GPU, driver, the LNX-xsp commit, the lines of `bin\extra-env.txt` and steps to reproduce the issue. [Open an issue on GitHub](https://github.com/Linox-IDK/LNX-xsp/issues).
