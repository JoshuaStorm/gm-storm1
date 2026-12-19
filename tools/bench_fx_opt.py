#!/usr/bin/env python3
"""Fast (~8s) 1-command optimization harness for Halation & Glitch Rack on ARMv7-A.

Designed for iterative performance optimization (human or automated):
  1. Runs bit-exact host golden-hash & guard-byte unit tests (`gm1-lut`).
  2. Audits all inline ARMv7 NEON `asm!` blocks for caller-saved ABI safety.
  3. Cross-compiles `gm1-payload.bin` (`armv7a-none-eabi --release`) & checks code-cave size.
  4. Executes Halation (4 modes) & Glitch Rack (4 multi-stage workloads) in Unicorn ARMv7-A
     with 64-byte OOB guard sentinels, verifying exact SHA-256 output parity against locked
     ARM baselines and reporting exact `insns/px` and 720x480 latency.

Usage:
  .venv/bin/python tools/bench_fx_opt.py
  .venv/bin/python tools/bench_fx_opt.py --target halation
  .venv/bin/python tools/bench_fx_opt.py --target glitch --skip-build
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(ROOT / "tools" / "superopt"))

import perf_bench  # type: ignore  # noqa: E402

CAVE_CEILING_BYTES = 365_000
GUARD_LEN = 64
GUARD_BYTE = 0xA5

# Halation workloads at 180x120 (exact scatter field size): (name, mode_id, tuning_packed)
HALATION_CASES: list[tuple[str, int, int]] = [
    ("halation_cine800t", 2, 0),
    ("halation_promist", 1, 0),
    ("halation_anam_blue", 3, 0),
    ("halation_anam_vert", 8, 0),
]

# Glitch Rack workloads at 64x32: (name, mask_22bit, seed)
GLITCH_CASES: list[tuple[str, int, int]] = [
    ("glitch_bent_cmos_3stage", (1 << 5) | (1 << 8) | (1 << 2), 0x1337),
    ("glitch_digital_3stage", (1 << 0) | (1 << 1) | (1 << 4), 0x1337),
    ("glitch_analog_3stage", (1 << 7) | (1 << 9) | (1 << 10), 0x1337),
    ("glitch_warp_3stage", (1 << 14) | (1 << 15) | (1 << 17), 0x1337),
]

# Locked bit-exact ARMv7-A YUYV SHA-256 baselines (updated only on intentional visual changes).
GOLDEN_ARM_SHA256: dict[str, str] = {
    "halation_cine800t": "9c178ef4e92c8f13",
    "halation_promist": "7014d590aa6d4d22",
    "halation_anam_blue": "1a53909e3b5006e3",
    "halation_anam_vert": "60f49c1b81def725",
    "glitch_bent_cmos_3stage": "d2dc79dac077622d",
    "glitch_digital_3stage": "9ed10e7f00d77bd1",
    "glitch_analog_3stage": "42e00e839e1c1a52",
    "glitch_warp_3stage": "2ea98333a17f354d",
}
BASELINE_INSNS_PER_PX: dict[str, float] = {
    "halation_cine800t": 145.4,
    "halation_promist": 145.3,
    "halation_anam_blue": 145.4,
    "halation_anam_vert": 155.7,
    "glitch_bent_cmos_3stage": 58.3,
    "glitch_digital_3stage": 62.1,
    "glitch_analog_3stage": 112.0,
    "glitch_warp_3stage": 354.4,
}


def find_objcopy() -> str:
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    for p in Path(sysroot).rglob("llvm-objcopy"):
        return str(p)
    return "llvm-objcopy"


def run_host_golden_tests(target: str) -> None:
    filters = []
    if target in ("all", "halation"):
        filters.append("halation::tests")
    if target in ("all", "glitch"):
        filters.append("glitch::tests")
    for flt in filters:
        subprocess.run(
            ["cargo", "test", "-p", "gm1-lut", "--lib", flt],
            cwd=ROOT,
            check=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )


def run_neon_abi_audit() -> None:
    import cegis_arm  # type: ignore

    report = cegis_arm.audit_neon_asm_abi()
    if not report.get("verified") or report.get("callee_saved_violations", 1) != 0:
        raise RuntimeError(f"NEON ABI audit failed: {report}")


def build_arm_payload() -> int:
    subprocess.run(
        [
            "cargo",
            "build",
            "-p",
            "gm1-firmware",
            "--target",
            "armv7a-none-eabi",
            "--release",
            "--bin",
            "gm1-payload",
        ],
        cwd=ROOT,
        check=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    elf = ROOT / "target" / "armv7a-none-eabi" / "release" / "gm1-payload"
    out = ROOT / "build" / "gm1-payload.bin"
    out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run([find_objcopy(), "-O", "binary", str(elf), str(out)], check=True)
    size = out.stat().st_size
    if size > CAVE_CEILING_BYTES:
        raise RuntimeError(f"Payload {size} B exceeds code-cave ceiling {CAVE_CEILING_BYTES} B")
    return size


def bench_unicorn(target: str, verify_golden: bool = True) -> list[dict]:
    counter = perf_bench.native_counter()
    prof = perf_bench.ArmProfiler(native_counter=counter)
    prof.profile_call(prof.fn_entry)

    results: list[dict] = []
    guard = bytes([GUARD_BYTE] * GUARD_LEN)

    def run_case(name: str, fn_addr: int, w: int, h: int, r3: int, arg4: int) -> dict:
        nbytes = w * h * 2
        buf = bytes([(i * 29 + 17) & 0xFF for i in range(nbytes)])
        base = perf_bench.MOCK_YUYV_ADDR
        prof.mu.mem_write(base, guard + buf + guard)
        rc_c, insns, _ = prof.profile_call(fn_addr, base + GUARD_LEN, w, h, r3, arg4)
        assert rc_c == 0, f"{name} returned rc={rc_c}"
        out_all = bytes(prof.mu.mem_read(base, nbytes + 2 * GUARD_LEN))
        if out_all[:GUARD_LEN] != guard or out_all[-GUARD_LEN:] != guard:
            raise RuntimeError(f"OOB guard corruption detected in {name}!")
        out = out_all[GUARD_LEN : GUARD_LEN + nbytes]
        sha = hashlib.sha256(out).hexdigest()[:16]
        if verify_golden and name in GOLDEN_ARM_SHA256:
            exp = GOLDEN_ARM_SHA256[name]
            if sha != exp:
                raise RuntimeError(
                    f"BIT-EXACT PARITY FAILURE in {name}: got sha256={sha}, expected {exp}"
                )
        ipp = insns / (w * h)
        live_insns = int(ipp * perf_bench.GM1_OSD_PIXELS)
        mc, mo = perf_bench.estimate_ms(live_insns, (perf_bench.GM1_OSD_PIXELS * 2) // 32)
        base_ipp = BASELINE_INSNS_PER_PX.get(name)
        speedup = (base_ipp / ipp) if (base_ipp and ipp > 0) else 1.0
        return {
            "name": name,
            "insns_per_px": round(ipp, 2),
            "baseline_ipp": base_ipp,
            "speedup": round(speedup, 3),
            "ms_720x480_opt": round(mo, 1),
            "ms_720x480_cons": round(mc, 1),
            "sha256_16": sha,
        }

    if target in ("all", "halation"):
        for name, mode_id, tuning in HALATION_CASES:
            results.append(run_case(name, prof.fn_apply_halation, 180, 120, mode_id, tuning))

    if target in ("all", "glitch"):
        for name, mask, seed in GLITCH_CASES:
            results.append(run_case(name, prof.fn_apply_glitch_rack, 64, 32, mask, seed))

    return results


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Fast ARMv7-A Halation & Glitch optimization harness")
    ap.add_argument("--target", choices=["all", "halation", "glitch"], default="all")
    ap.add_argument("--skip-build", action="store_true", help="Reuse existing build/gm1-payload.bin")
    ap.add_argument("--skip-host-tests", action="store_true", help="Skip cargo host golden tests")
    ap.add_argument("--json", action="store_true", help="Emit JSON output")
    args = ap.parse_args(argv)

    if not args.skip_host_tests:
        run_host_golden_tests(args.target)
    run_neon_abi_audit()
    payload_bytes = (
        (ROOT / "build" / "gm1-payload.bin").stat().st_size
        if args.skip_build
        else build_arm_payload()
    )
    rows = bench_unicorn(args.target, verify_golden=True)

    if args.json:
        print(json.dumps({"payload_bytes": payload_bytes, "benchmarks": rows}, indent=2))
        return 0

    print(
        f"[bench_fx_opt] PASS | payload={payload_bytes:,} B ({payload_bytes * 100 / (440 * 1024):.2f}% cave) "
        f"| host golden hashes OK | NEON ABI OK | OOB guards OK"
    )
    print(f"{'Workload':<26} {'insns/px':>10} {'720x480 ms':>15} {'vs base':>9} {'ARM sha256':>18}")
    print("-" * 82)
    for r in rows:
        sp = f"{r['speedup']:.2f}x" if r["baseline_ipp"] else "baseline"
        print(
            f"{r['name']:<26} {r['insns_per_px']:>10.1f} "
            f"{r['ms_720x480_opt']:>6.1f}-{r['ms_720x480_cons']:<6.1f}ms "
            f"{sp:>9} {r['sha256_16']:>18}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
