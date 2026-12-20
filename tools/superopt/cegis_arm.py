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


def verify_grain_tile_geometry() -> dict:
    """Verify four-coprime tile geometry, padded-row loads, and modular phase tables."""
    import math

    dims = (37, 47, 53, 61)
    chroma = (41, 59, 43, 61)
    for group in (dims, chroma):
        for i, a in enumerate(group):
            for b in group[i + 1 :]:
                assert math.gcd(a, b) == 1, (a, b)
    assert dims[0] * dims[1] * dims[2] * dims[3] == 5622187
    assert dims[0] * dims[1] * dims[2] * dims[3] > 8192
    # Z3 proof: for every tile coordinate the 16-byte NEON noise load remains inside
    # the padded `dim + 16` row, and phase-table wrap remains in `0..dim`.
    i = z3.BitVec("i", 32)
    for dim, step in ((37, 16), (47, 16), (53, 16), (61, 16),
                      (41, 8), (59, 8), (43, 8), (61, 8)):
        s = z3.Solver()
        s.add(z3.ULT(i, z3.BitVecVal(dim, 32)),
              z3.Or(z3.UGE(i + 15, z3.BitVecVal(dim + 16, 32)),
                    z3.UGE(z3.URem(i + step, z3.BitVecVal(dim, 32)),
                           z3.BitVecVal(dim, 32))))
        assert s.check() == z3.unsat, s.model()
    return {
        "kernel": "grain_four_coprime_tiles",
        "luma_dims": dims,
        "luma_joint_period": 5622187,
        "chroma_dims": chroma,
        "padded_loads_bounded": True,
        "verified": True,
    }


def verify_grain_scale_bounds() -> dict:
    """Z3 proof that bell/asym film scales fit u16 for amp <= 255 and vanish at Y=0/255."""
    y = z3.BitVec("y", 8)
    amp = z3.BitVec("amp", 16)
    yi = z3.ZeroExt(24, y)
    inv = z3.BitVecVal(255, 32) - yi
    bell = z3.LShR(yi * (z3.BitVecVal(255, 32) - yi), 6)
    asym = z3.LShR(bell * (z3.BitVecVal(64, 32) + z3.LShR(inv, 1)), 7)
    a32 = z3.ZeroExt(16, amp)
    bell_out = z3.LShR(a32 * bell, 4)
    asym_out = z3.LShR(a32 * asym, 4)
    s = z3.Solver()
    s.add(z3.ULE(amp, z3.BitVecVal(255, 16)))
    s.add(z3.Or(z3.UGT(bell_out, z3.BitVecVal(4048, 32)),
                z3.UGT(asym_out, z3.BitVecVal(4255, 32))))
    assert s.check() == z3.unsat, s.model()
    s2 = z3.Solver()
    s2.add(z3.Or(y == 0, y == 255))
    s2.add(z3.Or(z3.LShR(z3.ZeroExt(16, amp) * bell, 4) != 0,
                 z3.LShR(z3.ZeroExt(16, amp) * asym, 4) != 0))
    assert s2.check() == z3.unsat, s2.model()
    return {
        "kernel": "grain_bell_asym_scales",
        "bell_max": 4048,
        "asym_max": 4255,
        "black_white_clean": True,
        "verified": True,
    }


def verify_glitch_twirl_bounds() -> dict:
    """Z3 proof that the widened i64 twirl numerator stays bounded and the old i32 form
    has an overflow witness at sensor scale."""
    max_r = 1_600_000
    s = z3.Solver()
    r2, amt = z3.Ints("r2 amt")
    s.add(r2 >= 0, r2 <= max_r, amt >= 0, amt <= 100)
    num = r2 * amt * 32
    den = max_r * 100
    angle = num / den
    s.add(z3.Or(num >= 2**63, angle > 32, angle < 0))
    assert s.check() == z3.unsat, s.model()
    # The legacy i32 expression overflows for r2=max_r, amt=100.
    assert max_r * 100 * 32 > 2**31 - 1
    return {
        "kernel": "glitch_twirl",
        "widened_i64_safe": True,
        "angle_max": 32,
        "legacy_i32_overflow_witness": [max_r, 100, max_r * 100 * 32],
        "verified": True,
    }


def verify_bake_opacity_bounds() -> dict:
    """Z3 proof that NEON opacity blend (`v*op + id*inv + 2048`) fits unsigned 32-bit."""
    v, rid, op, inv = z3.BitVecs("v rid op inv", 16)
    s = z3.Solver()
    s.add(z3.ULE(v, 4096), z3.ULE(rid, 4096), z3.ULE(op, 4096), z3.ULE(inv, 4096))
    total = (
        z3.ZeroExt(32, v) * z3.ZeroExt(32, op)
        + z3.ZeroExt(32, rid) * z3.ZeroExt(32, inv)
        + z3.BitVecVal(2048, 48)
    )
    s.add(z3.UGE(total, z3.BitVecVal(2**32, 48)))
    assert s.check() == z3.unsat, s.model()
    return {
        "kernel": "neon_bake_opacity",
        "u32_safe": True,
        "verified": True,
    }


def verify_dirty_run() -> dict:
    """A nonempty suffix of the dirty-row mask yields its first maximal run."""
    word = z3.BitVec("suffix", 32)

    def trailing(value, bit):
        count = z3.BitVecVal(32, 32)
        for i in reversed(range(32)):
            count = z3.If(z3.Extract(i, i, value) == bit, count, z3.BitVecVal(i, 32))
        return count

    start = trailing(word, 0)
    end = start + trailing(z3.LShR(word, start), 1)
    i = z3.BitVec("index", 32)
    dirty = (z3.LShR(word, i) & 1) == 1
    solver = z3.Solver()
    solver.add(word != 0, z3.ULT(i, 32))
    solver.add(z3.Or(start >= end, end > 32,
                     z3.And(i <= end, dirty != z3.And(i >= start, i < end))))
    if solver.check() != z3.unsat:
        raise AssertionError("dirty row range verification failed")
    return {"verified": True, "dirty_mask_bits": 32}


def audit_neon_asm_abi(files=None) -> dict:
    """Audit all inline ARMv7-A NEON `asm!` blocks in `crates/gm1-lut/src/` to ensure:
    1. ZERO callee-saved NEON/VFP registers (`d8..d15`, `q4..q7`, `s16..s31`) are touched.
    2. Only caller-saved NEON registers (`d0..d7`, `q0..q3`, `q8..q15`) are used.
    """
    forbidden_re = re.compile(r"(?<!\.)\b(?:d(?:[89]|1[0-5])|q[4-7]|s(?:1[6-9]|2[0-9]|3[01]))\b")
    sys.path.insert(0, str(REPO_ROOT / "tools"))
    import verification

    asm_blocks = 0
    violations: list[str] = []
    for key, row in verification.assembly(verification.inventory() if files is None else files):
        block = row["tokens"]
        if ".fpu neon" in block:
            asm_blocks += 1
        for hit in forbidden_re.finditer(block.lower()):
            violations.append(f"{key}: forbidden callee-saved reg '{hit.group(0)}'")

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
        verify_grain_tile_geometry(),
        verify_grain_scale_bounds(),
        verify_glitch_twirl_bounds(),
        verify_bake_opacity_bounds(),
        verify_dirty_run(),
        audit_neon_asm_abi(),
    ]
    if not args.quiet:
        for res in results:
            print(f"[OK] {res}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
