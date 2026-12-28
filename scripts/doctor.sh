#!/usr/bin/env bash
set -uo pipefail

failed=0

probe() {
    local name=$1 hint=$2
    shift 2
    if "$@" >/dev/null 2>&1; then
        printf '  ok       %s\n' "$name"
    else
        printf '  MISSING  %s — %s\n' "$name" "$hint"
        failed=1
    fi
}

probe cargo 'install Rust: https://rustup.rs' cargo --version
probe rustc 'install Rust: https://rustup.rs' rustc --version
probe rustfmt 'run: rustup component add rustfmt' cargo fmt --version
probe clippy 'run: rustup component add clippy' cargo clippy --version
probe 'Python 3.11+' 'install Python 3.11 or newer' python3 -c 'import sys; sys.exit(sys.version_info < (3, 11))'
probe just 'install just: https://just.systems' just --version
probe lefthook 'install lefthook: https://lefthook.dev' lefthook version
probe curtains 'install Curtaincall: brew install nielsmadan/tap/curtaincall' curtains --version
probe 'Git hooks' 'run: just setup' lefthook check-install

exit "$failed"
