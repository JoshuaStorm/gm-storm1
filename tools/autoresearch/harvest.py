"""Harvest clear autoresearch improvements into isolated, validated GitHub PRs.

A proposal must contain one explicit fenced unified diff. The diff is applied only in a
temporary worktree, checked against path/policy rules, and committed only after the
repository's full CI hook passes. Unclear proposals are skipped; no model text is treated
as a security boundary.
"""

import argparse
import datetime
import fcntl
import hashlib
import json
import os
import re
import subprocess
import tempfile
import time
from pathlib import Path

from .constraints import CORE_FIRMWARE_RULE

ROOT = Path(__file__).resolve().parents[2]
LABEL = "AUTORESEARCH"
ALLOWED_ROOTS = ("crates/", "tools/", "tests/", "formal/", "docs/", "fuzz/")
ALLOWED_FILES = {"Cargo.toml", "Cargo.lock", "README.md"}
FORBIDDEN_ROOTS = ("vendor/", "firmware/", "build/", "notes/", ".git/")


class UnclearProposal(ValueError):
    """The proposal does not contain a clear, safe code improvement."""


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
        if row.get("proposal_digest")
        and (row.get("pr") or row.get("status") == "skipped")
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
        ["gh", "api", f"repos/{repo}/labels/{LABEL}"],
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
                "Automated autoresearch improvement; human review required",
                "--color",
                "0E8A16",
            ],
            check=True,
        )


def run(command, cwd, **kwargs):
    return subprocess.run(command, cwd=cwd, check=True, text=True, **kwargs)


def target_key(paths):
    return ",".join(sorted(paths))


def registry_path():
    return ROOT / "build" / "autoresearch" / "pr-registry.json"


def read_registry():
    path = registry_path()
    if not path.exists():
        return {"targets": {}}
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return {"targets": {}}


def register_target(paths, number, branch):
    path = registry_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.with_suffix(".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        registry = read_registry()
        registry.setdefault("targets", {})[target_key(paths)] = {
            "number": number,
            "branch": branch,
        }
        temporary = path.with_suffix(".tmp")
        temporary.write_text(json.dumps(registry, indent=2) + "\n")
        temporary.replace(path)


def find_existing_pr(repo, paths):
    """Find an open AUTORESEARCH PR for the same target files."""
    key = target_key(paths)
    registered = read_registry().get("targets", {}).get(key)
    if registered:
        return {
            "number": registered["number"],
            "headRefName": registered["branch"],
            "url": f"https://github.com/{repo}/pull/{registered['number']}",
        }
    listed = json.loads(
        run(
            [
                "gh",
                "pr",
                "list",
                "--repo",
                repo,
                "--state",
                "open",
                "--label",
                LABEL,
                "--limit",
                "100",
                "--json",
                "number,headRefName",
            ],
            ROOT,
            stdout=subprocess.PIPE,
        ).stdout
    )
    wanted = set(paths)
    candidates = []
    for summary in listed:
        number = summary["number"]
        data = json.loads(
            run(
                [
                    "gh",
                    "pr",
                    "view",
                    str(number),
                    "--repo",
                    repo,
                    "--json",
                    "number,headRefName,url,body,files",
                ],
                ROOT,
                stdout=subprocess.PIPE,
            ).stdout
        )
        files = {file["path"] for file in data.get("files", [])}
        if wanted and wanted.issubset(files):
            candidates.append(data)
    if not candidates:
        return None
    # Oldest PR is canonical; do not silently close or rewrite other existing PRs.
    existing = min(candidates, key=lambda item: item["number"])
    register_target(paths, existing["number"], existing["headRefName"])
    return existing


def validate_category(category, paths):
    if category == "cosim" and not any(
        path.startswith(("tests/", "tools/", "crates/", "formal/"))
        for path in paths
    ):
        raise UnclearProposal(
            "cosim requires a concrete test, emulator, or other code change; "
            "documentation-only proposals are not harvestable"
        )


def extract_diff(text):
    blocks = re.findall(r"```(?:diff|patch)\s*\n(.*?)```", text, re.DOTALL)
    if len(blocks) != 1:
        raise UnclearProposal("expected exactly one fenced unified diff")
    diff = blocks[0].strip() + "\n"
    if not re.search(r"^diff --git ", diff, re.MULTILINE) or "@@" not in diff:
        raise UnclearProposal("fenced block is not a unified diff")
    if "GIT binary patch" in diff or "Binary files " in diff:
        raise UnclearProposal("binary patches are not allowed")
    return diff


def validate_diff(diff):
    paths = set()
    for line in diff.splitlines():
        if not line.startswith("diff --git "):
            continue
        parts = line.split()
        if len(parts) != 4 or not parts[2].startswith("a/") or not parts[3].startswith("b/"):
            raise UnclearProposal(f"unsafe diff header: {line}")
        old, new = parts[2][2:], parts[3][2:]
        if old != new:
            raise UnclearProposal("renames require explicit review")
        path = new
        if (
            not path
            or path.startswith("/")
            or ".." in Path(path).parts
            or path.startswith(FORBIDDEN_ROOTS)
            or path in {"AGENTS.md", "CONTRIBUTING.md"}
            or path.startswith(".github/")
        ):
            raise UnclearProposal(f"forbidden path: {path}")
        if not (path.startswith(ALLOWED_ROOTS) or path in ALLOWED_FILES):
            raise UnclearProposal(f"path outside allowed roots: {path}")
        if path.startswith("crates/") and path.endswith(".py"):
            raise UnclearProposal(CORE_FIRMWARE_RULE)
        paths.add(path)
    if not paths:
        raise UnclearProposal("diff contains no file headers")
    return sorted(paths)


def harvest_one(row, path, args):
    existing = None
    text = path.read_text()
    diff = extract_diff(text)
    changed_paths = validate_diff(diff)
    validate_category(row.get("category"), changed_paths)
    existing = find_existing_pr(args.repo, changed_paths)
    proposal_digest = row.get("digest") or digest(text)
    branch = (
        existing["headRefName"]
        if existing
        else f"autoresearch/{proposal_digest[:12]}"
    )
    temporary = Path(tempfile.mkdtemp(prefix="gm1-harvest-"))
    temporary.rmdir()
    worktree = None
    try:
        if existing:
            run(["git", "fetch", "origin", branch], ROOT, stdout=subprocess.DEVNULL)
            run(
                ["git", "worktree", "add", "--detach", str(temporary), f"origin/{branch}"],
                ROOT,
                stdout=subprocess.DEVNULL,
            )
        else:
            run(
                ["git", "worktree", "add", "-b", branch, str(temporary), args.base],
                ROOT,
                stdout=subprocess.DEVNULL,
            )
        worktree = temporary
        local_venv = ROOT / ".venv"
        if local_venv.exists() and not (worktree / ".venv").exists():
            (worktree / ".venv").symlink_to(local_venv, target_is_directory=True)
        run(["git", "apply", "--check", "-"], worktree, input=diff)
        run(["git", "apply", "-"], worktree, input=diff)
        run(["git", "add", "-A"], worktree)
        staged = run(
            ["git", "diff", "--cached", "--name-only"],
            worktree,
            stdout=subprocess.PIPE,
        ).stdout.splitlines()
        if set(staged) != set(changed_paths):
            raise RuntimeError(f"applied paths differ from reviewed diff: {staged}")
        environment = {**os.environ, "GM1_SKIP_PERF_LOG": "1"}
        run(
            ["git", "commit", "-m", f"[AUTORESEARCH] {row.get('category', 'improvement')}"],
            worktree,
            env=environment,
        )
        changed = run(
            ["git", "diff", "--name-only", "HEAD^", "HEAD"],
            worktree,
            stdout=subprocess.PIPE,
        ).stdout.splitlines()
        if set(changed) != set(changed_paths):
            raise RuntimeError(f"unexpected committed files: {changed}")
        if run(["git", "status", "--porcelain"], worktree, stdout=subprocess.PIPE).stdout.strip():
            raise RuntimeError("CI left tracked changes in the harvest worktree")
        run(["git", "push", "origin", f"HEAD:refs/heads/{branch}"], worktree)
        title = f"[AUTORESEARCH] {row.get('category', 'improvement')}: {path.stem}"
        body = (
            f"Automated improvement harvested from `{row.get('revision', 'unknown')}`.\n\n"
            "The commit hook ran the repository CI gate before this branch was pushed. "
            "Human review and any required physical-hardware validation are still required.\n\n"
            f"{CORE_FIRMWARE_RULE}\n\n"
            + text
        )
        if existing:
            previous_body = run(
                [
                    "gh",
                    "pr",
                    "view",
                    str(existing["number"]),
                    "--repo",
                    args.repo,
                    "--json",
                    "body",
                    "--jq",
                    ".body",
                ],
                ROOT,
                stdout=subprocess.PIPE,
            ).stdout
            run(
                [
                    "gh",
                    "pr",
                    "edit",
                    str(existing["number"]),
                    "--repo",
                    args.repo,
                    "--body",
                    previous_body + "\n\n---\n\n" + body,
                ],
                ROOT,
            )
            url = existing["url"]
        else:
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
        register_target(changed_paths, int(url.rsplit("/", 1)[-1]), branch)
        record(
            {
                "at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
                "proposal_digest": proposal_digest,
                "category": row.get("category"),
                "branch": branch,
                "files": changed_paths,
                "pr": url,
                "updated_existing_pr": bool(existing),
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
        if not existing:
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
        except UnclearProposal as error:
            record(
                {
                    "at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
                    "proposal_digest": proposal_digest,
                    "status": "skipped",
                    "error": str(error)[:800],
                }
            )
            print(f"skipped unclear proposal: {error}", flush=True)
            continue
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
