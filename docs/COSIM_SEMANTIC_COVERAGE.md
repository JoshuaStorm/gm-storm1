# Cosimulation Semantic Coverage Contract

Normative companion to Layer 4 of `docs/VERIFICATION_COVERAGE.md`. It applies to
`tests/e2e/test_mn103_arm_cosim.py` and related co-simulation and hardware tests.

## Coverage rule

Line, region, instruction, function, and theorem counts are supporting metrics only. A
scenario contributes to semantic coverage only when its trace and assertions demonstrate
the named behavior at the hardware/firmware boundary. Record initial state, stimulus,
ordered events, observed outputs, and unmodeled behavior. Use distinct statuses:
`hardware-observed`, `co-sim-asserted`, and `unmodeled`; do not collapse them into one
percentage. Each scenario asserts the applicable dimensions below and identifies any
that remain unmodeled.

## Required observations

- **Hardware behavior:** MN103/ARM execution, GPIO/key/dial input, IPC mailboxes and
  interrupts, AVIO plane composition/scanout, SDRAM aliases, MMIO accesses, DMA
  descriptors/transfers/completion, and cache maintenance. Assert externally visible
  state, not only reached PCs or final shared memory.
- **State transitions:** legal and illegal sequences for cold start, shell/HUD, live
  preview, capture/pre-JPEG, slot save/restore, repeated events, and recovery.
- **Ordering:** producer/consumer order, draw/swap/flip, CPU/DMA and dual-CPU visibility,
  IPC acknowledgement, and task/interrupt preemption.
- **Timing and DMA:** budgets/timeouts, partial or backpressured transfers, dropped or
  stale frames, and transfer-completion ordering.
- **Cache and failures:** L1/L2 clean/invalidate and barriers relative to DMA, alias
  visibility, MMIO/DMA faults, malformed/truncated inputs, reset, and power loss.

## Layer-specific blind spots

- **Rust:** unsafe/raw-pointer contracts, overflow/alignment, undefined behavior, and
  host/ARM differences.
- **Python:** divergence between tooling, patched images, stubs, and Rust firmware.
  Core firmware logic must remain in Rust; Python is limited to packaging, research,
  and thin wrappers.
- **Unicorn:** incomplete MMIO, CP15/cache, DMA, interrupt, and RTOS timing models.
- **Lean/formal:** proofs are conditional on their assumptions; a register audit is not
  full instruction or hardware semantics.
- **Co-simulation:** equal final memory can hide wrong ordering, timing, or faults;
  skipped simulators/images are not coverage.
- **Physical hardware:** co-simulation does not establish electrical, MMIO, DMA, cache,
  or scanout correctness.

## Evidence and emulation

Where hardware evidence supports it, reproduce documented MMIO/DMA/cache behavior and
compare ordered traces with hardware logs. Otherwise label the behavior `unmodeled`
and require physical-hardware verification before claiming validation.
