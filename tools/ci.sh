#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

case "${1:-}" in
    --require-firmware)
        export GM1_REQUIRE_FIRMWARE=1
        python3 tests/_artifacts.py
        ;;
    "") ;;
    *) echo "Usage: $0 [--require-firmware]" >&2; exit 2 ;;
esac

echo "==> [1/6] Rust formatting check"
cargo fmt --all -- --check

echo "==> [2/6] Rust clippy lints (host)"
cargo clippy --workspace --all-targets -- -D warnings

echo "==> [3/6] ARMv7-A bare-metal release cross-build & flat binary extraction"
cargo build -p gm1-firmware --target armv7a-none-eabi --release --bin gm1-payload
LLVM_BIN="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | awk '/host:/{print $2}')/bin"
mkdir -p build
"$LLVM_BIN/llvm-objcopy" -O binary target/armv7a-none-eabi/release/gm1-payload build/gm1-payload.bin
echo "    gm1-payload.bin size: $(wc -c < build/gm1-payload.bin | tr -d ' ') bytes"

echo "==> [4/6] Rust unit, integration & dual-CPU co-sim tests (host)"
cargo test --workspace
cargo test -p gm1-sim --example redevelop
cargo test -p gm1-sim --example film_lab
cargo test -p gm1-sim --example render_ui_workflow_media
# Python LUT and staging tests invoke this standalone executable.
cargo build -p gm1-sim --release

echo "==> [5/6] Python, Z3 CEGIS & Unicorn ARMv7-A test suite"
PYTHON="${ROOT}/.venv/bin/python"
if [[ ! -x "$PYTHON" ]]; then
    PYTHON="python3"
fi
"$PYTHON" -m unittest discover -s tests -v

echo "==> [6/6] Lean 4 formal proofs (formal/)"
LAKE_BIN="$(command -v lake || true)"
if [[ -z "$LAKE_BIN" && -x "$HOME/.elan/bin/lake" ]]; then
    LAKE_BIN="$HOME/.elan/bin/lake"
fi
if [[ -n "$LAKE_BIN" ]]; then
    (cd "$ROOT/formal" && "$LAKE_BIN" build)
    "$PYTHON" tools/verification.py --lean "$LAKE_BIN"
else
    echo "Missing lake. Install elan and Lean to run the proof gate." >&2
    exit 1
fi

echo "==> All CI checks passed!"
