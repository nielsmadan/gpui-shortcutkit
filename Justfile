[private]
default:
    @just --list

setup:
    cargo fetch --locked
    lefthook install
    just doctor

doctor:
    bash scripts/doctor.sh

check:
    cargo fmt --check
    just lint
    just check-minimal
    just test

format:
    cargo fmt

lint:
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
