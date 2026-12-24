# Plugins

LNX-xsp can load one plugin: a DLL of the user's own at `mods\Acheron.dll`, beside `larp.exe`. No plugin is part of this repository or of the package.

- **No file there:** nothing is loaded, hooked or changed.
- **`LNX_MOD_MENU=0`:** the file is not loaded.
- **Made for another version of the interface, or it does not start:** it is left alone and the log says why. The game starts as usual.

A plugin is code that runs inside the program with all its rights. Only use one you trust.

## The interface

[`crates/larp-hle/src/plugin/api.rs`](../crates/larp-hle/src/plugin/api.rs) is the whole interface, version 1. It is plain C data and functions, so a plugin can be written in any language. A Rust plugin can copy the file as it is.

The DLL has two exports:

| Export | Does |
|---|---|
| `lnx_plugin_version` | Returns the interface version it was made for. The layer calls nothing else if that is not its own. |
| `lnx_plugin_start` | Gets the layer's functions (`Host`), and gives back its key and its two functions (`Plugin`). It runs before any of the title's code. |

What the plugin then gets:

- **`step`**, on the title's script thread, right before the title runs one of its scripts. The layer calls it only while the plugin has asked for it with `set_active`. It needs a title whose script interpreter the layer knows (`script_interpreter` in `larp-game`'s hooks) and whose code there is as expected; `Host::steps` says whether it is.
- **`input`**, at each poll of the input: the menu actions held on keyboard or pad, the plugin's own function key, and what was clicked on its panel. It says whether the title gets that input. F10 always goes to the layer's settings.
- **`show`, `hide` and `measure`**, to draw a panel with the layer's own fonts and colours, and `picture` for the launcher's picture if the user has one.
- **`hold_weather`**, so that the layer's weather fix leaves a weather alone that the plugin holds.
- **`log`**, for lines in the layer's log. They begin with `plugin:`.

The layer checks numbers and list lengths it gets from a plugin. It cannot protect the title from a plugin that crashes.

## The launcher

The **Mods** page never loads the DLL. It reads `Acheron.json` beside it for the list of features, and writes what the user wants on from the start to `Acheron.ini`. See `launcher/app/src/mods.rs`.

## Testing a plugin

`LNX_PLUGIN_DLL=<path>` makes the test `a_real_plugin_starts_and_opens` load it, open its menu and close it, without running the title:

- `LNX_PANEL_SHOTS=<folder>` saves its pages as bitmaps.
- `LNX_TITLE_EXE=<path>` gives the plugin the title's program to check, mapped but not run.
