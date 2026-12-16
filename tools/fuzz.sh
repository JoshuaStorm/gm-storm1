#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test --locked --manifest-path fuzz/Cargo.toml --test properties
for target in imports frames; do
    mkdir -p "fuzz/corpus/$target"
    cp fuzz/seeds/"$target"/* "fuzz/corpus/$target/"
    cargo +nightly fuzz run "$target" -- -runs="${FUZZ_RUNS:-2000}" -max_len=4096
done
