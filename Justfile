check:
    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo check -p gpui-shortcutkit --no-default-features
    cargo check -p gpui-shortcutkit --no-default-features --features global
    cargo check -p gpui-shortcutkit --no-default-features --features ui
    cargo check -p gpui-shortcutkit --no-default-features --features commands
    cargo test --workspace
    cargo test --workspace --doc

fmt:
    cargo fmt

clippy:
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo test --workspace
    cargo test --workspace --doc

check-minimal:
    cargo check -p gpui-shortcutkit --no-default-features
    cargo check -p gpui-shortcutkit --no-default-features --features global
    cargo check -p gpui-shortcutkit --no-default-features --features ui
    cargo check -p gpui-shortcutkit --no-default-features --features commands

example:
    cargo run -p shortcutkit-example

reset-example:
    cargo run -p shortcutkit-example -- --reset

lock:
    cargo update --workspace

check-package:
    python3 scripts/package_qa.py

[positional-arguments]
release *args:
    @LEFTHOOK=0 curtains "$@"
