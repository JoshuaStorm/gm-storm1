#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "==> [1/5] Rust formatting check"
cargo fmt --all -- --check

echo "==> [2/5] Rust clippy lints (host)"
cargo clippy --workspace --all-targets -- -D warnings

echo "==> [3/5] Rust unit & integration tests (host)"
cargo test --workspace

echo "==> [4/5] ARMv7-A bare-metal release cross-build & flat binary extraction"
cargo build -p gm1-firmware --target armv7a-none-eabi --release --bin gm1-payload
LLVM_BIN="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | awk '/host:/{print $2}')/bin"
mkdir -p build
"$LLVM_BIN/llvm-objcopy" -O binary target/armv7a-none-eabi/release/gm1-payload build/gm1-payload.bin
echo "    gm1-payload.bin size: $(wc -c < build/gm1-payload.bin | tr -d ' ') bytes"

echo "==> [5/5] Python & Unicorn ARMv7-A test suite"
PYTHON="${ROOT}/.venv/bin/python"
if [[ ! -x "$PYTHON" ]]; then
    PYTHON="python3"
fi
"$PYTHON" -m unittest discover -s tests -v

echo "==> All CI checks passed!"
