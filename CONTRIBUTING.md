# Contributing to reborn

Thank you for wanting to help. Every distribution, desktop and application behaves a little differently after a crash, and nobody can test them all alone: your setup is welcome.

## Where to start

- Issues labelled **good first issue** are small and well described. Say in the issue that you take it, so nobody else does it at the same time.
- An application that comes back badly, a desktop reborn does not know, a distribution without a package: open an issue with what you saw, your distribution and your desktop (`echo $XDG_CURRENT_DESKTOP $XDG_SESSION_TYPE`), and the output of `reborn status`.
- To teach reborn a terminal, an editor or a browser, read [the adapters guide](docs/adapters.md): it is usually one line of a table, plus its test.
- A security flaw goes through [SECURITY.md](SECURITY.md), never through a public issue.

## Building and testing

reborn needs a stable Rust (1.85 at least) and nothing else to build:

```sh
cargo build
cargo test
```

`cargo test` runs everything that needs no screen. The tests that open real windows run in the CI, each in its own session: X11 under Xvfb, sway, Hyprland, a wlroots compositor, GNOME Shell and KWin. On your machine, run the ones of your desktop with `--include-ignored` inside a session of it, for example `cargo test --test sway_live -- --include-ignored`.

## How a change is made

1. **One topic per branch and per pull request.** A fix and a new feature are two pull requests.
2. **Tests first.** Write the test that shows the bug or the missing behaviour, and see it fail. Then write the code that makes it pass. A pull request without a test is only accepted for documentation.
3. **Small commits.** One commit per file is the habit here. Each one says what it changes, in English, in the present tense ("Read the quarantine only when private").
4. **Before pushing:**

   ```sh
   cargo fmt
   cargo clippy --all-targets
   cargo test
   ```

   The CI rejects any warning, `unsafe` code, dead code and unused dependency, and Clippy runs in pedantic mode.
5. **A pull request** explains why, what changes for the user, and how it was tested. The CI must be green before it is merged.

## Rules of the code

- **No new dependency** without a discussion in an issue first. reborn has four (`rustix`, `serde`, `serde_json`, `x11rb`), and a small binary that is easy to audit is one of its promises.
- **No dead code:**
  - nothing commented out;
  - no function kept "for later";
  - no stub.
- **Privacy first.** reborn never saves a command line. It never runs one that was saved. It never restores what belongs to root or to another user. Read [SECURITY.md](SECURITY.md) for the full list: a change must keep every promise there.
- **Honest degradation.** When a desktop does not allow something, reborn says so and does the rest. It does not pretend.

## Code of conduct

Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md).

## License

reborn is under the [GPL-3.0-or-later](LICENSE). By contributing, you agree that your contribution is released under the same license.
