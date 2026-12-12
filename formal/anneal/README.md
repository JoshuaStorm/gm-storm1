# Anneal (`cargo-anneal`) MIR-Level Verification Scaffold

This directory holds the `cargo-anneal` proof scaffold (`Spec.lean`, `Proof.lean`) for
verifying pure-Rust MIR kernels in `crates/gm1-lut` directly against `rustc` MIR.

## Platform Note
`cargo-anneal v0.2.0-alpha.18` compiles natively on macOS ARM64 (`cargo anneal init`,
`cargo anneal inspect`), while its downloadable alpha verification toolchain (`cargo anneal setup`)
currently requires `x86_64-unknown-linux-gnu` with glibc.

- **On macOS / local CI (`./tools/ci.sh`):** Native Lean 4.36.0 (`cd formal && lake build`)
  verifies all bit-vector `bv_decide` proofs (`Gm1Formal.Tetrahedron`, `Gm1Formal.GrainNeon`,
  `Gm1Formal.YuvRgb`, `Gm1Formal.Armv7Neon`), and `tools/superopt/cegis_arm.py` runs Z3 CEGIS
  synthesis + compiled ARMv7-A NEON disassembly checks.
- **On x86-64 Linux (or via Docker `linux/amd64`):**
  ```sh
  cargo anneal setup
  cargo anneal verify \
    --manifest-path crates/gm1-lut/Cargo.toml \
    --proof-dir formal/anneal \
    --select gm1_lut::pipeline::select_tetrahedron_33
  ```
  Or via Docker:
  ```sh
  docker build -f formal/anneal/Dockerfile -t gm1-anneal .
  docker run --rm gm1-anneal
  ```
