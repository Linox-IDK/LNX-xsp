# Plugins

LNX-xsp can load one plugin: a DLL of the user's own at `mods\Acheron.dll`, beside `lnx.exe`. No plugin is part of this repository or of the package.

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

Added later, without another version: a plugin sees by `Host::size` whether they are there (`Host::has_previews`), and does without them in an older `lnx.exe`.

- **`title_picture`** reads a texture out of one of the title's own stores (`.ttpf`), from the user's own copy, by the hash of its name. **`file_picture`** reads a JPEG, PNG or WebP. Both can take a moment, so not in `step` or `input`. At most 64 are kept; **`drop_picture`** gives one up.
- **`show_beside` and `hide_beside`** put a second panel left of the first. It is left out where the picture is too narrow for it.
- **`replace_picture`** (`Host::has_replace`) gives the title a picture of the user's whenever it reads one certain texture out of a store. It has to be asked for in `lnx_plugin_start`, before the title reads it. The store on the disk stays as it is. It works for a texture of BC7 blocks in one size, in a zlib chunk of its own.
- **`show_low` and `hide_low`** (`Host::has_low`) show a small panel on the left, so far from the bottom left corner of the picture, and take it away. It stays when the plugin's menu closes, and is not seen while a menu is open, the layer's or the plugin's. The distances grow with the height of the picture, as the panel does.
- **An item of the kind `GLASS`** on that panel asks for the glass look: the title's picture shows through as through a clear pane. Near the edge it bends and its colours part a little; the corners are round and the edge is a thin glossy line. An older `lnx.exe` leaves the item out and draws the panel plain. `LNX_GLASS_CARD=0` turns the look off. Its numbers (blur, darkness, corners, edge, bending, colours) are at the top of `crates/larp-gpu/src/overlay/glass.rs`.
- **`ROUND` and `LENS`** (`Host::draws`): a box or a triangle with round corners, on any panel, and a round piece of thicker glass on a glass one (two at the most; elsewhere it is a disc). A picture can have round corners too: `Item::track` is their radius. An `lnx.exe` without these leaves them out, so ask `Host::draws` first and use slabs instead.
- **`show_low_right` and `hide_low_right`** (`Host::has_low_right`) do the same on the right, so far from the bottom right corner. This panel is see-through: the title's picture is as it was wherever nothing is on it. It is never bent or framed, and there is no plain form of it: if it cannot be made, it is not shown. Both small panels can show at once. It may change several times a second: its pixels are made on a thread of their own, and only the newest are used. `LNX_CORNER_PANEL=0` keeps it away.
- **`SHAPE`, `SOFT` and `SHADOW`** came with it: whatever is inside some corners, a blurred disc, and a soft shadow of all that comes after it (that one only on this panel). So did the `DIAL` letters.

A plugin that insists on the exact size of an older `Host` does not start in a newer `lnx.exe`: check that it is at least as large as the part you use.

## The launcher

The **Mods** page never loads the DLL. If it is not there, the page says so and where to put it. It reads `Acheron.json` beside it for the list of features, and writes what the user wants on from the start to `Acheron.ini`. See `launcher/app/src/mods.rs`.

## Testing a plugin

`LNX_PLUGIN_DLL=<path>` makes the test `a_real_plugin_starts_and_opens` load it, open its menu and close it, without running the title. With `LNX_TITLE_EXE=<the title's program>` and `LNX_IMAGES=<a folder for its copy>` the plugin finds the title in memory as in a run, changed by the loader:

- `LNX_PANEL_SHOTS=<folder>` saves its pages as bitmaps.
- `LNX_PANEL_SIZE=<width>x<height>` is the size of the picture they are drawn on, 1920x1080 if not given.
- The folder of `LNX_TITLE_EXE` is where `title_picture` looks. The title's program is mapped but not run, so there are no steps.
- `LNX_PLUGIN_PRESSES=<list>` says what to press and when to save: `up`, `down`, `left`, `right`, `confirm`, `next`, `previous`, `back`, `key` (the plugin's own, to close and open its menu), `wait` (for a picture to be read), `shot:<name>`, with commas between.

A panel that shows only in the game can be looked at too. The plugin's own test writes it to a file as the layer would be given it, and `LNX_PANEL_FILES=<folder>` makes the test `a_kept_panel_is_drawn` draw every `.panel` file there. The comment on that test says what is in the file.
