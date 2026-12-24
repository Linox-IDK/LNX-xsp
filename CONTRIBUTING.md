# Contributing

Pull requests are welcome.

1. Fork the repo and make a branch off `main`.
2. Keep a change small. One fix, one pull request. A change in behaviour gets its own `LARP_*` switch so players can turn it off.
3. Say what it fixes, how you tested it, and on which GPU, driver and settings.
4. A fix ported from another project names it, its commit and its license in the commit message.
5. Follow the style of the code around it. Run `cargo test -p larp-shader` (and the crate you touched) before you open the PR.
6. Changes to the shader translator (`crates/larp-shader`) make every user recompile shaders. Say so in the PR. Data-only entries under `emit/by_hash` do not.
7. Add a line to `docs/CHANGELOG.md`, with the switch if there is one.

Build: Rust 1.98.1 (see `rust-toolchain.toml`), MSVC build tools, the Windows SDK's `dxc.exe`.

    cargo build --release -p larp

Bug reports: make a report in the launcher (Help & tools, Report a problem), save the zip and attach it to a [GitHub issue](https://github.com/Linox-IDK/LNX-xsp/issues), with the lines of your `bin\extra-env.txt`. A screenshot and where in the game it happened helps a lot.

No game files, no game names, no keys, no private paths. This repo has none and never will.

License: GPL-3.0-or-later (see [LICENSE](LICENSE), the [Gimzzy copyright notice](docs/COPYRIGHT-GIMZZY.txt) and the [third-party notices](docs/THIRD-PARTY-NOTICES.txt)).
