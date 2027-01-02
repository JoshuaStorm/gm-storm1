# Co-Simulation Semantic Coverage Contract

This contract supplements the generated verification matrix. Line, region,
function, instruction, and theorem counts are reachability evidence, not proof
that a hardware boundary was validated.

## Required scenario record

A scenario claimed to cover a hardware boundary must retain explicit evidence for:

1. **State:** initial and final firmware state, mailbox/ring contents, stock
   fallback versus swallow/pass-through decisions, and preservation of unrelated
   state.
2. **Ordering:** hook entry/exit, mailbox publication, ARM IPC dispatch and
   callback, OSD draw/swap/flip, cache maintenance/barriers, and DMA completion,
   where applicable. Final-memory dumps alone do not establish ordering.
3. **Timing and DMA:** task preemption, interrupts, frame boundaries, DMA start/
   completion, timeout, dropped or stale data, and deadlines only when supported
   by device evidence.
4. **Cache and MMIO:** exact address ranges, L1/L2 clean/invalidate operations,
   barriers, MMIO side effects, aliases, and DMA coherency.
5. **Failures:** invalid lengths or pointers, malformed configuration, MMIO/DMA
   faults and timeouts, partial completion, reset/power-off, and rollback or
   prevention of memory corruption.
6. **Fidelity:** each device behavior is labeled modeled, stubbed, or unmodeled;
   behavior is modeled only when supported by device evidence.

## Layer blind spots

| Layer | Logic that high coverage can still miss |
|---|---|
| Rust/Miri | Host-only paths, ARM assembly, raw-pointer integration, and device side effects. |
| Python tooling | Skipped scenarios, incorrect stimulus, harness bugs, and final-state-only assertions. |
| Unicorn | MMIO side effects, caches, DMA, interrupts, concurrency, and timing despite PC reachability. |
| Lean/Anneal/Z3 | Properties outside the proved statements and integration with real hardware. |
| Co-simulation | Transient ordering hidden by dumps, patched-hook differences, and simulator/image skips. |
| Physical hardware | Behavior not exercised by the chosen stimuli; automation never replaces device evidence. |

## Acceptance rule

Mark a scenario semantically covered only when every applicable observation above
has an explicit passing assertion or trace. Otherwise report the missing behavior
as a gap. A coverage percentage must not hide an unobserved state transition,
ordering requirement, timing/DMA assumption, cache operation, or failure mode.

MMIO, compositor, RTOS scheduling, DMA, cache, and power behavior require
physical-hardware verification before automated co-simulation is called
hardware-equivalent.

## Known gaps

The true six-plane AVIO compositor, stock consumer task queue, multi-key chords,
mode-dial rotation during menus, and power-off/lens-retract sequencing remain
unmodeled until device evidence and corresponding scenarios exist.
