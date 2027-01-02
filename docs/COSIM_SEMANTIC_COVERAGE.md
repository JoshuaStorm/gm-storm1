# Co-simulation Semantic Coverage Contract

Coverage means observed behavior, not executed lines.
A scenario is covered only when its test asserts the listed observable state, memory, register, interrupt, or ordering property and retains a result artifact. Line, region, function, and PC coverage remain secondary metrics. Each scenario must be labeled `modeled`, `assumed`, `unmodeled`, or `device-verified`, with evidence and a test/result link; skipped tests or waivers are not covered.

## Required semantic scenarios

| ID | Required behavior and observation |
|---|---|
| MMIO | Documented AM33-2 and UniPhier AVIO/IPC register behavior: reset/read values, writable bits, status/W1C effects, and side effects. Record address, value, and resulting state; reject or explicitly report unsupported accesses. |
| STATE | Input/menu/configuration transitions, including shell open/close, press/release, ring-buffer preservation, draw/swap/flip buffer ownership, and save/restore. Assert initial and final state and absence of unintended clobbering. |
| ORDER | AM33 hook -> mailbox/shared SDRAM -> ARM IPC dispatch/callback -> OSD operation. Assert happens-before ordering and stock fallback when the shell is closed, with negative controls. |
| TIMING-DMA | Task/IRQ interleaving, DMA start/completion, and CPU/DMA buffer ownership. Use measured or datasheet-backed timing; otherwise mark timing unmodeled and do not claim race coverage. |
| CACHE | L1/L2 clean/invalidate and barriers on both CPUs, including DMA-visible memory and stale-data prevention. Observe memory after required barriers, not just CP15 instruction reachability. |
| SCANOUT | AVIO six-plane composition of Video, Plane 6, and Plane 2/3 CLUT, including flip boundaries and alpha/CLUT behavior. Model only with device evidence; otherwise report it as unmodeled. |
| FAIL | Invalid lengths/addresses, MMIO errors, DMA timeout/interruption, failed save/restore, and power-off/reset. Assert defined error/fallback behavior and no partial-state corruption. |

## Blind spots that percentages can hide

- Rust host tests can miss ARM-only assembly, raw-pointer contracts, MMIO, and task interactions.
- Python harnesses can skip, patch away production paths, or share incorrect assumptions with firmware.
- Unicorn can execute instructions without modeling CP15, MMU, interrupts, DMA, or device timing.
- Lean proofs cover only their stated properties and assumptions, not hardware integration.
- Co-simulation can miss mismatched memory maps, aliases, synchronization, and stub behavior.
- Physical hardware can reveal timing, power, and peripheral behavior omitted by simulation; simulation does not substitute for device verification.

## Firmware and evidence boundaries

Core firmware logic remains in Rust. Python is limited to test orchestration, packaging, research, and thin wrappers, not core firmware logic.

Do not infer MMIO, DMA, cache, or timing behavior without a cited hardware, datasheet, or measurement source. Where such evidence exists, encode the behavior in the co-simulation model and assert its observable effect. Otherwise report it as unmodeled and require physical-hardware verification for related claims.
