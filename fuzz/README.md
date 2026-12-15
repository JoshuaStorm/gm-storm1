# Host verification

Run `tools/fuzz.sh` from the repository with nightly Rust and cargo-fuzz installed.
The isolated workspace keeps libFuzzer and proptest out of firmware dependencies.
Set FUZZ_RUNS for longer campaigns. Keep the minimized proptest seed under version control.

The import target checks publication, model serialization, truncated weights and
CRC-correct configuration mutations. The frame target uses real allocated buffers,
bounded dimensions, invalid descriptors and multi-frame histories. Run Miri with
the filters in the verification workflow for pointer and aliasing checks.

The Lean bounds and Miri executions complement the four Linux Anneal requests.
Kani is a candidate for checking small bounded arena allocations. A whole 33³
table and the ARM inline assembly are unsuitable as a first bounded Rust harness.
No Kani or end-to-end machine-code proof is claimed here.
