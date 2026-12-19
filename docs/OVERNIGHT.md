# Local calibration experiments

Use this macOS tool to propose and time isolated Rust functions for the [December 19 workbook](../notes/20261219.md). It requires Python 3.9+, rustup with rustc, and macOS sandbox-exec. Run from the repository root.

## Offline checks

```sh
python3 -m tools.overnight
python3 -m unittest -v tests.test_overnight
```

The first command compiles the existing simulator CIEDE2000 implementation and checks it in the sandbox. The tests include a simulated repeating reply, incorrect and correct pixel clipping functions, a duplicate reply, a timeout and recovery from a partial journal. Neither command sends inference requests.

## Start manually

With Splash already serving [mlx-community/Qwen4-35B-A3B-4bit](https://huggingface.co/mlx-community/Qwen4-35B-A3B-4bit) on localhost, try one task first. Use Ctrl-C to stop.

```sh
caffeinate -i python3 -m tools.overnight --run --task de00 --attempts 3
```

To run the full queue for up to eight hours, omit the task and attempt overrides.

```sh
caffeinate -i python3 -m tools.overnight --run --hours 8
```

The runner checks the model and reasoning support on port 8000 (override with `--port`). It issues one background-priority request at a time. It never starts or restarts Splash. Concurrent users still share inference capacity. A lock prevents a second runner in the same worktree.

The model supplies a Rust function. The runner compiles it in a temporary directory and executes it under a separate macOS sandbox with network and file writes denied. Treat generated code as untrusted. Use a disposable, unprivileged environment without secrets for unattended execution. The tool does not edit tracked sources, invoke Git, run model-supplied shell commands or access a camera.

## Limits and recovery

- Use [Qwen4 thinking defaults](https://huggingface.co/Qwen/Qwen4-35B-A3B#best-practices) with high effort, temperature 1.0, top-p 0.95, top-k 20 and neutral penalties. [Splash request options](https://github.com/incoai/splash/blob/main/docs/server.md) apply per turn. A forced server effort can override the request.
- `--thinking 12288 --tokens 24576 --timeout 900` are local starting limits. The thinking budget shares the total output allowance. Exhausting 24,576 tokens in 900 seconds needs about 27.3 tokens/s before queueing and prefill. Increase the timeout on slower systems. These limits have not been tuned against live generation.
- Each request starts fresh. Abort after 90 seconds without generated text, a hard deadline, or a repeated 128-character suffix seen three times in the last 8,192 characters. Repetition detection can reject legitimate repetitive code. The runner discards reasoning text.
- Each task stops at two duplicates since the last improvement, five consecutive misses or 24 attempts. A failed request backs off before retrying. A compiler invocation gets 45 seconds and an executable gets eight seconds. All work is subject to the remaining run time. The queue can finish early.
- Review the printed `build/overnight/<suite>/` directory. Each task has a JSONL journal of strategies, outcomes, diagnostics, submitted functions and timings. The latest accepted Rust candidate is saved beside it. Rerunning restores and retimes the winner, recalls prior code hashes and supplies the last five outcomes to the model. The suite changes when the model ID, benchmark definitions or extracted calibration code changes.

## Interpreting results

`de00` begins with the real [simulator function](../crates/gm1-sim/src/calibration.rs) and checks 12,288 Lab pairs with absolute error at most 1e-9 against the original. The other tasks (`summary`, `paired`, `clipping`, `tone`, `rms`, `correlation`) use small synthetic checks and start with the first passing implementation. Repeat `--task` to select several.

Each timing is the median of seven batches of 64 calls, in host nanoseconds per benchmark invocation. One de00 invocation processes 1,024 pairs. The runner requires at least 5% lower time to replace a winner. These are exploratory host measurements. Recheck under controlled load and add independent correctness tests before integration. ARM speedups require separate Unicorn measurements, fidelity checks, ABI audit and applicable proofs.
