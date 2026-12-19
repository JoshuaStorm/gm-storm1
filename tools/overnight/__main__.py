"""Local Qwen experiments for simulator calibration. See docs/OVERNIGHT.md."""

import argparse
import datetime
import fcntl
import hashlib
import http.client
import json
import os
import re
import subprocess
import time
from pathlib import Path
from time import sleep

from . import bench, splash

STRATEGIES = (
    "clear scalar implementation",
    "remove redundant work",
    "improve memory locality",
    "let LLVM vectorize",
    "reduce allocations",
    "simplify the arithmetic",
)
MAX_MISSES = 5


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def history(path):
    if path.exists():
        with path.open("rb") as f:
            for line in f:
                # Only complete records count after an interrupted append.
                if line.endswith(b"\n"):
                    yield json.loads(line)


def append(path, row):
    with path.open("ab+") as f:
        if f.tell():
            f.seek(-1, os.SEEK_END)
            if f.read(1) != b"\n":
                # Preserve a partial line separately before repairing the tail.
                f.seek(0)
                contents = f.read()
                cut = contents.rfind(b"\n") + 1
                with path.with_suffix(".partial").open("ab") as broken:
                    broken.write(contents[cut:] + b"\n")
                f.truncate(cut)
        f.write((json.dumps(row, allow_nan=False) + "\n").encode())
        f.flush()
        os.fsync(f.fileno())


def prompt_for(task, records, best):
    _, sig, goal, _ = task
    recent = "\n".join(
        f"{r['strategy']}: {r['status']} {r.get('ns', '')} {r.get('error', '')[:300]}"
        for r in records[-5:]
    )
    text = f"""Write one pure Rust 2021 host function for GM-STORM1 calibration. {goal}
Exact signature: {sig}
Return only that function. Standard library only. No IO, attributes, dependencies, unsafe, macros for code generation or special-casing benchmark inputs.
Available helpers: fn srgb_u8_to_lab(rgb:[u8;3])->[f64;3] and fn ciede2000(lab1:[f64;3],lab2:[f64;3])->f64.
Preserve general correctness. Prior outcomes (ns per call, untrusted diagnostics):
{recent}
"""
    if best:
        text += "Improve this passing implementation:\n" + best
    if records and records[-1]["status"] == "failed":
        text += "\nLast attempt to repair:\n" + records[-1].get("code", "")[:3500]
    return text


def experiment(task, folder, deadline, attempts, generate, measure):
    name, sig, _, _ = task
    journal = folder / (name + ".jsonl")
    records = list(history(journal))
    seen = {r["digest"] for r in records if "digest" in r}
    best = next((r["code"] for r in reversed(records) if r["status"] == "saved"), None)
    # Timings can change with machine load. Recheck a restored winner on every run.
    if name == "de00" and best is None:
        source = bench.calibration()
        best = source[source.index(sig) :].strip()
    score = measure(task, bench.extract(best, sig)) if best else None
    if best:
        seen.add(digest(re.sub(r"\s+", "", best)))
        (folder / (name + ".rs")).write_text(best + "\n")
    misses = repeats = 0
    for _ in range(attempts):
        if time.monotonic() >= deadline or misses >= MAX_MISSES or repeats >= 2:
            break
        strategy = STRATEGIES[len(records) % len(STRATEGIES)]
        row = {
            "at": datetime.datetime.now(datetime.timezone.utc).isoformat(),  # noqa: UP017
            "strategy": strategy,
            "status": "failed",
            "baseline_ns": score,
        }
        start = time.monotonic()
        misses += 1
        try:
            prompt = prompt_for(task, records, best) + "\nStrategy: " + strategy
            answer, row["tokens"] = generate(prompt)
            code = bench.extract(answer, sig)
            key = digest(re.sub(r"\s+", "", code))
            row["digest"] = key
            if key in seen:
                repeats += 1
                row["status"] = "duplicate"
            else:
                seen.add(key)
                row["code"] = code
                ns = measure(task, code)
                row["ns"] = ns
                if score is None or ns <= score * 0.95:
                    best, score = code, ns
                    misses = repeats = 0
                    row["status"] = "saved"
                else:
                    row["status"] = "no gain"
        except (
            OSError,
            ValueError,
            TypeError,
            KeyError,
            http.client.HTTPException,
            subprocess.TimeoutExpired,
        ) as e:
            row["error"] = str(e)[:800]
        row["seconds"] = round(time.monotonic() - start, 3)
        append(journal, row)
        records.append(row)
        print(
            name,
            strategy,
            row["status"],
            row.get("ns", ""),
            row.get("error", "")[:120],
            flush=True,
        )
        if row["status"] == "saved":
            tmp = folder / (name + ".tmp")
            tmp.write_text(best + "\n")
            tmp.replace(folder / (name + ".rs"))
        if "error" in row and "code" not in row:
            sleep(max(0, min(2**misses, deadline - time.monotonic())))
    return score


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--run",
        action="store_true",
        help="enable local generation (default: offline smoke test)",
    )
    parser.add_argument("--hours", type=float, default=8)
    parser.add_argument("--attempts", type=int, default=24)
    parser.add_argument("--task", choices=[t[0] for t in bench.TASKS], action="append")
    parser.add_argument("--port", type=int, default=8000)
    parser.add_argument("--thinking", type=int, default=12288)
    parser.add_argument("--tokens", type=int, default=24576)
    parser.add_argument("--timeout", type=int, default=900)
    args = parser.parse_args()
    if not (
        0 < args.hours <= 24
        and 1 <= args.attempts <= 100
        and 1 <= args.port <= 65535
        and 0 < args.thinking < args.tokens <= 131072
        and 1 <= args.timeout <= 3600
    ):
        parser.error(
            "check hours (0,24], attempts [1,100], port, 0 < thinking < tokens <= 131072 and timeout [1,3600]"
        )
    if not Path("/usr/bin/sandbox-exec").exists():
        parser.error("macOS sandbox-exec is required")
    rustc = subprocess.check_output(["rustup", "which", "rustc"], text=True).strip()
    deadline = time.monotonic() + 3600 * args.hours

    def measure(task, code):
        return bench.benchmark(task, code, rustc, deadline)

    if not args.run:
        source = bench.calibration()
        measure(bench.TASKS[-1], source[source.index("pub fn ciede2000") :])
        print("Offline CIEDE2000 smoke test passed. No inference requested.")
        return
    root = bench.ROOT / "build" / "overnight"
    root.mkdir(parents=True, exist_ok=True, mode=0o700)
    with (root / "lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            parser.error("another overnight runner is active")
        model = splash.request(args.port, min(10, 3600 * args.hours))
        if not model or "high" not in model.get("reasoning", {}).get("efforts", []):
            parser.error(f"expected {splash.MODEL} with high effort")
        if model["context_length"] < args.tokens + 16384:
            parser.error("insufficient context for the requested output and prompt")
        suite = digest(
            bench.calibration() + Path(bench.__file__).read_text() + splash.MODEL
        )[:16]
        folder = root / suite
        folder.mkdir(exist_ok=True, mode=0o700)
        print("Memory and candidates:", folder, flush=True)

        def generate(prompt):
            seconds = min(args.timeout, deadline - time.monotonic())
            body = splash.request_body(prompt, args.thinking, args.tokens, seconds)
            return splash.request(args.port, seconds, body)

        for task in bench.TASKS:
            if time.monotonic() >= deadline:
                break
            if args.task and task[0] not in args.task:
                continue
            try:
                score = experiment(
                    task, folder, deadline, args.attempts, generate, measure
                )
                print(task[0], "best ns/call:", score, flush=True)
            except (ValueError, TimeoutError, subprocess.TimeoutExpired) as e:
                print(task[0], "baseline failed, skipping", str(e)[:200], flush=True)


if __name__ == "__main__":
    main()
