import Std.Tactic.BVDecide
import Gm1Formal.Armv7Neon

/-!
# Formal Proofs for ARMv7-A NEON Film Grain Kernels (`Gm1Formal.GrainNeon`)

Proves safety, highlight-cleanliness, and parity for `HalideCoprime` and `ColorDyeCloud`
inline `asm!` kernels (`crates/gm1-lut/src/grain.rs`) across ALL possible `BitVec 8` inputs:
1. Zero `u16` overflow in the asymmetric Zone III–V negative-film density curve.
2. Zero signed `i16` overflow in `asym << 6` (so `vqdmulh.s16` never hits `-32768²` saturation).
3. Pure black (`Y = 0`) and specular white (`Y = 255`) strictly produce `delta == 0` for BOTH
   luma (`Y`) and `ColorDyeCloud` chroma (`U`/`V`).
-/

namespace Gm1Formal.GrainNeon

open Gm1Formal.Armv7Neon

/-- Exact NEON instruction sequence for the asymmetric Zone III–V negative-film weight (`q2`). -/
def neonAsymWeightRaw (y : BitVec 8) : BitVec 16 :=
  let inv : BitVec 8 := ~~~y                        -- vmvn d3, d0
  let bell : BitVec 16 := (vmullU8 y inv) >>> 6     -- vmull.u8 + vshr.u16 #6
  let factor8 : BitVec 8 := (inv >>> 1) + 64#8      -- vshr.u8 #1 + vadd.u8 #64
  let prod : BitVec 16 := bell * factor8.zeroExtend 16 -- vmovl.u8 + vmul.u16
  prod >>> 7                                        -- vshr.u16 #7

/-- Exact NEON `apply_grain_yuyv_8px_coprime_neon` lane transformation. -/
def neonCoprimeGrainY (y n64 n53 amp : BitVec 8) : BitVec 8 :=
  let g : BitVec 8 := vhaddS8 n64 n53               -- vhadd.s8 d2, d2, d3
  let q1 : BitVec 16 := vmullS8 g amp               -- vmull.s8 q1, d2, d6
  let q2 : BitVec 16 := (neonAsymWeightRaw y) <<< 6 -- vshl.i16 q2, q2, #6
  let delta : BitVec 16 := (vqdmulhS16 q1 q2).sshiftRight 6 -- vqdmulh.s16 + vshr.s16 #6
  vqmovunS16 (y.zeroExtend 16 + delta)              -- vmovl.u8 + vadd.i16 + vqmovun.s16

/-- Exact NEON `apply_grain_yuyv_8px_dye_neon` chroma (`U`/`V`) lane transformation. -/
def neonDyeChroma (uv y uvNoise ampC : BitVec 8) : BitVec 8 :=
  let q1 : BitVec 16 := vmullS8 uvNoise ampC
  let q8 : BitVec 16 := (neonAsymWeightRaw y) <<< 6
  let delta : BitVec 16 := (vqdmulhS16 q1 q8).sshiftRight 6
  vqmovunS16 (uv.zeroExtend 16 + delta)

/-- Theorem 1: `bell(Y) * (64 + (255 - Y)/2)` NEVER overflows `u16` for any `Y : BitVec 8`. -/
theorem asym_weight_no_u16_overflow (y : BitVec 8) :
    let inv : BitVec 8 := ~~~y
    let bell32 : BitVec 32 := ((vmullU8 y inv) >>> 6).zeroExtend 32
    let factor32 : BitVec 32 := ((inv >>> 1) + 64#8).zeroExtend 32
    bell32 * factor32 < 65536#32 := by
  unfold vmullU8
  bv_decide

/-- Theorem 2: `neonAsymWeightRaw y <<< 6` is strictly `< 32768` (always non-negative `i16`),
    proving `vqdmulh.s16` NEVER hits signed overflow or the `-32768²` saturation corner case. -/
theorem asym_weight_no_s16_overflow (y : BitVec 8) :
    (neonAsymWeightRaw y <<< 6) < 32768#16 := by
  unfold neonAsymWeightRaw vmullU8
  bv_decide

/-- Theorem 3: Specular white (`Y = 255`) and pure black (`Y = 0`) strictly stay untouched
    (`delta == 0`) for ALL `n64, n53, amp : BitVec 8`. -/
theorem coprime_preserves_black_and_white (n64 n53 amp : BitVec 8) :
    neonCoprimeGrainY 0#8 n64 n53 amp = 0#8 ∧
    neonCoprimeGrainY 255#8 n64 n53 amp = 255#8 := by
  unfold neonCoprimeGrainY neonAsymWeightRaw vhaddS8 vmullU8 vmullS8 vqdmulhS16 vqmovunS16
  bv_decide

/-- Theorem 4: `ColorDyeCloud` chroma (`U`/`V`) stays 100% neutral (untouched) in pure shadows
    (`Y = 0`) and specular highlights (`Y = 255`) for ALL `uv, uvNoise, ampC : BitVec 8`. -/
theorem dye_chroma_preserves_black_and_white (uv uvNoise ampC : BitVec 8) :
    neonDyeChroma uv 0#8 uvNoise ampC = uv ∧
    neonDyeChroma uv 255#8 uvNoise ampC = uv := by
  unfold neonDyeChroma neonAsymWeightRaw vmullU8 vmullS8 vqdmulhS16 vqmovunS16
  bv_decide

end Gm1Formal.GrainNeon
