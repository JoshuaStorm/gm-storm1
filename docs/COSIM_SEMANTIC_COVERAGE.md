# Co-simulation semantic coverage contract

This contract supplements `docs/VERIFICATION_COVERAGE.md`. Existing line, region,
function, and instruction-reachability metrics remain unchanged. High coverage of those
metrics does not by itself establish semantic coverage.

## Required observations

A capability is semantically covered only when a checked-in scenario records and checks:

| Obligation | Required observation |
|---|---|
| Hardware behavior | The exact GPIO/MMIO/AVIO/IPC access or side effect, including address, width, value, and direction where applicable; a final RAM dump alone is insufficient. |
| State transitions | Initial and final state plus each transition exercised, including press/release, shell/mode changes, and task or IPC handoff. |
| Ordering | An ordered event trace for CPU writes, interrupts/task switches, DMA start/completion, cache maintenance, and scanout/flip when those events are in scope; equal final memory is insufficient. |
| Timing and DMA | Modeled cycle/budget/deadline evidence where available, plus DMA address, length, direction, completion, and error ordering. Otherwise mark timing/DMA unmodeled. |
| Cache and coherence | Architecturally visible clean/invalidate/barrier effects and relevant address aliases; a shared-memory dump alone does not prove cache coherence. |
| Failure modes | Budget exhaustion/timeout, invalid input or configuration, MMIO/DMA error, interruption, and recovery where in scope, with the expected error and absence of unintended state/output changes. |

Each scenario record must include the stimulus, firmware/image hashes, model version, expected and actual observations, an ordered trace or an explicit statement that the trace is absent, and a status:

- `modeled`: the automated model observed the behavior; this is not physical-hardware proof.
- `hardware-confirmed`: independent physical-hardware evidence also matches, with a reference.
- `unmodeled`: the required observation is absent; the capability must not be counted as semantically covered.

A skip, timeout, missing trace, or failed assertion is not a passing semantic observation.

## Initial classification from the existing matrix

- Stage 6 input-hook final stop/register/mailbox behavior is modeled; the stock consumer task queue and power-off/lens-retract sequence remain unmodeled.
- Direct Plane 6 RGBA buffer inspection is modeled; true six-plane AVIO scanout composition remains unmodeled.
- The tested shared-SDRAM alias is modeled; general DMA ordering and cache coherence remain unmodeled without traces.

## Emulation fidelity

Retain execution of the real AM33-2 image and ARM payload. Where hardware evidence supports a peripheral side effect, model that side effect at the MMIO, DMA, cache, or scanout boundary instead of substituting a direct memory write or final-buffer inspection.
Record every modeling assumption separately. Do not infer unobserved timing, DMA, cache, or AVIO behavior from instruction reachability.

## Layer blind spots

Rust host coverage can miss ARM-only assembly, unsafe pointer contracts, and MMIO/DMA ownership.
Python tooling can skip scenarios, use stale images, or encode the same wrong address map as the model.
Unicorn reachability can miss CP15 cache/MMU behavior, peripheral side effects, exceptions, and timing.
Lean proofs can be correct for an incomplete specification or an incorrect hardware model.
Co-simulation can agree because both sides share stubs or assumptions, while final-memory comparison hides intermediate ordering.
Physical hardware can vary with configuration and environment; a passing sample is not a universal proof.
