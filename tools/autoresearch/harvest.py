"""Harvest round-robin proposals into isolated, review-only GitHub PRs.

Only Markdown proposal documents are committed. Model-supplied diffs are never applied
automatically. Each PR is based on ``origin/main`` by default and labeled AUTORESEARCH.
"""

import argparse
import datetime
import fcntl
import hashlib
import json
import os
import subprocess
import tempfile
import time
from pathlib import Path

from .constraints import CORE_FIRMWARE_RULE

ROOT = Path(__file__).resolve().parents[2]
LABEL = "AUTORESEARCH"


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def read_journal(path):
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text().splitlines() if line]


def proposals():
    found = []
    for journal in ROOT.glob("build/autoresearch/round-robin-*/**/round-robin.jsonl"):
        for row in read_journal(journal):
            if row.get("status") != "proposal" or not row.get("proposal"):
                continue
            path = journal.parent / row["proposal"]
            if path.is_file():
                found.append((row, path))
    return sorted(found, key=lambda item: item[0].get("at", ""))


def harvested_digests():
    path = ROOT / "build" / "autoresearch" / "harvest.jsonl"
    return {
        row["proposal_digest"]
        for row in read_journal(path)
        if row.get("pr") and row.get("proposal_digest")
    }


def record(row):
    path = ROOT / "build" / "autoresearch" / "harvest.jsonl"
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a") as stream:
        stream.write(json.dumps(row, allow_nan=False) + "\n")
        stream.flush()
        os.fsync(stream.fileno())


def ensure_label(repo):
    result = subprocess.run(
        ["gh", "label", "view", LABEL, "--repo", repo],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )
    if result.returncode:
        subprocess.run(
            [
                "gh",
                "label",
                "create",
                LABEL,
                "--repo",
                repo,
                "--description",
                "Automated autoresearch proposal; human review required",
                "--color",
                "0E8A16",
            ],
            check=True,
        )


def run(command, cwd, **kwargs):
    return subprocess.run(command, cwd=cwd, check=True, text=True, **kwargs)


def harvest_one(row, path, args):
    text = path.read_text()
    proposal_digest = row.get("digest") or digest(text)
    branch = f"autoresearch/{proposal_digest[:12]}"
    temporary = Path(tempfile.mkdtemp(prefix="gm1-harvest-"))
    temporary.rmdir()
    worktree = None
    try:
        run(
            ["git", "worktree", "add", "-b", branch, str(temporary), args.base],
            ROOT,
            stdout=subprocess.DEVNULL,
        )
        worktree = temporary
        local_venv = ROOT / ".venv"
        if local_venv.exists() and not (worktree / ".venv").exists():
            (worktree / ".venv").symlink_to(local_venv, target_is_directory=True)
        relative = Path("docs/autoresearch") / f"{proposal_digest[:12]}.md"
        destination = worktree / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(
            f"# [AUTORESEARCH] {row.get('category', 'proposal')}\n\n"
            f"Source revision: `{row.get('revision', 'unknown')}`  \n"
            f"Source journal: `{row.get('at', 'unknown')}`\n\n"
            "This is a proposal only. No model-supplied diff was applied automatically. "
            "Human review and independent validation are required.\n\n"
            f"{CORE_FIRMWARE_RULE}\n\n"
            + text
        )
        run(["git", "add", "--", str(relative)], worktree)
        environment = {**os.environ, "GM1_SKIP_PERF_LOG": "1"}
        run(
            ["git", "commit", "-m", f"[AUTORESEARCH] {row.get('category', 'proposal')} proposal"],
            worktree,
            env=environment,
        )
        changed = run(
            ["git", "diff", "--name-only", "HEAD^", "HEAD"],
            worktree,
            stdout=subprocess.PIPE,
        ).stdout.splitlines()
        if changed != [str(relative)]:
            raise RuntimeError(f"unexpected harvested files: {changed}")
        run(["git", "push", "-u", "origin", f"HEAD:refs/heads/{branch}"], worktree)
        title = f"[AUTORESEARCH] {row.get('category', 'proposal')}: {path.stem}"
        body = (
            f"Automated proposal harvested from `{row.get('revision', 'unknown')}`.\n\n"
            "**Proposal only; no implementation was applied automatically.** "
            "Review the source and validation plan before treating this as a code change.\n\n"
            f"{CORE_FIRMWARE_RULE}\n\n"
            + text
        )
        result = run(
            [
                "gh",
                "pr",
                "create",
                "--repo",
                args.repo,
                "--base",
                args.base_branch,
                "--head",
                branch,
                "--title",
                title,
                "--body",
                body,
                "--label",
                LABEL,
            ],
            worktree,
            stdout=subprocess.PIPE,
        )
        url = result.stdout.strip()
        record(
            {
                "at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
                "proposal_digest": proposal_digest,
                "category": row.get("category"),
                "branch": branch,
                "pr": url,
            }
        )
        print(url, flush=True)
        return url
    finally:
        if worktree is not None and worktree.exists():
            subprocess.run(
                ["git", "worktree", "remove", "--force", str(worktree)],
                cwd=ROOT,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )
        subprocess.run(
            ["git", "branch", "-D", branch],
            cwd=ROOT,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )


def harvest_once(args):
    ensure_label(args.repo)
    done = harvested_digests()
    count = 0
    for row, path in proposals():
        proposal_digest = row.get("digest") or digest(path.read_text())
        if proposal_digest in done:
            continue
        try:
            harvest_one(row, path, args)
        except (OSError, RuntimeError, subprocess.SubprocessError, ValueError) as error:
            record(
                {
                    "at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
                    "proposal_digest": proposal_digest,
                    "status": "error",
                    "error": str(error)[:800],
                }
            )
            print(f"harvest failed: {error}", flush=True)
            continue
        count += 1
        if count >= args.max_prs:
            break
    return count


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
    parser.add_argument("--run", action="store_true")
    parser.add_argument("--once", action="store_true")
    parser.add_argument("--repo", default="JoshuaStorm/gm-storm1")
    parser.add_argument("--base", default="origin/main")
    parser.add_argument("--base-branch", default="main")
    parser.add_argument("--interval", type=float, default=3600)
    parser.add_argument("--hours", type=float, default=12)
    parser.add_argument("--until")
    parser.add_argument("--max-prs", type=int, default=3)
    args = parser.parse_args()
    try:
        seconds = deadline_seconds(args)
    except ValueError as error:
        parser.error(str(error))
    if args.interval <= 0 or args.max_prs <= 0:
        parser.error("interval and max-prs must be positive")

    folder = ROOT / "build" / "autoresearch"
    folder.mkdir(parents=True, exist_ok=True, mode=0o700)
    with (folder / "harvest.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            parser.error("another harvester is active")
        deadline = time.monotonic() + seconds
        once = args.once or not args.run
        while True:
            try:
                harvest_once(args)
            except (OSError, RuntimeError, subprocess.SubprocessError, ValueError) as error:
                print(f"harvest error: {error}", flush=True)
                if once:
                    return 1
            if once or time.monotonic() >= deadline:
                return 0
            time.sleep(min(args.interval, max(0, deadline - time.monotonic())))


if __name__ == "__main__":
    raise SystemExit(main())
