# Anneal (`cargo-anneal`) MIR-Level Verification Scaffold

This directory holds the `cargo-anneal` verification request (`request.json`), starter proof
files (`Spec.lean`, `Proof.lean`), and `Dockerfile` for verifying pure-Rust MIR kernels in
`crates/gm1-lut/src/verified_kernels.rs` directly against `rustc` MIR.

## Platform & Integrity Guard Note
1. `cargo-anneal v0.2.0-alpha.18`'s prebuilt toolchain (`cargo anneal setup`) currently requires
   native `x86_64-unknown-linux-gnu` with glibc.
2. On Apple Silicon macOS via Docker Desktop (`linux/amd64`), Rosetta 2 maps `/run/rosetta/rosetta`
   into `rustc`'s process address space, which `cargo-anneal`'s strict `/proc/self/maps` sysroot
   integrity guard intentionally rejects (`loaded executable mapping /run/rosetta/rosetta does not
   belong to verified sysroot`).
3. Therefore:
   - **On Apple Silicon macOS (local `./tools/ci.sh`):** Native Lean 4.36.0 (`cd formal && lake build`)
     verifies all 12 machine-checked `bv_decide` theorems (`Gm1Formal.Armv7Neon`,
     `Gm1Formal.Tetrahedron`, `Gm1Formal.GrainNeon`, `Gm1Formal.YuvRgb`), and
     `tools/superopt/cegis_arm.py` runs Z3 CEGIS synthesis + NEON ABI register audits.
   - **On native x86-64 Linux (e.g., GitHub Actions `ubuntu-latest` via `.github/workflows/formal-verify.yml`):**
     ```sh
     cargo install --locked cargo-anneal --version 0.2.0-alpha.18
     cargo anneal setup --clear-old < /dev/null
     cargo anneal verify --request formal/anneal/request.json --receipt-out anneal_receipt.json
     ```
