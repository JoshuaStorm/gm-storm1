# Autoresearch for ARMv7-A & README Metrics

The default queue covers eight ARMv7-A GM-STORM1 functions (`performance`, `workflows`, `payload`) plus reviewable Markdown proposals for `host-coverage`, `arm-coverage`, `formal`, and `ci` metrics (`--list-metrics`). Each ARM attempt changes one function in a temporary copy of committed HEAD. Results stay under `build/autoresearch/`. The runner never edits tracked sources, pushes changes, packages firmware or contacts the camera.

## Offline checks

On macOS use Python 3.9+, rustup with `armv7a-none-eabi` and `llvm-tools-preview`, a C compiler, Git, tar, and the project's virtual environment with Unicorn and z3-solver. Populate the Cargo cache with `cargo fetch --locked` before the first offline build. Run from the repository root.

```sh
.venv/bin/python -m tools.autoresearch --list-metrics
.venv/bin/python -m tools.autoresearch
.venv/bin/python -m unittest -v tests.test_autoresearch tests.test_autoresearch_arm
```

The second command checks all review contexts, builds the ARM payload, checks its resources and runs 25 Unicorn workloads plus `perf_bench.py`. It exits before contacting Splash.

## Start manually

Use a trusted checkout in an isolated, unprivileged environment without secrets. With Splash serving [mlx-community/Qwen4-35B-A3B-4bit](https://huggingface.co/mlx-community/Qwen4-35B-A3B-4bit), try one task first. Ctrl-C stops the runner.

```sh
caffeinate -i .venv/bin/python -m tools.autoresearch --run --task glitch --attempts 3
```

For the full ARM queue with an eight-hour ceiling, run

```sh
caffeinate -i .venv/bin/python -m tools.autoresearch --run --hours 8
```

The runner checks the model and reasoning support on port 8000 (override with `--port`). It issues one background-priority request at a time. It never starts or restarts Splash. Concurrent users still share inference capacity. A lock prevents a second runner in the same worktree.

## ARM acceptance

| Task | Function under test |
|---|---|
| halation | Vertical IIR scatter |
| glitch | PIN MATRIX YUYV |
| grain | Toroidal grain tile blur |
| mode33 | Packed 33³ tetrahedron selector |
| rebake | Monotonic shaper curve inversion |
| tetra | 17³ tetrahedral interpolation |
| yuv | Mode B17 YUYV conversion |
| diffusion | Two-dimensional optical diffusion |

The runner requests safe, allocation-free Rust. It restricts submissions to one function without assembly, unsafe blocks or macro calls. These filters do not provide a security boundary. The ARM worker runs offline Cargo builds with two jobs and a 180-second deadline in a disposable tree outside the checkout. It compiles candidates only for ARM. A timeout kills the worker process group and the runner restores the original source after each attempt.

Each candidate must pass the static stack audit, arena and 365,000-byte payload budgets (with zero payload growth), NEON caller-saved audit, locked [effects hashes](../tools/bench_fx_opt.py), guard bytes, return status, `perf_bench.py` non-regression checks, and SHA-256 output comparisons. All 25 workloads must stay at or below the current winner's instruction counts, and a selected objective must improve. Each task starts independently. Unicorn instruction counts estimate work. Measuring latency requires physical hardware.

`baseline.json` records the revision, resources and workloads. A saved function is a proposal for review. Before integration, run additional image and edge-case checks, the full gate and all applicable Lean or Z3 proofs. The measurements cover the listed fixtures and cannot prove equivalence on all inputs.

## Limits and recovery

- Use [Qwen4 thinking defaults](https://huggingface.co/Qwen/Qwen4-35B-A3B#best-practices) with high effort, temperature 1.0, top-p 0.95, top-k 20 and neutral penalties. [Splash request options](https://github.com/incoai/splash/blob/main/docs/server.md) apply per turn. A forced server effort can override the request.
- `--thinking 12288 --tokens 24576 --timeout 900` are local starting limits. The thinking budget shares the total output allowance. Exhausting 24,576 tokens in 900 seconds needs about 27.3 tokens/s before queueing and prefill. Increase the timeout on slower systems. These limits have not been tuned against live generation.
- Each request starts fresh. Abort after 90 seconds without generated text, a hard deadline, or a repeated 128-character suffix seen three times in the last 8,192 characters. Repetition detection can reject legitimate repetitive code. The runner discards reasoning text.
- Each task stops at two duplicates since the last improvement, five consecutive misses or 24 attempts. A failed request backs off before retrying. All work is subject to the remaining run time. The queue can finish early.
- Review the printed `build/autoresearch/<suite>/` directory. Each task has a JSONL journal of strategies, outcomes, diagnostics, submitted functions and timings. The latest accepted Rust candidate is saved beside it. Rerunning restores and rechecks the winner, recalls prior code hashes and supplies the last five outcomes to the model. ARM history is keyed by committed revision, baseline measurements and model ID.

## Overnight round-robin and PR monitoring

`tools/autoresearch/round_robin.py` provides a separate review-only loop for four rotating
categories: moving Python logic into Rust, behavior-preserving performance work, dead-code
cleanup/deduplication, and cosim/validation fidelity. Core firmware logic must remain in
Rust; Python is permitted only for thin tooling around firmware (packaging, research, and
wrappers). The cosim category emphasizes a
semantic coverage contract—required behaviors, transitions, ordering, timing/DMA, and
failure modes—rather than treating a line or instruction percentage as proof of coverage.
It writes proposals and JSONL journals under `build/autoresearch/`; it never edits tracked
sources, commits, pushes, packages firmware, or contacts hardware.

Use the Splash model explicitly (the default is `PI_MODEL` when present):

```sh
.venv/bin/python -m tools.autoresearch.round_robin --run \
  --model mlx-community/NemoChonk-Nano-95B-A7B-Preview-oQ4e-mtp \
  --workers 2 --until 2027-01-02T10:00:00-05:00
```

`--workers N` (default 1, maximum 8) starts independent worker processes. A shared,
lock-protected scheduler preserves round-robin order across workers; each worker has its
own lock and journal. The pool lock still prevents concurrent runners from competing for
the same inference queue. Choose a worker count based on available memory and Splash
capacity. `--once` is useful for a smoke proposal; without `--run`, the command performs
only offline checks. `--stall-hours 1` (the default) stops the pool after one hour without
a new non-duplicate proposal; duplicates and failures do not reset the shared watchdog.
This is a research-progress signal, not a claim of a validated code improvement. The
10:00 AM deadline remains a hard stop.

Monitor PR #132 independently every 30 minutes until the same deadline:

```sh
.venv/bin/python tools/monitor_pr.py --run --pr 132 --interval 1800 \
  --until 2027-01-02T10:00:00-05:00 --notify
```

The monitor records baseline and subsequent head/updated-at changes under
`build/pr-monitor/` and optionally emits a macOS notification. It does not comment on or
modify the PR.

### Harvested proposals

`tools/autoresearch/harvest.py` periodically turns clear, diff-bearing proposals into
isolated code PRs based on `origin/main` (override with `--base` and `--base-branch`).
A proposal must contain exactly one fenced unified diff and a validation plan; unclear
proposals are skipped rather than turned into documentation-only PRs. Cosim proposals
must include a concrete test, emulator, or other code change; documentation alone is not
harvestable. The harvester checks paths and rejects Python changes under core firmware
crates, applies the diff only in a temporary worktree, and runs the full repository CI
hook before pushing. It deduplicates proposal digests across workers and looks up open
`AUTORESEARCH` PRs by changed-file target: incremental work updates that PR with a new
commit instead of opening another PR. Conflicting or unclear updates remain local for
review. Each PR is titled and labeled `[AUTORESEARCH]`/`AUTORESEARCH` and still requires
human review and any necessary physical-hardware validation. Every harvested PR includes
the Rust-only core-firmware/Python-tooling constraint.

```sh
.venv/bin/python -m tools.autoresearch.harvest --run --interval 3600 \
  --until 2027-01-02T10:00:00-05:00 --max-prs 3
```

Harvest state, skipped unclear proposals, and errors are recorded in
`build/autoresearch/harvest.jsonl`. Failed validated harvests are retried; successful or
deliberately skipped proposal digests are not duplicated. The harvester uses isolated
worktrees and runs the repository commit hook/CI before pushing.
