"""Render first-pass main CI wall times. Network access is explicit and read-only."""

import argparse
import json
import math
import statistics
import subprocess
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOG = ROOT / "notes/CI_RUNTIME.json"
OUT = ROOT / "docs/media/ci_runtime.svg"
REQUIRED = {
    "rust-and-unicorn",
    "lean4-and-z3",
    "miri-ub-check",
    "cargo-anneal-mir",
    "generative-checks",
}


def timestamp(value):
    return datetime.strptime(value, "%Y-%m-%dT%H:%M:%SZ")


def sample(run, jobs):
    """Parallel jobs overlap. Measure from the first start to the last finish."""
    if not REQUIRED.issubset(j["name"] for j in jobs) or any(
        j["conclusion"] != "success" or not j["started_at"] or not j["completed_at"]
        for j in jobs
    ):
        return None
    start = min(j["started_at"] for j in jobs)
    finish = max(j["completed_at"] for j in jobs)
    seconds = int((timestamp(finish) - timestamp(start)).total_seconds())
    if seconds <= 0:
        raise ValueError("CI end must follow CI start")
    return {
        "id": run["id"],
        "number": run["run_number"],
        "sha": run["head_sha"],
        "start": start,
        "seconds": seconds,
        "jobs": len(jobs),
    }


def api(path):
    return json.loads(
        subprocess.check_output(["gh", "api", "repos/{owner}/{repo}/actions/" + path])
    )


def refresh(records):
    """Catch up on recent pushes, including runs finishing out of order."""
    known = {r["id"] for r in records}
    oldest = min((r["number"] for r in records), default=0)
    runs = api(
        "workflows/formal-verify.yml/runs?branch=main&event=push&status=success&per_page=100"
    )["workflow_runs"]
    for run in runs:
        if run["id"] in known or run["run_attempt"] != 1:
            continue
        # The five-job gate did not exist before the first retained sample.
        if run["run_number"] < oldest:
            continue
        info = api(f"runs/{run['id']}/attempts/1/jobs?per_page=100")
        if info["total_count"] != len(info["jobs"]):
            raise ValueError("partial CI job list")
        row = sample(run, info["jobs"])
        if row:
            records.append(row)
            known.add(row["id"])
    return sorted(records, key=lambda r: r["number"])


def duration(seconds):
    m, s = divmod(round(seconds), 60)
    return f"{m}m {s:02d}s"


def render_svg(records):
    if not records:
        raise ValueError("no qualifying CI runs")
    rows = records[-60:]
    times = [row["seconds"] for row in rows]
    step = max(1, math.ceil(max(times) / 240))
    parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="1140" height="308" viewBox="0 0 1140 308" font-family="system-ui,sans-serif">',
        "<title>CI wall time on main in minutes, excluding initial queue time</title>",
        '<rect width="1140" height="308" rx="12" fill="#0d1117"/>',
    ]

    def label(x, y, text, size=13, color="#adbaca", anchor="start"):
        parts.append(
            f'<text x="{x}" y="{y}" fill="{color}" font-size="{size}" text-anchor="{anchor}">{text}</text>'
        )

    label(26, 34, "CI runtime on main", 21, "#f0f6fc")
    label(
        26,
        59,
        f"{len(rows)} successful first attempts · {rows[0]['start'][:10]} to {rows[-1]['start'][:10]} · by run number",
    )
    label(1110, 33, f"Latest   {duration(times[-1])}", 19, "#58a6ff", "end")
    label(
        1110,
        59,
        f"Median of last {min(5, len(times))}   {duration(statistics.median(times[-5:]))}",
        14,
        "#3fb950",
        "end",
    )
    for i in range(5):
        y = 256 - 42 * i
        label(65, y + 4, f"{i * step} min", 12, anchor="end")
        parts.append(f'<path d="M75 {y}H1107" stroke="#30363d"/>')
    x = [round(75 + 1032 * i / max(1, len(rows) - 1), 1) for i in range(len(rows))]

    def height(t):
        return round(256 - 42 * t / (60 * step), 1)

    medians = [
        statistics.median(times[max(i - 4, 0) : i + 1]) for i in range(len(times))
    ]
    for values, color in [(times, "#58a6ff"), (medians, "#3fb950")]:
        points = " ".join(f"{left},{height(t)}" for left, t in zip(x, values))
        parts.append(
            f'<polyline points="{points}" fill="none" stroke="{color}" stroke-width="2.4" stroke-linejoin="round"/>'
        )
    for i, row in enumerate(rows):
        parts.append(
            f'<circle cx="{x[i]}" cy="{height(times[i])}" r="3.3" fill="#58a6ff"><title>#{row["number"]} · {duration(times[i])} · {row["jobs"]} jobs</title></circle>'
        )
    divisions = min(8, len(rows) - 1)
    for j in range(divisions + 1):
        i = round(j * (len(rows) - 1) / max(divisions, 1))
        label(x[i], 281, f"#{rows[i]['number']}", 12, anchor="middle")
    return "\n".join([*parts, "</svg>", ""])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--refresh", action="store_true", help="fetch recent main runs via gh api"
    )
    args = parser.parse_args()
    records = json.loads(LOG.read_text()) if LOG.exists() else []
    if args.refresh:
        records = refresh(records)
        LOG.write_text(json.dumps(records, indent=2) + "\n")
    OUT.write_text(render_svg(records))
    print(
        f"CI history: {len(records)} complete runs, latest {duration(records[-1]['seconds'])}"
    )
