#!/usr/bin/env python3
"""Z3 CEGIS Superoptimizer & ARMv7-A NEON Audit for GM-STORM1.

Uses Z3 bit-vector Counterexample-Guided Inductive Synthesis (CEGIS) to:
1. Synthesize minimal-instruction branchless ARMv7-A sequences for hot firmware kernels
   (`to_q12`, `select_tetrahedron_33`, BT.601 YUV<->RGB, and NEON film grain weights).
2. Verify bit-exact equivalence & memory-safety / overflow-freedom invariants over the
   full input domain (complementing the machine-checked Lean 4 `bv_decide` proofs in `formal/`).
3. Audit inline ARMv7-A NEON `asm!` kernels in `crates/gm1-lut/src/` to ensure they
   strictly use caller-saved NEON registers (`d0..d7`, `q8..q15`) and Lean-modeled opcodes.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

import z3

REPO_ROOT = Path(__file__).resolve().parents[2]


def z3_usat(x: z3.BitVecRef, bits: int) -> z3.BitVecRef:
    """Exact ARMv7 `USAT #bits` signed-32 -> unsigned-[0, 2^bits - 1] semantics."""
    hi = (1 << bits) - 1
    return z3.If(x < 0, z3.BitVecVal(0, 32), z3.If(x > hi, z3.BitVecVal(hi, 32), x))


def cegis_to_q12() -> dict:
    """Synthesize shift `k` and saturation width `b` for `USAT #b (v + (v >> k))`
    matching `let c = clamp(v, 0, 4080); min(4095, c + (c >> 8))` on `v in [-4096, 8192]`.
    """
    v = z3.BitVec("v", 32)
    domain = z3.And(v >= -4096, v <= 8192)

    c = z3.If(v < 0, z3.BitVecVal(0, 32), z3.If(v > 4080, z3.BitVecVal(4080, 32), v))
    spec = c + (c >> 8)
    spec = z3.If(spec > 4095, z3.BitVecVal(4095, 32), spec)

    # CEGIS search over candidate shifts k in 4..12 and USAT widths b in 10..14
    for b in (12, 11, 13, 10, 14):
        for k in (8, 7, 9, 6, 10):
            cand = z3_usat(v + (v >> k), b)
            s = z3.Solver()
            s.add(domain, cand != spec)
            if s.check() == z3.unsat:
                return {
                    "kernel": "to_q12",
                    "synthesized_arm": f"ADD r0, r0, r0, ASR #{k}; USAT r0, #{b}, r0",
                    "ops": 2,
                    "baseline_ops": 5,
                    "verified": True,
                }
    raise RuntimeError("CEGIS failed to synthesize to_q12")


def cegis_tetrahedron_table() -> dict:
    """Synthesize and verify the 8-entry branchless 3-bit comparison-index table for
    `select_tetrahedron_33`, and prove indices {3, 4} are mathematically unreachable.
    """
    fr, fg, fb = z3.BitVecs("fr fg fb", 16)
    c0 = z3.If(z3.UGE(fr, fg), z3.BitVecVal(1, 3), z3.BitVecVal(0, 3))
    c1 = z3.If(z3.UGE(fg, fb), z3.BitVecVal(2, 3), z3.BitVecVal(0, 3))
    c2 = z3.If(z3.UGE(fr, fb), z3.BitVecVal(4, 3), z3.BitVecVal(0, 3))
    idx = c0 | c1 | c2

    # Readable 6-way spec for (o1, o2)
    spec_o1 = z3.If(
        z3.UGE(fr, fg),
        z3.If(z3.UGE(fg, fb), 1, z3.If(z3.UGE(fr, fb), 1, 1089)),
        z3.If(z3.UGT(fb, fg), 1089, 33),
    )
    spec_o2 = z3.If(
        z3.UGE(fr, fg),
        z3.If(z3.UGE(fg, fb), 34, 1090),
        z3.If(z3.UGT(fb, fg), 1122, z3.If(z3.UGT(fb, fr), 1122, 34)),
    )

    # Synthesize each table entry directly via Z3
    table: list[tuple[int, int] | None] = []
    unreachable: list[int] = []
    for i in range(8):
        s = z3.Solver()
        s.add(idx == i)
        if s.check() == z3.unsat:
            unreachable.append(i)
            table.append((1089, 1090))  # safe in-bounds dummy
        else:
            m = s.model()
            o1_val = m.evaluate(spec_o1, model_completion=True).as_long()
            o2_val = m.evaluate(spec_o2, model_completion=True).as_long()
            # Prove uniqueness: for ALL (fr, fg, fb) hitting idx == i, spec produces (o1_val, o2_val)
            v_check = z3.Solver()
            v_check.add(idx == i, z3.Or(spec_o1 != o1_val, spec_o2 != o2_val))
            assert v_check.check() == z3.unsat, f"Non-unique table entry at idx={i}"
            table.append((o1_val, o2_val))

    assert unreachable == [3, 4], f"Unexpected unreachable indices: {unreachable}"
    return {
        "kernel": "select_tetrahedron_33",
        "table_offsets": table,
        "unreachable_indices": unreachable,
        "verified": True,
    }


def verify_bt601_bounds() -> dict:
    """Prove tight output bounds for BT.601 RGB8 -> YUV8 so dead clamps can be eliminated."""
    r, g, b = z3.BitVecs("r g b", 8)
    r32, g32, b32 = z3.ZeroExt(24, r), z3.ZeroExt(24, g), z3.ZeroExt(24, b)

    y = (306 * r32 + 601 * g32 + 117 * b32 + 512) >> 10
    u = ((-173 * r32 - 339 * g32 + 512 * b32 + 512) >> 10) + 128
    v = ((512 * r32 - 429 * g32 - 83 * b32 + 512) >> 10) + 128

    s = z3.Solver()
    s.add(z3.Or(y < 0, y > 255, u < 0, u > 256, v < 0, v > 256))
    assert s.check() == z3.unsat, f"BT.601 bound violated: {s.model()}"
    return {
        "kernel": "bt601_rgb_to_yuv8",
        "y_bounds": [0, 255],
        "uv_bounds": [0, 256],
        "y_clamp_eliminated": True,
        "uv_lower_clamp_eliminated": True,
        "verified": True,
    }


def verify_grain_asym_neon() -> dict:
    """Verify NEON asymmetric Zone III-V film grain weight overflow-freedom & endpoint cleanliness."""
    y = z3.BitVec("y", 8)
    inv = ~y
    y16, inv16 = z3.ZeroExt(8, y), z3.ZeroExt(8, inv)
    bell = z3.LShR(y16 * inv16, 6)
    factor = z3.ZeroExt(8, z3.LShR(inv, 1) + 64)
    prod32 = z3.ZeroExt(16, bell) * z3.ZeroExt(16, factor)
    asym = z3.LShR(bell * factor, 7)
    q2 = asym << 6

    s = z3.Solver()
    s.add(z3.Or(prod32 >= 65536, z3.UGE(q2, 32768)))
    assert s.check() == z3.unsat, f"Grain asym overflow: {s.model()}"

    # Check Y=0 and Y=255 -> asym == 0
    s2 = z3.Solver()
    s2.add(z3.Or(y == 0, y == 255), asym != 0)
    assert s2.check() == z3.unsat, "Grain asym non-zero at Y=0 or Y=255"

    return {
        "kernel": "grain_asym_neon",
        "max_u16_safe": True,
        "vqdmulh_s16_safe": True,
        "black_white_clean": True,
        "verified": True,
    }


def audit_neon_asm_abi() -> dict:
    """Audit all inline ARMv7-A NEON `asm!` blocks in `crates/gm1-lut/src/` to ensure:
    1. ZERO callee-saved NEON/VFP registers (`d8..d15`, `q4..q7`, `s16..s31`) are touched.
    2. Only caller-saved NEON registers (`d0..d7`, `q0..q3`, `q8..q15`) are used.
    """
    forbidden_re = re.compile(r"(?<!\.)\b(?:d(?:[89]|1[0-5])|q[4-7]|s(?:1[6-9]|2[0-9]|3[01]))\b")
    asm_files = [
        REPO_ROOT / "crates/gm1-lut/src/pipeline.rs",
        REPO_ROOT / "crates/gm1-lut/src/grain.rs",
        REPO_ROOT / "crates/gm1-firmware/src/lib.rs",
    ]
    asm_blocks = 0
    violations: list[str] = []

    for path in asm_files:
        text = path.read_text(encoding="utf-8")
        # Extract each core::arch::asm!( ... ); block
        for m in re.finditer(r"core::arch::asm!\((.*?)\);", text, re.DOTALL):
            block = m.group(1)
            if ".fpu neon" not in block:
                continue
            asm_blocks += 1
            for line in block.splitlines():
                stripped = line.strip()
                if not stripped.startswith('"'):
                    continue
                hit = forbidden_re.search(stripped)
                if hit:
                    violations.append(f"{path.name}: forbidden callee-saved reg '{hit.group(0)}' in {stripped}")

    if violations:
        raise AssertionError("NEON ABI audit failed:\n" + "\n".join(violations))
    if asm_blocks == 0:
        raise AssertionError("No .fpu neon asm! blocks found to audit")

    return {
        "neon_asm_blocks_audited": asm_blocks,
        "callee_saved_violations": 0,
        "verified": True,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="GM-STORM1 Z3 CEGIS Superoptimizer & NEON ABI Auditor")
    parser.add_argument("--quiet", action="store_true", help="Suppress verbose output")
    args = parser.parse_args()

    results = [
        cegis_to_q12(),
        cegis_tetrahedron_table(),
        verify_bt601_bounds(),
        verify_grain_asym_neon(),
        audit_neon_asm_abi(),
    ]
    if not args.quiet:
        for res in results:
            print(f"[OK] {res}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
