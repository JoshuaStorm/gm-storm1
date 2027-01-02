# GM-STORM1 co-simulation semantic coverage contract

Line, region, function, and instruction coverage are diagnostics, not hardware validation. A capability is semantically covered only when a named scenario records its stimulus, initial state, ordered observations, and passing result.

Each scenario record must contain: scenario ID; firmware/image and model hashes; initial registers/memory; stimulus; expected and actual ordered events; memory/register dumps or trace references; and an explicit pass/fail result. Missing evidence means not validated.

**Required observations.** A scenario must observe the behavior relevant to its claim:

- Hardware: MN103 and ARMv7-A execution, MMIO reads/writes, interrupts, AVIO plane composition/scanout, DMA, cache maintenance, barriers, reset, and power transitions.
- State transitions: input press/release/chords/dials, shell/menu/mode changes, IPC producer/consumer transitions, and framebuffer swap/flip/commit transitions.
- Ordering and timing: event order, mailbox publication before consumption, DMA completion before dependent access, cache maintenance and barriers in the direction required for each DMA/device transfer, and scanout versus flip deadlines or tolerances.
- Failure modes: MMIO fault or timeout, invalid address/length, interrupted or short transfer, reset/power loss during transfer, stale-cache use, and corrupted shared state.

Only behaviors supported by hardware documentation or physical-flash traces may be modeled as equivalent. Record the evidence and any timing/model divergence; otherwise mark the behavior unmodeled. In particular, the true six-plane AVIO compositor at `0x9C01_6C00..6F00` (Plane 6 at `0x9C01_6D96` and Plane 2/3 CLUT at `0x9C01_6E42`/`6E82`), stock consumer-task behavior, and MMIO/RTOS/DMA behavior remain unvalidated until device-backed evidence exists.

Python may only drive scenarios and collect/check observations in thin tooling. Firmware decisions and state machines must remain in Rust.

High-coverage blind spots that must be reported separately include: Rust cfg/unsafe/raw-pointer and host-only paths; Python harness skips, bad address translation, and final-state-only assertions; Unicorn CP15/MMU/DMA/AVIO or NEON model gaps; Lean proofs with stronger assumptions than the runtime; co-simulation snapshots that hide transient ordering; and physical-only races, power, and timing faults.

Coverage reports must list semantic scenario IDs and observed events separately from numeric coverage. A high percentage must never be presented as proof of physical-hardware correctness.
