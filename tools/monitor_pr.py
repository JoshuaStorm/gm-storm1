"""Poll a GitHub PR and record head/updated-at changes until a deadline.

This is a local observer: it does not comment on or modify the PR. Use --notify for a
macOS desktop notification when the PR head or updated-at timestamp changes.
"""

import argparse
import datetime
import fcntl
import json
import os
import subprocess
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def fetch(repo, number):
    raw = subprocess.check_output(
        ["gh", "api", f"repos/{repo}/pulls/{number}"],
        text=True,
        timeout=30,
    )
    data = json.loads(raw)
    return {
        "head": data["head"]["sha"],
        "updated": data["updated_at"],
        "state": data["state"],
        "title": data["title"],
    }


def append(path, row):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a") as stream:
        stream.write(json.dumps(row, allow_nan=False) + "\n")
        stream.flush()
        os.fsync(stream.fileno())


def notify(message):
    escaped = message.replace("\\", "\\\\").replace('"', '\\"')
    subprocess.run(
        [
            "osascript",
            "-e",
            f'display notification "{escaped}" with title "GM-STORM1 PR monitor"',
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        timeout=10,
        check=False,
    )


def poll(repo, number, state_path, journal_path, desktop_notify=False):
    current = fetch(repo, number)
    previous = None
    if state_path.exists():
        previous = json.loads(state_path.read_text())
    head_changed = previous is not None and current["head"] != previous["head"]
    changed = previous is not None and current != previous
    row = {
        "at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "repo": repo,
        "pr": number,
        "status": "baseline" if previous is None else "changed" if changed else "ok",
        "head_changed": head_changed,
        **current,
    }
    append(journal_path, row)
    temporary = state_path.with_suffix(".tmp")
    temporary.write_text(json.dumps(current, indent=2) + "\n")
    temporary.replace(state_path)
    if changed and desktop_notify:
        notify(f"PR #{number}: {current['head'][:10]} ({current['state']})")
    print(json.dumps(row), flush=True)
    return row


def deadline_seconds(args):
    if args.until:
        target = datetime.datetime.fromisoformat(args.until)
        if target.tzinfo is None:
            target = target.astimezone()
        seconds = (target - datetime.datetime.now(target.tzinfo)).total_seconds()
    else:
        seconds = args.hours * 3600
    if not 0 < seconds <= 24 * 3600:
        raise ValueError("deadline must be in (now, 24 hours]")
    return seconds


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", action="store_true", help="poll continuously")
    parser.add_argument("--once", action="store_true", help="poll once and exit")
    parser.add_argument("--repo", default="JoshuaStorm/gm-storm1")
    parser.add_argument("--pr", type=int, default=132)
    parser.add_argument("--interval", type=float, default=1800)
    parser.add_argument("--hours", type=float, default=12)
    parser.add_argument("--until", help="ISO-8601 deadline, including timezone")
    parser.add_argument("--notify", action="store_true")
    args = parser.parse_args()
    try:
        seconds = deadline_seconds(args)
    except ValueError as error:
        parser.error(str(error))
    if args.interval <= 0 or args.pr <= 0:
        parser.error("interval and PR number must be positive")

    folder = ROOT / "build" / "pr-monitor"
    folder.mkdir(parents=True, exist_ok=True, mode=0o700)
    state_path = folder / f"pr-{args.pr}-state.json"
    journal_path = folder / f"pr-{args.pr}.jsonl"
    with (folder / f"pr-{args.pr}.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            parser.error(f"PR #{args.pr} monitor is already active")
        deadline = time.monotonic() + seconds
        once = args.once or not args.run
        while True:
            try:
                poll(args.repo, args.pr, state_path, journal_path, args.notify)
            except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
                row = {
                    "at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
                    "repo": args.repo,
                    "pr": args.pr,
                    "status": "error",
                    "error": str(error)[:800],
                }
                append(journal_path, row)
                print(json.dumps(row), flush=True)
                if once:
                    return 1
            if once or time.monotonic() >= deadline:
                return 0
            time.sleep(min(args.interval, max(0, deadline - time.monotonic())))


if __name__ == "__main__":
    raise SystemExit(main())
