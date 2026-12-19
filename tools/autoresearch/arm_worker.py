"""Time-bounded subprocess entry point. Run only in the disposable source snapshot."""

import hashlib
import json
import struct
import subprocess
import sys
import zlib
from pathlib import Path

# Use the snapshot's own profiler and static audits, including their ROOT constants.
sys.path.insert(0, str(Path.cwd() / "tools"))
import audit_arm_stack as stack
import firmware_report
import perf_bench
from bench_fx_opt import (
    CAVE_CEILING_BYTES,
    GLITCH_CASES,
    GOLDEN_ARM_SHA256,
    GUARD_BYTE,
    GUARD_LEN,
    HALATION_CASES,
)
from superopt import cegis_arm

GUARD = bytes([GUARD_BYTE]) * GUARD_LEN


def profiles(binary):
    counter = perf_bench.native_counter()
    results = {}
    for group in (
        "halation",
        "glitch",
        "grain",
        "lut",
        "mode33",
        "rebake",
        "diffusion",
    ):
        profile_group(group, binary, counter, results)
    for name, expected in GOLDEN_ARM_SHA256.items():
        if results[name]["sha256"][:16] != expected:
            raise ValueError(f"{name}: locked ARM hash mismatch")
    return results


def profile_group(group, binary, counter, results):
    p = perf_bench.ArmProfiler(binary, native_counter=counter)

    def word(i):
        return struct.unpack_from("<I", p.payload, i * 4)[0]

    if p.profile_call(word(30))[0] != p.magic:
        raise ValueError("ARM initialization failed")
    base = perf_bench.MOCK_YUYV_ADDR

    def run(name, entry, w, h, *args, seed=17):
        # First fixture matches bench_fx_opt.py; vary content as well as settings.
        n = w * h * 2
        buf = (
            bytes((i * 29 + seed) & 255 for i in range(n))
            if seed == 17
            else hashlib.shake_256(name.encode()).digest(n)
        )
        p.mu.mem_write(base, GUARD + buf + GUARD)
        ptr = base + len(GUARD)
        params = (ptr, n) if group in ("lut", "mode33") else (ptr, w, h, *args)
        rc, count, _ = p.profile_call(entry, *params)
        if rc != (1 << 16 if group == "diffusion" else 0):
            raise ValueError(f"{name}: invalid return {rc}")
        raw = bytes(p.mu.mem_read(base, n + 2 * len(GUARD)))
        if not raw.startswith(GUARD) or not raw.endswith(GUARD):
            raise ValueError(f"{name}: YUYV guard overwritten")
        results[name] = {
            "group": group,
            "rc": rc,
            "insns": count,
            "pixels": w * h,
            "ipp": round(count / (w * h), 5),
            "sha256": hashlib.sha256(raw[len(GUARD) : -len(GUARD)]).hexdigest(),
        }

    if group == "halation":
        for label, mode, tuning in HALATION_CASES:
            run(label, p.fn_apply_halation, 180, 120, mode, tuning)
        run("halo-rescale", p.fn_apply_halation, 96, 54, 2, seed=1)
    elif group == "glitch":
        for label, mask, salt in GLITCH_CASES:
            run(label, p.fn_apply_glitch_rack, 64, 32, mask, salt)
        run("pin-alone", p.fn_apply_glitch_rack, 94, 51, 32, 77, seed=1)
    elif group == "grain":
        for algo in (2, 8):
            cfg = 0x42000200 | algo
            for phase in ("cold", "warm"):
                run(f"grain-{algo}-{phase}", p.fn_apply_grain, 128, 64, cfg, seed=1)
    elif group == "rebake":
        banks = (
            (perf_bench.MOCK_SHAPER_ADDR, 3 * 256 * 2),
            (perf_bench.MOCK_RESIDUAL_ADDR, 3 * 1000 * 2),
        )
        for opacity, contrast in ((80, 15), (100, 0), (25, 35)):
            for addr, size in banks:
                p.mu.mem_write(addr - len(GUARD), GUARD + bytes(size) + GUARD)
            rc, count, _ = p.profile_call(
                p.fn_slider_rebake, banks[0][0], banks[1][0], opacity, contrast
            )
            if rc:
                raise ValueError("rebake failed")
            outputs = hashlib.sha256()
            for addr, size in banks:
                raw = bytes(p.mu.mem_read(addr - len(GUARD), size + 2 * len(GUARD)))
                if not raw.startswith(GUARD) or not raw.endswith(GUARD):
                    raise ValueError("rebake guard overwritten")
                outputs.update(raw)
            results[f"rebake-{opacity}-{contrast}"] = {
                "group": group,
                "rc": rc,
                "insns": count,
                "pixels": 0,
                "sha256": outputs.hexdigest(),
            }
    elif group in ("lut", "mode33"):
        # Exercise interpolation against a non-neutral transform, including a cold cache.
        rc, _, _ = p.profile_call(
            p.fn_slider_rebake,
            perf_bench.MOCK_SHAPER_ADDR,
            perf_bench.MOCK_RESIDUAL_ADDR,
            80,
            15,
        )
        if rc:
            raise ValueError("LUT preparation failed")
        for w in (64, 98, 128):
            if group == "mode33":
                run(f"mode33-{w}", p.fn_process_yuv, w, 32, seed=1)
            else:
                run(f"lut17-{w}", p.fn_apply_mode_b17, w, 32, seed=1)
    else:
        for grade in (1, 4):
            sector = bytearray(512)
            sector[:8] = b"STEX\x01\x00\x60\x00"
            sector[12] = grade
            struct.pack_into("<I", sector, 508, zlib.crc32(sector[:508]))
            p.mu.mem_write(base, bytes(sector))
            if p.profile_call(word(21), base, 512)[0]:
                raise ValueError("STEX load failed")
            run(f"diffusion-{grade}", word(20), 64, 48, seed=1)


def measure():
    audit = cegis_arm.audit_neon_asm_abi()
    if not audit["verified"] or audit["callee_saved_violations"]:
        raise ValueError("NEON ABI audit failed")
    elf = stack.build_unstripped_elf(Path.cwd() / "target")
    report = stack.audit_elf(elf)
    if report["violations"]:
        raise ValueError(report["violations"])
    memory = firmware_report.summarize(elf, report)
    if (
        memory["payload_bytes"] > CAVE_CEILING_BYTES
        or min(memory["code_cave_free_bytes"], memory["arena_free_bytes"]) < 0
    ):
        raise ValueError("ARM memory budget exceeded")
    binary = Path("target/candidate.bin")
    subprocess.run(
        [
            stack.find_llvm_objdump().with_name("llvm-objcopy"),
            "-O",
            "binary",
            elf,
            binary,
        ],
        check=True,
    )
    chart = {}
    for metric in perf_bench.run_all_benchmarks(binary):
        if metric["name"] == "payload_size_bytes":
            continue
        values = {k: metric[k] for k in ("insns", "ms_cons", "ms_opt")}
        if "insns/px" in metric["value"]:
            values["ipp"] = float(metric["value"].split()[0])
        chart[metric["name"]] = values
    return {
        "benchmarks": chart,
        "cases": profiles(binary),
        "payload_bytes": memory["payload_bytes"],
        "bss_bytes": memory["bss_bytes"],
        "stack_bytes": memory["max_static_callchain_bytes"],
        "neon_blocks": audit["neon_asm_blocks_audited"],
    }


if __name__ == "__main__":
    try:
        print(json.dumps(measure()))
    except subprocess.CalledProcessError as e:
        if e.stderr:
            print(e.stderr.decode(errors="replace")[:1800], file=sys.stderr)
        sys.exit(1)
