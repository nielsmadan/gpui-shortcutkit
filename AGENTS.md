# gpui-shortcutkit

Keyboard, mouse, and scroll shortcut management for GPUI applications.

See [docs/architecture.md](docs/architecture.md) for crate boundaries, two-phase GPUI dispatch, RAII guards, persistence invariants, and conflict rules. See [README.md](README.md) for usage examples, contributor prerequisites, and release details.

## Workspace Layout

- `crates/shortcutkit-core` — pure-Rust shortcut model, matching, routing, conflicts, persistence, and headless snapshots. Must stay free of GPUI and OS windowing dependencies.
- `crates/gpui-shortcutkit` — GPUI 0.3 integration layer (`default = ["global", "ui", "commands"]`). Base crate must compile with `--no-default-features`.
- `examples/shortcutkit-example` — multi-window showcase app. Keep `gpui_platform` and `gpui-kit-assets` isolated here.

## Development Commands

Run `just setup` once after cloning to fetch Cargo dependencies, install Git hooks, and run `just doctor`.

| Command | Purpose |
| --- | --- |
| `just setup` | Fetch dependencies, install Git hooks, and verify the checkout |
| `just doctor` | Check required contributor tools and Git hook wiring |
| `just check` | Format check, clippy, feature-matrix checks, and workspace + doc tests |
| `just check-package` | Verify crate packaging with `scripts/package_qa.py` |
| `just format` | Format Rust code with `cargo fmt` |
| `just lint` | Run `cargo clippy --workspace --all-targets -- -D warnings` |
| `just test` | Run workspace unit, integration, and doc tests |
| `just check-minimal` | Verify `--no-default-features` and individual feature builds |
| `just example` / `just reset-example` | Run or reset the showcase app |

## Conventions

- Run `just check` and `just check-package` before pushing (enforced by the `pre-push` hook via `curtains run --`).
- Do not hand-edit `CHANGELOG.md`; Curtaincall generates release entries from commit subjects.
- Keep `shortcutkit-core` and `gpui-shortcutkit` workspace versions in sync (`Cargo.toml`).
