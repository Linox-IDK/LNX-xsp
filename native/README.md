# LNX-native, the second engine

LNX-native: a second engine for the same game, taken over from another port as a trial. How it is chosen, where it keeps its files and what it lacks:
[docs/native-engine.md](../docs/native-engine.md).

It is a changed copy of `native/` and of the crates it is built from in **Mandy**, `github.com/MandyFR/mandy`, commit
`14598e8b2e5067d9d66cfd5fd7234988bb44d0a3` (31 December 2026), GPL-3.0-or-later ([LICENSE](LICENSE)). Mandy made it from Darner, which made it
from Hustler, larp and VODKA. These files name everybody, as they came but for names (below) and for what is no longer here:

- [NOTICE.md](NOTICE.md): where the engine's source comes from.
- [CREDITS.md](CREDITS.md): what Mandy takes from each project, for all of Mandy; most of it is not here.
- [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) and `licenses/`: the libraries' licences.

In those files the names of crates, programs, files and switches are the ones used here: they begin with `lnx`, `LNX_NATIVE_` and, for Mandy's other
switches, `LNX_USUAL_`, so that none is taken for one of this program's own. In Mandy they have Mandy's own prefix. The title is not named; where a
project's name or address had its name in it, that part is left out.

## What was changed (31 December 2026)

- Names, as above, and texts that named the game.
- Taken out: the trainer menu (F4) with its lists, playing together (co-op, its relay and its invitations) and Lua mods, and what only they used. Mods as
  `.asi` and `.dll` files are still loaded when asked for. F4 does nothing.
- The settings menu of Mandy's usual engine, its mouse and its hooks are here only as far as this engine uses them.
- The driver's settings are only read, unless `LNX_NATIVE_DRIVER_PROFILE=1` (`render/driver_profile.rs`).
- Added from LNX-xsp's own engine, each with its switch (docs/native-engine.md): less bloom (`engine/effects.rs`; from VI-Patch by ZiZc3 and Darner), full-size
  sun shadows (`render/programs.rs`; that the whole programs can stand in: DarlingLucia, GPL-3.0), the Sticky Keys shortcuts
  (`crates/larp-core/src/shortcuts.rs`, one file for both engines; the idea is Coroq's, by way of Suspect) and AMD Anti-Lag 2 (`render/antilag.rs`; the interface is that of
  AMD's `ffx_antilag2_dx12.h`, MIT). Its own finer textures at high speed are on by default.
- No font file and no logo: the menu uses Windows' fonts and a plain sign.
- The BCPack tables are read from `crates/larp-formats`, which has the same file.
- Files the engine does not use were left out. `crates/lnx-hle`, `crates/lnx-gpu` and `apps/lnx` are no crates here, only sources that build
  scripts read.

## Building

The main program's workspace does not build this. With Rust 1.98.1, Visual Studio's C++ tools and the Windows SDK (its `dxc.exe`, or one named in
`DXC`):

    cd native/engine
    cargo build --release

This gives `lnx-native.exe`, `lnx_native.dll` and `make-pack.exe`. Put them in `bin\native`, and Microsoft's `D3D12Core.dll` of the Agility SDK 1.620 in
`bin\native\D3D12`: this engine asks for 620, and the 621 of our own engine does not serve it.

Build it for `x86-64-v3`, as this repository's `.cargo/config.toml` says. An empty `RUSTFLAGS` variable takes that
away without a word and gives a slower engine.
