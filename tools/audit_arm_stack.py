#!/usr/bin/env python3
"""Static ARMv7-A stack-frame and worst-case call-chain auditor for gm1-payload.

Disassembles an unstripped ARMv7-A release ELF (`--config 'profile.release.strip="none"'`)
using `llvm-objdump`, extracts every function's `push`/`vpush`/`sub sp, sp, #imm` stack
frame allocation and direct `bl` call edges, and computes the worst-case call-chain stack
depth from every exported `gm1_*` C-ABI entry point.

DMC-GM1 RTOS tasks typically run on 8–16 KiB stacks, so enforcing a strict static stack
budget prevents silent stack overflow on physical hardware.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_ELF = ROOT / "target/armv7a-none-eabi/release/gm1-payload"
DEFAULT_MAX_CALLCHAIN_BYTES = 8192
DEFAULT_MAX_SINGLE_FRAME_BYTES = 4096

RE_FUNC_HEADER = re.compile(r"^[0-9a-f]+\s+<(.+)>:")
RE_PUSH = re.compile(r"\bpush\s+\{([^}]+)\}")
RE_VPUSH = re.compile(r"\bvpush\s+\{([^}]+)\}")
RE_SUB_SP = re.compile(r"\bsub(?:\.w)?\s+sp,\s*sp,\s*#(\d+)")
RE_BL = re.compile(r"\bbl(?:x)?\s+(?:0x)?[0-9a-f]+\s+<([^>]+)>")
RE_B_TAIL = re.compile(r"\bb(?:\.w)?\s+(?:0x)?[0-9a-f]+\s+<([^>]+)>")


def find_llvm_objdump() -> Path:
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    vv = subprocess.check_output(["rustc", "-vV"], text=True)
    host = next(line.split(":", 1)[1].strip() for line in vv.splitlines() if line.startswith("host:"))
    objdump = Path(sysroot) / "lib" / "rustlib" / host / "bin" / "llvm-objdump"
    if not objdump.exists():
        raise FileNotFoundError(f"llvm-objdump not found at {objdump}; install llvm-tools-preview")
    return objdump


def build_unstripped_elf(target_dir: Path | None = None) -> Path:
    cmd = [
        "cargo",
        "build",
        "-p",
        "gm1-firmware",
        "--target",
        "armv7a-none-eabi",
        "--release",
        "--bin",
        "gm1-payload",
        "--config",
        'profile.release.strip="none"',
    ]
    env = os.environ.copy()
    if target_dir is not None:
        env["CARGO_TARGET_DIR"] = str(target_dir)
    subprocess.run(cmd, cwd=ROOT, env=env, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    base = target_dir if target_dir is not None else (ROOT / "target")
    return base / "armv7a-none-eabi" / "release" / "gm1-payload"


def parse_disassembly(elf_path: Path) -> dict[str, dict]:
    objdump = find_llvm_objdump()
    disasm = subprocess.check_output([str(objdump), "-d", "-C", str(elf_path)], text=True)
    funcs: dict[str, dict] = {}
    cur: str | None = None
    for line in disasm.splitlines():
        mh = RE_FUNC_HEADER.match(line)
        if mh:
            cur = mh.group(1)
            funcs[cur] = {"push_bytes": 0, "sub_bytes": 0, "callees": set()}
            continue
        if cur is None:
            continue
        mp = RE_PUSH.search(line)
        if mp:
            regs = [r.strip() for r in mp.group(1).split(",") if r.strip()]
            funcs[cur]["push_bytes"] += 4 * len(regs)
        mvp = RE_VPUSH.search(line)
        if mvp:
            regs = [r.strip() for r in mvp.group(1).split(",") if r.strip()]
            funcs[cur]["push_bytes"] += 8 * len(regs)
        ms = RE_SUB_SP.search(line)
        if ms:
            funcs[cur]["sub_bytes"] += int(ms.group(1))
        mbl = RE_BL.search(line)
        if mbl:
            callee = mbl.group(1).split("+")[0]
            if callee != cur:
                funcs[cur]["callees"].add(callee)
        else:
            mb = RE_B_TAIL.search(line)
            if mb:
                callee = mb.group(1).split("+")[0]
                if callee != cur and not callee.startswith("."):
                    funcs[cur]["callees"].add(callee)

    for info in funcs.values():
        info["frame_bytes"] = info["push_bytes"] + info["sub_bytes"]
        info["callees"] = sorted(c for c in info["callees"] if c in funcs)
    return funcs


def worst_call_chain(funcs: dict[str, dict], entry: str) -> tuple[int, list[str]]:
    memo: dict[str, tuple[int, list[str]]] = {}

    def dfs(fn: str, visiting: set[str]) -> tuple[int, list[str]]:
        if fn in memo:
            return memo[fn]
        if fn in visiting:
            return (0, [f"{fn}(cycle)"])
        visiting.add(fn)
        own = funcs[fn]["frame_bytes"]
        best_child = (0, [])
        for callee in funcs[fn]["callees"]:
            cand = dfs(callee, visiting)
            if cand[0] > best_child[0]:
                best_child = cand
        visiting.remove(fn)
        res = (own + best_child[0], [fn] + best_child[1])
        memo[fn] = res
        return res

    return dfs(entry, set())


def audit_elf(
    elf_path: Path,
    max_callchain: int = DEFAULT_MAX_CALLCHAIN_BYTES,
    max_frame: int = DEFAULT_MAX_SINGLE_FRAME_BYTES,
) -> dict:
    funcs = parse_disassembly(elf_path)
    if len(funcs) <= 1:
        raise RuntimeError(f"ELF {elf_path} appears stripped (found {len(funcs)} symbol(s)); build with strip=\"none\"")

    entries = sorted(fn for fn in funcs if fn.startswith("gm1_") and "::" not in fn)
    entry_reports = {}
    violations = []
    for entry in entries:
        depth, chain = worst_call_chain(funcs, entry)
        entry_reports[entry] = {
            "own_frame_bytes": funcs[entry]["frame_bytes"],
            "worst_callchain_bytes": depth,
            "worst_chain": chain,
        }
        if depth > max_callchain:
            violations.append(
                f"C-ABI entry `{entry}` worst-case stack {depth} B > budget {max_callchain} B (chain: {' -> '.join(chain)})"
            )

    top_frames = sorted(
        ((info["frame_bytes"], fn) for fn, info in funcs.items()),
        reverse=True,
    )
    for sz, fn in top_frames:
        if sz > max_frame:
            violations.append(f"Function `{fn}` single stack frame {sz} B > budget {max_frame} B")

    return {
        "elf": str(elf_path),
        "function_count": len(funcs),
        "max_frame_budget_bytes": max_frame,
        "max_callchain_budget_bytes": max_callchain,
        "entries": entry_reports,
        "top_frames": [{"function": fn, "frame_bytes": sz} for sz, fn in top_frames[:15]],
        "violations": violations,
    }


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--elf", type=Path, default=None, help="Path to unstripped gm1-payload ELF")
    ap.add_argument("--build", action="store_true", help="Build unstripped gm1-payload into build/stack_audit_target")
    ap.add_argument("--max-callchain", type=int, default=DEFAULT_MAX_CALLCHAIN_BYTES)
    ap.add_argument("--max-frame", type=int, default=DEFAULT_MAX_SINGLE_FRAME_BYTES)
    ap.add_argument("--json", action="store_true", help="Emit JSON report")
    args = ap.parse_args()

    if args.build or args.elf is None:
        elf = build_unstripped_elf(ROOT / "build" / "stack_audit_target")
    else:
        elf = args.elf

    report = audit_elf(elf, max_callchain=args.max_callchain, max_frame=args.max_frame)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        print(f"ARMv7-A Static Stack Audit ({report['function_count']} functions in {elf.name})")
        print(f"Budgets: single frame <= {args.max_frame} B, C-ABI call-chain <= {args.max_callchain} B\n")
        print("C-ABI Entry Points (worst-case call-chain stack):")
        for entry, info in report["entries"].items():
            print(
                f"  {entry:34s}  own={info['own_frame_bytes']:5d} B  "
                f"worst={info['worst_callchain_bytes']:5d} B  chain={' -> '.join(info['worst_chain'][:4])}"
            )
        print("\nTop 10 Single Stack Frames:")
        for item in report["top_frames"][:10]:
            print(f"  {item['frame_bytes']:6d} B  {item['function'][:88]}")
        if report["violations"]:
            print("\nVIOLATIONS:")
            for v in report["violations"]:
                print(f"  [FAIL] {v}")
        else:
            print("\n[ OK ] All C-ABI entries and stack frames are within RTOS stack budgets.")
    return 1 if report["violations"] else 0


if __name__ == "__main__":
    sys.exit(main())
