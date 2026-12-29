# Contributing

Pull requests are welcome.

## Before you open one

1. Fork the repo and make a branch off `main`.
2. Keep a change small: one fix, one pull request.
3. Give a change in behaviour its own `LNX_*` switch, and make `LNX_NAME=0` turn it off. Older switches begin with `LARP_`; `LNX_NAME` also sets `LARP_NAME`. A switch that is on by default is listed in `apps/larp/src/defaults.rs`.
4. Write a test first where you can, and see it fail.
5. Say what it fixes, how you tested it, and on which GPU, driver and settings. If it was not tried in the game, say that.
6. A fix ported from another project is written again to fit this code, not copied. Name the project, commit and licence in the commit message, and add a row to the "Learned" table in [`docs/CREDITS.md`](docs/CREDITS.md).
7. Add a line under "Not released yet" (at the top; add the heading if there is none) in [`docs/CHANGELOG.md`](docs/CHANGELOG.md), with the switch if there is one. If players see the change, update the README, the [tutorial](docs/TUTORIAL.md), [the warnings](docs/warnings.md) or [the log guide](docs/log.md) too.

## Build and test

Rust 1.98.1 (see `rust-toolchain.toml`), the MSVC build tools and the Windows SDK's `dxc.exe`.

    cargo build --release -p larp
    cargo test -p larp-shader
    cargo test -p <the crate you touched> --lib
    cargo test -p larp-loader --lib -- --test-threads=1

The launcher is a workspace of its own:

    cd launcher/app
    cargo test

- The program is built for x86-64-v3 (AVX2). A `RUSTFLAGS` variable replaces the flags in the `.cargo` folders, so clear it.
- Changes to the shader translator (`crates/larp-shader`) make every player build the shaders again. So does raising `ENTRY` in `crates/larp-gpu/src/shader_cache.rs`, which a change to what is kept there needs. Say so in the pull request. Data-only entries under `emit/by_hash` do not.

## Log lines

While the title runs, write through `tracing`, not `println!`, so that the line has its time and level and stands where it happened. Start the message with its subject and a colon. The rules are at the top of [`crates/larp-core/src/logging.rs`](crates/larp-core/src/logging.rs).

Never log what a player owns, keys or other secrets: players send their logs to others.

## Bug reports

Make a report in the launcher (Help & tools, Report a problem), save the zip and attach it to a [GitHub issue](https://github.com/Linox-IDK/LNX-xsp/issues). Say where in the game it happened and how often. A screenshot helps.

No game files, no game names, no keys, no private paths. This repo has none and never will.

## Licence

GPL-3.0-or-later (see [LICENSE](LICENSE), the [Gimzzy copyright notice](docs/COPYRIGHT-GIMZZY.txt) and the [third-party notices](docs/THIRD-PARTY-NOTICES.txt)).
