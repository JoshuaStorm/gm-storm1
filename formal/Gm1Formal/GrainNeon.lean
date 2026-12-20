import Std.Tactic.BVDecide
import Gm1Formal.Armv7Neon

/-!
# Formal Proofs for ARMv7-A NEON Film Grain Kernels (`Gm1Formal.GrainNeon`)

Proves safety, highlight-cleanliness, and parity for the four-coprime luma and
`ColorDyeCloud` inline `asm!` kernels (`crates/gm1-lut/src/grain.rs`) across ALL
possible `BitVec 8` inputs:
1. Zero `u16` overflow in the asymmetric Zone III–V negative-film density curve.
2. Zero signed `i16` overflow in `asym << 6` (so `vqdmulh.s16` never hits `-32768²` saturation).
3. Four-tile `vhadd.s8` nesting stays in-range and pure black (`Y = 0`) / specular white
   (`Y = 255`) strictly produce `delta == 0` for bell, asymmetric luma, and dye chroma.
-/

namespace Gm1Formal.GrainNeon

open Gm1Formal.Armv7Neon

/-- Four-tile coprime noise average via nested `vhadd.s8`. -/
def neonQuadAvg (n0 n1 n2 n3 : BitVec 8) : BitVec 8 :=
  vhaddS8 (vhaddS8 n0 n1) (vhaddS8 n2 n3)

/-- Exact symmetric bell film-density weight (`(Y * (255 - Y)) >> 6`). -/
def neonBellWeightRaw (y : BitVec 8) : BitVec 16 :=
  let inv : BitVec 8 := ~~~y
  (vmullU8 y inv) >>> 6

/-- Exact NEON instruction sequence for the asymmetric Zone III–V negative-film weight (`q2`). -/
def neonAsymWeightRaw (y : BitVec 8) : BitVec 16 :=
  let inv : BitVec 8 := ~~~y                        -- vmvn d3, d0
  let bell : BitVec 16 := (vmullU8 y inv) >>> 6     -- vmull.u8 + vshr.u16 #6
  let factor8 : BitVec 8 := (inv >>> 1) + 64#8      -- vshr.u8 #1 + vadd.u8 #64
  let prod : BitVec 16 := bell * factor8.zeroExtend 16 -- vmovl.u8 + vmul.u16
  prod >>> 7                                        -- vshr.u16 #7

/-- Exact four-coprime asymmetric luma lane transformation (`apply_grain_yuyv_16px_quad_asym_neon`). -/
def neonQuadAsymGrainY (y n0 n1 n2 n3 amp : BitVec 8) : BitVec 8 :=
  let g : BitVec 8 := neonQuadAvg n0 n1 n2 n3
  let q1 : BitVec 16 := vmullS8 g amp
  let q2 : BitVec 16 := (neonAsymWeightRaw y) <<< 6
  let delta : BitVec 16 := (vqdmulhS16 q1 q2).sshiftRight 6
  vqmovunS16 (y.zeroExtend 16 + delta)

/-- Exact four-coprime symmetric bell luma lane transformation (`apply_grain_yuyv_16px_quad_bell_neon`). -/
def neonQuadBellGrainY (y n0 n1 n2 n3 amp : BitVec 8) : BitVec 8 :=
  let g : BitVec 8 := neonQuadAvg n0 n1 n2 n3
  let q1 : BitVec 16 := vmullS8 g amp
  let q2 : BitVec 16 := (neonBellWeightRaw y) <<< 7
  let delta : BitVec 16 := (vqdmulhS16 q1 q2).sshiftRight 7
  vqmovunS16 (y.zeroExtend 16 + delta)

/-- Exact dual-coprime `ColorDyeCloud` chroma (`U`/`V`) lane transformation. -/
def neonDyeChroma (uv y uvNoise0 uvNoise1 ampC : BitVec 8) : BitVec 8 :=
  let uvNoise : BitVec 8 := vhaddS8 uvNoise0 uvNoise1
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

/-- Bell weight also stays non-negative and safely below `32768` after `<<< 7`. -/
theorem bell_weight_no_s16_overflow (y : BitVec 8) :
    (neonBellWeightRaw y <<< 7) < 32768#16 := by
  unfold neonBellWeightRaw vmullU8
  bv_decide

/-- Theorem 3: Specular white (`Y = 255`) and pure black (`Y = 0`) stay untouched for
    ALL four-coprime asymmetric luma noise/amplitude inputs. -/
theorem quad_asym_preserves_black_and_white (n0 n1 n2 n3 amp : BitVec 8) :
    neonQuadAsymGrainY 0#8 n0 n1 n2 n3 amp = 0#8 ∧
    neonQuadAsymGrainY 255#8 n0 n1 n2 n3 amp = 255#8 := by
  unfold neonQuadAsymGrainY neonAsymWeightRaw neonQuadAvg vmullU8 vmullS8 vqdmulhS16
    vqmovunS16 vhaddS8
  bv_decide

/-- Theorem 4: Specular white/black stay untouched for ALL four-coprime bell inputs. -/
theorem quad_bell_preserves_black_and_white (n0 n1 n2 n3 amp : BitVec 8) :
    neonQuadBellGrainY 0#8 n0 n1 n2 n3 amp = 0#8 ∧
    neonQuadBellGrainY 255#8 n0 n1 n2 n3 amp = 255#8 := by
  unfold neonQuadBellGrainY neonBellWeightRaw neonQuadAvg vmullU8 vmullS8 vqdmulhS16
    vqmovunS16 vhaddS8
  bv_decide

/-- Theorem 5: `ColorDyeCloud` chroma (`U`/`V`) stays 100% neutral in pure shadows and
    specular highlights for ALL dual-coprime chroma noise/amplitude inputs. -/
theorem dye_chroma_preserves_black_and_white (uv uvNoise0 uvNoise1 ampC : BitVec 8) :
    neonDyeChroma uv 0#8 uvNoise0 uvNoise1 ampC = uv ∧
    neonDyeChroma uv 255#8 uvNoise0 uvNoise1 ampC = uv := by
  unfold neonDyeChroma neonAsymWeightRaw vmullU8 vmullS8 vqdmulhS16 vqmovunS16 vhaddS8
  bv_decide

/-- Reference scalar Fujifilm X-Processor 5 flat-plateau weight (`grain_fuji_plateau_scale(y, 16)`
    in `crates/gm1-lut/src/verified_kernels.rs`). -/
def fujiPlateauWeightRef (y : BitVec 8) : BitVec 8 :=
  let yi : BitVec 32 := y.zeroExtend 32
  let w : BitVec 32 :=
    if yi == 0#32 || yi == 255#32 then 0#32
    else if BitVec.ule yi 64#32 then 165#32 + (yi * 90#32) / 64#32
    else if BitVec.ule yi 208#32 then 255#32 - ((yi - 64#32) * 20#32) / 144#32
    else if BitVec.ule yi 240#32 then 235#32 - ((yi - 208#32) * 27#32) / 32#32
    else ((255#32 - yi) * 208#32) / 15#32
  w.truncate 8

/-- Exact ARMv7-A NEON instruction sequence for the Fujifilm X-Processor 5 flat-plateau weight
    in `apply_grain_yuyv_16px_quad_fuji_neon` (`crates/gm1-lut/src/grain.rs`). -/
def neonFujiWeightRaw (y : BitVec 8) : BitVec 8 :=
  let l1 : BitVec 8 := vqaddU8 (vqshrnU16_6 (vmullU8 y 90#8)) 165#8
  let k2 : BitVec 8 := vqsubU8 y 64#8
  let l2 : BitVec 8 := ~~~((vqdmulhS16 (k2.zeroExtend 16) 4552#16).truncate 8)
  let k3 : BitVec 8 := vqsubU8 y 184#8
  let l3 : BitVec 8 := ~~~(((vqsubU16 (vmullU8 k3 27#8) 8#16) >>> 5).truncate 8)
  let inv : BitVec 8 := vminU8 (~~~y) 19#8
  let l4 : BitVec 8 := vqmovunS16 (vqdmulhS16 (inv.zeroExtend 16 <<< 4) 28399#16)
  let w : BitVec 8 := vminU8 (vminU8 (vminU8 l1 l2) l3) l4
  if y == 0#8 then 0#8 else w

/-- Exact four-coprime `FujiXTrans` luma lane transformation (`apply_grain_yuyv_16px_quad_fuji_neon`). -/
def neonQuadFujiGrainY (y n0 n1 n2 n3 amp : BitVec 8) : BitVec 8 :=
  let g : BitVec 8 := neonQuadAvg n0 n1 n2 n3
  let q3 : BitVec 16 := vmullS8 g amp
  let q2 : BitVec 16 := (neonFujiWeightRaw y).zeroExtend 16 <<< 7
  let delta : BitVec 16 := (vqdmulhS16 q3 q2).sshiftRight 7
  vqmovunS16 (y.zeroExtend 16 + delta)

/-- Theorem 6: `neonFujiWeightRaw` is 100% bit-exact to `grain_fuji_plateau_scale(y, 16)`
    for EVERY `y : BitVec 8` (`0..=255`). -/
theorem fuji_weight_exact (y : BitVec 8) :
    neonFujiWeightRaw y = fujiPlateauWeightRef y := by
  unfold neonFujiWeightRaw fujiPlateauWeightRef vqaddU8 vqsubU8 vqsubU16 vqshrnU16_6 vminU8
    vmullU8 vqdmulhS16 vqmovunS16
  bv_decide

/-- Theorem 7: `neonFujiWeightRaw y <<< 7` stays strictly `< 32768` (always non-negative `i16`),
    so `vqdmulh.s16` never hits signed overflow or `-32768²` saturation. -/
theorem fuji_weight_no_s16_overflow (y : BitVec 8) :
    ((neonFujiWeightRaw y).zeroExtend 16 <<< 7) < 32768#16 := by
  unfold neonFujiWeightRaw vqaddU8 vqsubU8 vqsubU16 vqshrnU16_6 vminU8 vmullU8 vqdmulhS16 vqmovunS16
  bv_decide

/-- Theorem 8: Specular white (`Y = 255`) and pure black (`Y = 0`) stay untouched for
    ALL four-coprime `FujiXTrans` noise/amplitude inputs. -/
theorem quad_fuji_preserves_black_and_white (n0 n1 n2 n3 amp : BitVec 8) :
    neonQuadFujiGrainY 0#8 n0 n1 n2 n3 amp = 0#8 ∧
    neonQuadFujiGrainY 255#8 n0 n1 n2 n3 amp = 255#8 := by
  unfold neonQuadFujiGrainY neonFujiWeightRaw neonQuadAvg vqaddU8 vqsubU8 vqsubU16 vqshrnU16_6
    vminU8 vmullU8 vmullS8 vqdmulhS16 vqmovunS16 vhaddS8
  bv_decide

end Gm1Formal.GrainNeon
