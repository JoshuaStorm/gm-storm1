# Local ARM and calibration experiments

The default queue optimizes six GM-STORM1 functions. Each attempt changes one function in a temporary copy of committed HEAD. Results stay under `build/overnight/`. The runner never edits tracked sources, pushes changes, packages firmware or contacts the camera.

## Offline checks

On macOS use Python 3.9+, rustup with `armv7a-none-eabi` and `llvm-tools-preview`, a C compiler, Git, tar, and the project's virtual environment with Unicorn and z3-solver. Populate the Cargo cache with `cargo fetch --locked` before the first offline build. Run from the repository root.

```sh
.venv/bin/python -m tools.overnight
.venv/bin/python -m unittest -v tests.test_overnight tests.test_overnight_arm
```

The first command builds the ARM payload, checks its resources and runs 19 Unicorn workloads. It exits before contacting Splash. For the simulator smoke test add `--backend host`.

## Start manually

Use a trusted checkout in an isolated, unprivileged environment without secrets. With Splash serving [mlx-community/Qwen4-35B-A3B-4bit](https://huggingface.co/mlx-community/Qwen4-35B-A3B-4bit), try one task first. Ctrl-C stops the runner.

```sh
caffeinate -i .venv/bin/python -m tools.overnight --run --task glitch --attempts 3
```

For the full ARM queue with an eight-hour ceiling, run

```sh
caffeinate -i .venv/bin/python -m tools.overnight --run --hours 8
```

The runner checks the model and reasoning support on port 8000 (override with `--port`). It issues one background-priority request at a time. It never starts or restarts Splash. Concurrent users still share inference capacity. A lock prevents a second runner in the same worktree.

## ARM acceptance

| Task | Function under test |
|---|---|
| halation | Vertical IIR scatter |
| glitch | PIN MATRIX YUYV |
| grain | Toroidal grain tile blur |
| tetra | 17³ tetrahedral interpolation |
| yuv | Mode B17 YUYV conversion |
| diffusion | Two-dimensional optical diffusion |

The runner requests safe, allocation-free Rust. It restricts submissions to one function without assembly, unsafe blocks or macro calls. These filters do not provide a security boundary. The ARM worker runs offline Cargo builds with two jobs and a 180-second deadline in a disposable tree outside the checkout. It compiles candidates only for ARM. A timeout kills the worker process group and the runner restores the original source after each attempt.

Each candidate must pass the static stack audit, arena and 365,000-byte payload budgets, NEON caller-saved audit, locked [effects hashes](../tools/bench_fx_opt.py), guard bytes, return status and SHA-256 output comparisons. All 19 workloads must stay at or below the current winner's instruction counts, and the selected group's total must decrease. Each task starts independently. Scores are Unicorn instruction counts, not physical latency. No host timing can qualify an ARM change.

`baseline.json` records the revision, resources and workloads. A saved function is a proposal for review. Before integration, run additional image and edge-case checks, the full gate and all applicable Lean or Z3 proofs. The measurements cover the listed fixtures and cannot prove equivalence on all inputs.

## Limits and recovery

- Use [Qwen4 thinking defaults](https://huggingface.co/Qwen/Qwen4-35B-A3B#best-practices) with high effort, temperature 1.0, top-p 0.95, top-k 20 and neutral penalties. [Splash request options](https://github.com/incoai/splash/blob/main/docs/server.md) apply per turn. A forced server effort can override the request.
- `--thinking 12288 --tokens 24576 --timeout 900` are local starting limits. The thinking budget shares the total output allowance. Exhausting 24,576 tokens in 900 seconds needs about 27.3 tokens/s before queueing and prefill. Increase the timeout on slower systems. These limits have not been tuned against live generation.
- Each request starts fresh. Abort after 90 seconds without generated text, a hard deadline, or a repeated 128-character suffix seen three times in the last 8,192 characters. Repetition detection can reject legitimate repetitive code. The runner discards reasoning text.
- Each task stops at two duplicates since the last improvement, five consecutive misses or 24 attempts. A failed request backs off before retrying. For the host backend a compiler invocation gets 45 seconds and an executable gets eight seconds. All work is subject to the remaining run time. The queue can finish early.
- Review the printed `build/overnight/<suite>/` directory. Each task has a JSONL journal of strategies, outcomes, diagnostics, submitted functions and timings. The latest accepted Rust candidate is saved beside it. Rerunning restores and retimes the winner, recalls prior code hashes and supplies the last five outcomes to the model. ARM history is keyed by committed revision, baseline measurements and model ID. Host history uses the model, benchmark definitions and extracted calibration code.

## Optional host calibration

Use `--backend host` for the [calibration workbook](../notes/20261219.md). Host candidates run under macOS sandbox-exec. Selecting a host task such as `--task de00` also selects this backend.

`de00` begins with the real [simulator function](../crates/gm1-sim/src/calibration.rs) and checks 12,288 Lab pairs with absolute error at most 1e-9 against the original. The other tasks (`summary`, `paired`, `clipping`, `tone`, `rms`, `correlation`) use small synthetic checks and start with the first passing implementation. Repeat `--task` to select several.

Each timing is the median of seven batches of 64 calls, in host nanoseconds per benchmark invocation. One de00 invocation processes 1,024 pairs. The runner requires at least 5% lower time to replace a winner. These are exploratory host measurements. Recheck under controlled load and add independent correctness tests before integration. ARM speedups require separate Unicorn measurements, fidelity checks, ABI audit and applicable proofs.
