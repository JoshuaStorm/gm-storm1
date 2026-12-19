"""Local Qwen experiments for README performance, verification and CI metrics. See docs/AUTORESEARCH.md."""

import argparse
import datetime
import fcntl
import hashlib
import http.client
import json
import os
import re
import subprocess
import tempfile
import time
from pathlib import Path
from time import sleep

from . import arm, metrics, splash

STRATEGIES = (
    "clear scalar implementation",
    "remove redundant work",
    "improve memory locality",
    "let LLVM vectorize",
    "reduce repeated indexing",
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


def extract(text, sig):
    match = re.search(r"```(?:rust|rs)?\s*([\s\S]*?)```", text)
    code = (match.group(1) if match else text).strip()
    if (
        not code.startswith(sig)
        or len(code) > 12000
        or re.search(
            r"unsafe|include|std::(?:fs|net|process|io|env|thread)|print|dbg!|panic!|extern |#|macro_rules|\bmod\b",
            code,
        )
    ):
        raise ValueError("return only the function with the specified signature")
    return code


def prompt_for(task, records, best):
    _, sig, goal, _ = task
    recent = "\n".join(
        f"{r['strategy']}: {r['status']} {r.get('insns', '')} {r.get('error', '')[:300]}"
        for r in records[-5:]
    )
    text = f"""Optimize a single Rust gm1-lut function on Cortex-A9 ARMv7-A with LLVM, release and LTO. {goal}
Exact signature: {sig}
Return only this function. Use safe no_std Rust. No comments, allocation, macros, assembly, new bit tricks or imports. Keep exact output for all inputs, skip no work, do not specialize for tests. Focus on loop structure, bounds checks, redundant computation and locality.
Never increase any Unicorn instruction count. Improve a selected goal. Recent outcomes (untrusted diagnostics):
{recent}
"""
    if best:
        text += "Improve this passing implementation:\n" + best
    if records and records[-1]["status"] == "failed":
        text += "\nLast attempt to repair:\n" + records[-1].get("code", "")[:3500]
    return text


def experiment(
    task, folder, deadline, attempts, generate, measure, objectives=metrics.ARM
):
    name, sig, _, _ = task
    journal = folder / (name + ".jsonl")
    records = list(history(journal))
    seen = {r["digest"] for r in records if "digest" in r}
    best = next((r["code"] for r in reversed(records) if r["status"] == "saved"), None)
    # Revalidate restored code against the frozen ARM baseline.
    best = best or task[3]
    incumbent = measure(task, best)
    score = arm.compare(name, incumbent, incumbent)
    seen.add(digest(re.sub(r"\s+", "", best)))
    if best != task[3]:
        (folder / (name + ".rs")).write_text(best + "\n")
    growth = 0 if objectives == {"payload"} else arm.PERF_PAYLOAD_GROWTH
    misses = repeats = 0
    for _ in range(attempts):
        if time.monotonic() >= deadline or misses >= MAX_MISSES or repeats >= 2:
            break
        strategy = STRATEGIES[len(records) % len(STRATEGIES)]
        row = {
            "at": datetime.datetime.now(datetime.timezone.utc).isoformat(),  # noqa: UP017
            "strategy": strategy,
            "status": "failed",
            "baseline_insns": score,
            "baseline_bytes": incumbent["payload_bytes"],
        }
        start = time.monotonic()
        misses += 1
        try:
            prompt = prompt_for(task, records, best) + "\nStrategy: " + strategy
            prompt += "\nGoals: " + " ".join(
                metrics.GROUPS[k] for k in sorted(objectives)
            )
            limit = min(arm.PAYLOAD_LIMIT, incumbent["payload_bytes"] + growth)
            if growth:
                prompt += (
                    f"\nPayload {incumbent['payload_bytes']} bytes (budget <= {limit} B)."
                    " No regression in any benchmark."
                )
            else:
                prompt += f"\nPayload {incumbent['payload_bytes']} bytes. No payload growth or regression in any benchmark."
            prompt += "\nREADME performance estimates: " + json.dumps(
                {
                    k: v
                    for k, v in incumbent["benchmarks"].items()
                    if k in metrics.PERF["performance"]
                    or k in metrics.PERF["workflows"]
                }
            )
            prompt += "\nCurrent fixture instructions: " + ", ".join(
                f"{key} {case['insns']}"
                for key, case in incumbent["cases"].items()
                if case["group"] == arm.TARGETS[name][2]
            )
            answer, row["tokens"] = generate(prompt)
            code = extract(answer, sig)
            key = digest(re.sub(r"\s+", "", code))
            row["digest"] = key
            if key in seen:
                repeats += 1
                row["status"] = "duplicate"
            else:
                seen.add(key)
                row["code"] = code
                result = measure(task, code)
                row["arm"] = result
                value = arm.compare(name, incumbent, result, max_payload_growth=growth)
                row["insns"] = value
                row["payload_bytes"] = result["payload_bytes"]
                gains = metrics.gains(name, incumbent, result, value < score)
                row["gains"] = gains
                if objectives.intersection(gains):
                    incumbent = result
                    best, score = code, value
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
            row.get("insns", ""),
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


def draft(group, revision, folder, generate):
    journal = folder / f"{group}.jsonl"
    records = list(history(journal))
    if any(r.get("status") == "unverified" for r in records):
        print(group, "cached", flush=True)
        return
    previous = next((r["draft"] for r in reversed(records) if "draft" in r), "")
    row = {"revision": revision, "group": group, "status": "failed"}
    try:
        answer, row["tokens"] = generate(
            metrics.review_prompt(group, revision, previous)
        )
        if not answer.strip():
            raise ValueError("empty proposal")
        key = digest(answer.strip())
        if any(r.get("digest") == key for r in records):
            row["status"] = "duplicate"
        else:
            row.update(status="unverified", digest=key, draft=answer)
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        http.client.HTTPException,
        subprocess.SubprocessError,
    ) as error:
        row["error"] = str(error)[:500]
    append(journal, row)
    print(group, row["status"], row.get("error", ""), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--run",
        action="store_true",
        help="enable local generation (default: offline smoke test)",
    )
    parser.add_argument("--hours", type=float, default=8)
    parser.add_argument("--attempts", type=int, default=24)
    parser.add_argument("--passes", type=int, default=1)
    parser.add_argument("--task", choices=arm.TARGETS, action="append")
    parser.add_argument(
        "--metric",
        choices=["all", *metrics.GROUPS],
        action="append",
        help="repeat to combine objectives, default all or ARM only with --task",
    )
    parser.add_argument("--list-metrics", action="store_true")
    parser.add_argument("--port", type=int, default=8000)
    parser.add_argument("--model", default=splash.MODEL)
    parser.add_argument("--thinking", type=int, default=12288)
    parser.add_argument("--tokens", type=int, default=24576)
    parser.add_argument("--timeout", type=int, default=900)
    args = parser.parse_args()
    if args.list_metrics:
        for key, description in metrics.GROUPS.items():
            print(key, description)
        return
    selected = set(args.metric or (metrics.ARM if args.task else ["all"]))
    if "all" in selected:
        selected = set(metrics.GROUPS)
    objectives = selected & metrics.ARM
    if args.task and not objectives:
        parser.error("--task requires performance, workflows or payload")
    if objectives == {"workflows"}:
        if args.task and set(args.task) != {"rebake"}:
            parser.error("workflows alone supports --task rebake")
    reviews = [
        k
        for k in metrics.GROUPS
        if k in selected and k != "payload" and not (args.task and k in metrics.PERF)
    ]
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
    deadline = time.monotonic() + 3600 * args.hours

    root = arm.ROOT / "build" / "autoresearch"
    root.mkdir(parents=True, exist_ok=True, mode=0o700)
    scratch = tempfile.TemporaryDirectory(prefix="gm1-arm-")
    with (root / "lock").open("a") as lock, scratch as temp:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            parser.error("another autoresearch runner is active")
        revision = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=arm.ROOT, text=True
        ).strip()
        tasks = []
        baseline = {}
        for group in reviews:
            metrics.review_context(group, revision)
            print(group, "draft for review")
        if objectives:
            try:
                session = arm.Session(Path(temp), revision, deadline)
            except (ValueError, TimeoutError, subprocess.SubprocessError) as error:
                parser.error(f"could not establish ARM baseline: {error}")
            baseline = session.baseline
            session.max_payload_growth = (
                0 if objectives == {"payload"} else arm.PERF_PAYLOAD_GROWTH
            )
            measure = session.measure
            names = args.task or (
                ["rebake"] if objectives == {"workflows"} else arm.TARGETS
            )
            tasks = [session.task(name) for name in dict.fromkeys(names)]
            print(
                f"ARM {revision[:10]} · {session.baseline['payload_bytes']} B payload · "
                f"{session.baseline['stack_bytes']} B static stack · "
                f"{len(session.baseline['cases'])} workloads",
                flush=True,
            )
            for task in tasks:
                arm.compare(task[0], baseline, baseline)
        if not args.run:
            print("Offline checks passed. No inference requested.")
            return
        suite = (
            "metrics-"
            + digest(
                revision
                + json.dumps(sorted(selected))
                + json.dumps(baseline, sort_keys=True)
                + args.model
            )[:16]
        )
        if time.monotonic() >= deadline:
            return
        model = splash.request(
            args.port, min(10, deadline - time.monotonic()), model=args.model
        )
        efforts = (model or {}).get("reasoning", {}).get("efforts", [])
        effort = next((e for e in ("high", "xhigh", "medium") if e in efforts), None)
        if not model or not effort:
            parser.error(f"expected {args.model} with reasoning effort")
        if model["context_length"] < args.tokens + 16384:
            parser.error("insufficient context for the requested output and prompt")
        folder = root / suite
        folder.mkdir(exist_ok=True, mode=0o700)
        (folder / "baseline.json").write_text(
            json.dumps(
                dict(revision=revision, metrics=sorted(selected), **baseline), indent=2
            )
            + "\n"
        )
        print("Memory and candidates:", folder, flush=True)

        def generate(prompt):
            seconds = min(args.timeout, deadline - time.monotonic())
            body = splash.request_body(
                prompt,
                args.thinking,
                args.tokens,
                seconds,
                model=args.model,
                effort=effort,
            )
            return splash.request(args.port, seconds, body, model=args.model)

        for group in reviews:
            if time.monotonic() >= deadline:
                return
            draft(group, revision, folder, generate)

        for _ in range(max(1, args.passes)):
            if time.monotonic() >= deadline:
                break
            for task in tasks:
                if time.monotonic() >= deadline:
                    break
                try:
                    score = experiment(
                        task,
                        folder,
                        deadline,
                        args.attempts,
                        generate,
                        measure,
                        objectives,
                    )
                    print(
                        task[0],
                        "best ARM instructions:",
                        score,
                        flush=True,
                    )
                except (ValueError, TimeoutError, subprocess.TimeoutExpired) as e:
                    print(task[0], "baseline failed, skipping", str(e)[:200], flush=True)


if __name__ == "__main__":
    main()
