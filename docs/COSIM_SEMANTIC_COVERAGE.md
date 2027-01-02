**GM-STORM1 semantic co-simulation coverage contract**

Line, region, function, and instruction percentages measure execution only. A co-simulation
scenario is semantically covered only when its recorded evidence establishes every applicable
item below. Otherwise, mark that item unmodeled or hardware-only; never infer semantic
coverage from a coverage percentage.

- **Hardware behavior:** MMIO address, access width, value, read/write side effects, reset
  defaults, GPIO/dial/key input, IPC mailboxes, AVIO plane/scanout behavior, and DMA engines
  actually exercised.
- **State transitions:** task/mode/shell state, buffer ownership, producer/consumer state,
  legal transitions, and rejection of illegal transitions.
- **Ordering:** the observed happens-before sequence for CPU stores, MMIO writes, barriers,
  interrupts, task switches, DMA starts/completions, scanout, and stock fallback.
- **Timing and DMA:** step/cycle timestamps when supported, descriptor setup, transfer start
  and completion, timeout, and when transferred data becomes visible. An unordered trace
  must not be reported as cycle-accurate.
- **Cache and failure modes:** clean/invalidate ranges, L1/L2 visibility, barriers, faults,
  MMIO/DMA errors, interrupted transfers, reset, and power-off where applicable.

Label every item as co-sim observed, hardware observed, or unmodeled. Model MMIO side
effects, DMA, cache coherence, and timing more closely only when supported by hardware
traces or other independent evidence; otherwise retain the abstraction and require
physical-hardware verification.

Rust, Python tooling, Unicorn, Lean, co-simulation, and physical hardware have distinct
blind spots: target code generation, trace extraction, device semantics, proved-but-unexecuted
properties, shared model assumptions, and unobserved electrical/timing behavior respectively.

Core firmware logic remains in Rust. Python is permitted only as thin external tooling for
trace capture, packaging, and reporting, never as core firmware logic.
