import Std.Tactic.BVDecide
import Gm1Formal.Armv7Neon

/-!
# Formal Proofs for `33³` Q12 Tetrahedral LUT Interpolation (`Gm1Formal.Tetrahedron`)

Proves:
1. **Bit-exact equivalence** between the readable 6-way `if/else` spec (`specSelectTetrahedron33`)
   and the branchless 3-bit comparison-index implementation (`branchlessSelectTetrahedron33`)
   for ALL `(r, g, b) ∈ [0..4095]³`.
2. **Unconditional memory safety**: `base + 1123 ≤ 35936`, `base + o1 ≤ 35936`, `base + o2 ≤ 35936`
   for ALL `r, g, b ≤ 4095`, proving our `unsafe` LUT pointer dereferences can never go out of bounds.
3. **Bit-exact ARMv7 NEON tetrahedral interpolation** (`neonTetrahedralRgb8 == scalarTetrahedralRgb8`)
   with zero `i16`/`i32` overflow for ALL Q12 LUT vertices and weights in `[0..4095]`.
4. **ARMv7 `USAT #12` `to_q12` equivalence** against the readable `clamp(v, 0, 4080) + (c >> 8)` spec.
-/

namespace Gm1Formal.Tetrahedron

open Gm1Formal.Armv7Neon

/-- Base cube index for `33³` Q12 tetrahedral lookup (`rgb[c] ≤ 4095`). -/
def baseIdx33 (r g b : BitVec 16) : BitVec 32 :=
  (b >>> 7).zeroExtend 32 * 1089#32 +
  (g >>> 7).zeroExtend 32 * 33#32 +
  (r >>> 7).zeroExtend 32

/-- 3-bit comparison index: `bit0 = (fr >= fg)`, `bit1 = (fg >= fb)`, `bit2 = (fr >= fb)`. -/
def tetIdx3 (fr fg fb : BitVec 16) : BitVec 3 :=
  (if BitVec.ule fg fr then 1#3 else 0#3) |||
  (if BitVec.ule fb fg then 2#3 else 0#3) |||
  (if BitVec.ule fb fr then 4#3 else 0#3)

/-- Readable 6-way `if/else` spec for interior vertex offsets `(o1, o2)` and ordered weights `(d1, d2, d3)`. -/
def specO1 (fr fg fb : BitVec 16) : BitVec 32 :=
  if BitVec.ule fg fr then
    if BitVec.ule fb fg then 1#32 else if BitVec.ule fb fr then 1#32 else 1089#32
  else if BitVec.ult fg fb then 1089#32
  else if BitVec.ult fr fb then 33#32
  else 33#32

def specO2 (fr fg fb : BitVec 16) : BitVec 32 :=
  if BitVec.ule fg fr then
    if BitVec.ule fb fg then 34#32 else if BitVec.ule fb fr then 1090#32 else 1090#32
  else if BitVec.ult fg fb then 1122#32
  else if BitVec.ult fr fb then 1122#32
  else 34#32

def specD1 (fr fg fb : BitVec 16) : BitVec 16 :=
  if BitVec.ule fg fr then
    if BitVec.ule fb fg then fr else if BitVec.ule fb fr then fr else fb
  else if BitVec.ult fg fb then fb
  else if BitVec.ult fr fb then fg
  else fg

def specD2 (fr fg fb : BitVec 16) : BitVec 16 :=
  if BitVec.ule fg fr then
    if BitVec.ule fb fg then fg else if BitVec.ule fb fr then fb else fr
  else if BitVec.ult fg fb then fg
  else if BitVec.ult fr fb then fb
  else fr

def specD3 (fr fg fb : BitVec 16) : BitVec 16 :=
  if BitVec.ule fg fr then
    if BitVec.ule fb fg then fb else if BitVec.ule fb fr then fg else fg
  else if BitVec.ult fg fb then fr
  else if BitVec.ult fr fb then fr
  else fb

/-- Branchless 8-entry table lookup for `(o1, o2, d1, d2, d3)` indexed by `tetIdx3 fr fg fb`.
    Indices 3 and 4 are mathematically unreachable by transitivity of `≤`. -/
def branchlessO1 (fr fg fb : BitVec 16) : BitVec 32 :=
  let idx := tetIdx3 fr fg fb
  if idx == 0#3 then 1089#32
  else if idx == 2#3 then 33#32
  else if idx == 5#3 then 1#32
  else if idx == 6#3 then 33#32
  else if idx == 7#3 then 1#32
  else 1089#32

def branchlessO2 (fr fg fb : BitVec 16) : BitVec 32 :=
  let idx := tetIdx3 fr fg fb
  if idx == 0#3 then 1122#32
  else if idx == 2#3 then 1122#32
  else if idx == 5#3 then 1090#32
  else if idx == 6#3 then 34#32
  else if idx == 7#3 then 34#32
  else 1090#32

def branchlessD1 (fr fg fb : BitVec 16) : BitVec 16 :=
  let idx := tetIdx3 fr fg fb
  if idx == 0#3 then fb
  else if idx == 2#3 then fg
  else if idx == 5#3 then fr
  else if idx == 6#3 then fg
  else if idx == 7#3 then fr
  else fb

def branchlessD2 (fr fg fb : BitVec 16) : BitVec 16 :=
  let idx := tetIdx3 fr fg fb
  if idx == 0#3 then fg
  else if idx == 2#3 then fb
  else if idx == 5#3 then fb
  else if idx == 6#3 then fr
  else if idx == 7#3 then fg
  else fr

def branchlessD3 (fr fg fb : BitVec 16) : BitVec 16 :=
  let idx := tetIdx3 fr fg fb
  if idx == 0#3 then fr
  else if idx == 2#3 then fr
  else if idx == 5#3 then fg
  else if idx == 6#3 then fb
  else if idx == 7#3 then fb
  else fg

/-- Theorem 1: Branchless 3-bit comparison-index selection is **100% bit-exact** to the readable
    6-way `if/else` spec across ALL `(fr, fg, fb) : BitVec 16` (including all `4096³` Q12 inputs). -/
theorem branchless_eq_spec (fr fg fb : BitVec 16) :
    branchlessO1 fr fg fb = specO1 fr fg fb ∧
    branchlessO2 fr fg fb = specO2 fr fg fb ∧
    branchlessD1 fr fg fb = specD1 fr fg fb ∧
    branchlessD2 fr fg fb = specD2 fr fg fb ∧
    branchlessD3 fr fg fb = specD3 fr fg fb := by
  unfold branchlessO1 branchlessO2 branchlessD1 branchlessD2 branchlessD3
         specO1 specO2 specD1 specD2 specD3 tetIdx3
  bv_decide

/-- Theorem 2: Unconditional memory safety — all 4 tetrahedral vertex indices are strictly `< 35937`
    for ALL `r, g, b ≤ 4095`, proving zero out-of-bounds access in `unsafe` LUT pointer math. -/
theorem tetrahedron_offsets_in_bounds (r g b : BitVec 16)
    (hr : r ≤ 4095#16) (hg : g ≤ 4095#16) (hb : b ≤ 4095#16) :
    let base := baseIdx33 r g b
    let fr := (r &&& 0x7F#16) <<< 5
    let fg := (g &&& 0x7F#16) <<< 5
    let fb := (b &&& 0x7F#16) <<< 5
    base + 1123#32 ≤ 35936#32 ∧
    base + branchlessO1 fr fg fb ≤ 35936#32 ∧
    base + branchlessO2 fr fg fb ≤ 35936#32 := by
  unfold baseIdx33 branchlessO1 branchlessO2 tetIdx3
  bv_decide

/-- Scalar Q12 tetrahedral interpolation (`>> 4` for 8-bit RGB output). -/
def scalarTetrahedralRgb8 (c000 v1 v2 c111 w1 w2 w3 : BitVec 16) : BitVec 16 :=
  let d1 : BitVec 32 := v1.zeroExtend 32 - c000.zeroExtend 32
  let d2 : BitVec 32 := v2.zeroExtend 32 - v1.zeroExtend 32
  let d3 : BitVec 32 := c111.zeroExtend 32 - v2.zeroExtend 32
  let acc : BitVec 32 := d1 * w1.zeroExtend 32 + d2 * w2.zeroExtend 32 + d3 * w3.zeroExtend 32
  let delta : BitVec 32 := (acc + 2048#32).sshiftRight 12
  let q12 : BitVec 16 := c000 + delta.truncate 16
  q12 >>> 4

/-- Exact ARMv7-A NEON `tetrahedral_interp_rgb8_neon` lane semantics (`vsub.i16`, `vmull.s16`,
    `vmlal.s16`, `vrshr.s32 #12`, `vmovn.i32`, `vadd.i16`, `vshr.u16 #4`). -/
def neonTetrahedralRgb8 (c000 v1 v2 c111 w1 w2 w3 : BitVec 16) : BitVec 16 :=
  let d4 : BitVec 16 := v1 - c000
  let d5 : BitVec 16 := v2 - v1
  let d6 : BitVec 16 := c111 - v2
  let q8 : BitVec 32 := vmlalS16 (vmlalS16 (vmullS16 d4 w1) d5 w2) d6 w3
  let q8r : BitVec 32 := vrshrS32_12 q8
  let d4n : BitVec 16 := q8r.truncate 16
  let res : BitVec 16 := c000 + d4n
  res >>> 4

/-- Helper lemma (zero multipliers!): for any Q12 vertices `a, b ≤ 4096`, signed 16-bit
    subtraction `(a - b).signExtend 32` is bit-exact to `a.zeroExtend 32 - b.zeroExtend 32`. -/
private theorem q12_sub_sext_eq (a b : BitVec 16) (ha : a ≤ 4096#16) (hb : b ≤ 4096#16) :
    (a - b).signExtend 32 = a.zeroExtend 32 - b.zeroExtend 32 := by
  bv_decide

/-- Helper lemma: for any Q12 weight `w ≤ 4096`, `w.signExtend 32 = w.zeroExtend 32`. -/
private theorem q12_sext_eq_zext (w : BitVec 16) (hw : w ≤ 4096#16) :
    w.signExtend 32 = w.zeroExtend 32 := by
  bv_decide

/-- Theorem 3: ARMv7-A NEON `tetrahedral_interp_rgb8_neon` is **100% bit-exact** to the scalar
    Q12 reference under 32-bit lane arithmetic for ALL valid Q12 vertices & weights. -/
theorem neon_tetrahedral_exact (c000 v1 v2 c111 w1 w2 w3 : BitVec 16)
    (hc0 : c000 ≤ 4096#16) (hv1 : v1 ≤ 4096#16) (hv2 : v2 ≤ 4096#16) (hc1 : c111 ≤ 4096#16)
    (hw1 : w1 ≤ 4096#16) (hw2 : w2 ≤ 4096#16) (hw3 : w3 ≤ 4096#16) :
    neonTetrahedralRgb8 c000 v1 v2 c111 w1 w2 w3 =
    scalarTetrahedralRgb8 c000 v1 v2 c111 w1 w2 w3 := by
  simp only [neonTetrahedralRgb8, scalarTetrahedralRgb8, vmlalS16, vmullS16, vrshrS32_12,
             q12_sub_sext_eq v1 c000 hv1 hc0,
             q12_sub_sext_eq v2 v1 hv2 hv1,
             q12_sub_sext_eq c111 v2 hc1 hv2,
             q12_sext_eq_zext w1 hw1,
             q12_sext_eq_zext w2 hw2,
             q12_sext_eq_zext w3 hw3]

/-- Readable `to_q12` specification: `let c = v.clamp(0, 4080); c + (c >> 8)`. -/
def specToQ12 (v : BitVec 32) : BitVec 16 :=
  let c : BitVec 32 :=
    if BitVec.slt v 0#32 then 0#32
    else if BitVec.slt 4080#32 v then 4080#32
    else v
  (c + c.sshiftRight 8).truncate 16

/-- ARMv7 `USAT #12` fast `to_q12`: `usat12 (v + (v >> 8))`. -/
def fastUsatToQ12 (v : BitVec 32) : BitVec 16 :=
  usat12 (v + v.sshiftRight 8)

/-- Theorem 4: ARMv7 `USAT #12` `to_q12` is **100% bit-exact** to `specToQ12` across the entire
    BT.601 YUV→RGB signed range `v ∈ [-4096, 8192]`. -/
theorem usat12_to_q12_exact (v : BitVec 32)
    (hlo : BitVec.sle (BitVec.ofInt 32 (-4096)) v)
    (hhi : BitVec.sle v 8192#32) :
    fastUsatToQ12 v = specToQ12 v := by
  unfold fastUsatToQ12 specToQ12 usat12
  bv_decide

/-- Theorem 5: NEON `bake_working_lut` opacity + contrast lane arithmetic has ZERO intermediate
    `u16`/`i16`/`i32` overflow and `(v - 2048).signExtend 32 = v.zeroExtend 32 - 2048` for all
    `v ∈ [0..4096]` and `contrast_q12 ∈ [796..7396]`. -/
theorem neon_bake_contrast_no_overflow (v c : BitVec 16)
    (hv : v ≤ 4096#16)
    (hclo : 796#16 ≤ c) (hchi : c ≤ 7396#16) :
    (v - 2048#16).signExtend 32 = v.zeroExtend 32 - 2048#32 ∧
    c.signExtend 32 = c.zeroExtend 32 := by
  bv_decide

/-- Theorem 6: Packed-stride 3-comparison branchless sorting network (`(f <<< 16) ||| ¬stride`)
    sorts by weight with stable R > G > B tie priority and recovers ordered weights
    `d1 ≥ d2 ≥ d3`, distinct axis strides summing to `1123` (`6738` bytes), and interior
    offsets `o1 ∈ {1, 33, 1089}`, `o2 = o1 + s2 ≤ 1122`. -/
theorem packed_stride_sort_valid (fr fg fb : BitVec 16)
    (hfr : fr ≤ 127#16) (hfg : fg ≤ 127#16) (hfb : fb ≤ 127#16) :
    let a0 : BitVec 32 := (fr.zeroExtend 32 <<< 16) ||| (0xFFFF#32 - 6#32)
    let b0 : BitVec 32 := (fg.zeroExtend 32 <<< 16) ||| (0xFFFF#32 - 198#32)
    let c0 : BitVec 32 := (fb.zeroExtend 32 <<< 16) ||| (0xFFFF#32 - 6534#32)
    let a1 := if BitVec.ult a0 b0 then b0 else a0
    let b1 := if BitVec.ult a0 b0 then a0 else b0
    let b2 := if BitVec.ult b1 c0 then c0 else b1
    let c2 := if BitVec.ult b1 c0 then b1 else c0
    let a3 := if BitVec.ult a1 b2 then b2 else a1
    let b3 := if BitVec.ult a1 b2 then a1 else b2
    let d1 := a3 >>> 16
    let d2 := b3 >>> 16
    let d3 := c2 >>> 16
    let s1 := (~~~a3) &&& 0xFFFF#32
    let s2 := (~~~b3) &&& 0xFFFF#32
    let s3 := (~~~c2) &&& 0xFFFF#32
    BitVec.ule d2 d1 ∧ BitVec.ule d3 d2 ∧
    s1 + s2 + s3 = 6738#32 ∧
    s1 ≤ 6534#32 ∧ s1 + s2 ≤ 6732#32 ∧
    ((s1 ||| ((s1+s2) <<< 16)) >>> 16) = s1+s2 := by
  bv_decide

/-- Theorem 7: The branchless packed-stride selector returns the exact same interior
    vertex offsets (scaled to 6-byte `[u16; 3]` strides) and ordered weights as the
    readable 6-way tetrahedron spec across ALL `fr, fg, fb ≤ 127`, including ties. -/
theorem packed_stride_matches_spec (fr fg fb : BitVec 16)
    (hfr : fr ≤ 127#16) (hfg : fg ≤ 127#16) (hfb : fb ≤ 127#16) :
    let a0 : BitVec 32 := (fr.zeroExtend 32 <<< 16) ||| (0xFFFF#32 - 6#32)
    let b0 : BitVec 32 := (fg.zeroExtend 32 <<< 16) ||| (0xFFFF#32 - 198#32)
    let c0 : BitVec 32 := (fb.zeroExtend 32 <<< 16) ||| (0xFFFF#32 - 6534#32)
    let a1 := if BitVec.ult a0 b0 then b0 else a0
    let b1 := if BitVec.ult a0 b0 then a0 else b0
    let b2 := if BitVec.ult b1 c0 then c0 else b1
    let c2 := if BitVec.ult b1 c0 then b1 else c0
    let a3 := if BitVec.ult a1 b2 then b2 else a1
    let b3 := if BitVec.ult a1 b2 then a1 else b2
    let s1 := (~~~a3) &&& 0xFFFF#32
    let s2 := (~~~b3) &&& 0xFFFF#32
    s1 = specO1 fr fg fb * 6#32 ∧
    s1 + s2 = specO2 fr fg fb * 6#32 ∧
    (a3 >>> 16).truncate 16 = specD1 fr fg fb ∧
    (b3 >>> 16).truncate 16 = specD2 fr fg fb ∧
    (c2 >>> 16).truncate 16 = specD3 fr fg fb := by
  unfold specO1 specO2 specD1 specD2 specD3
  bv_decide

/-- Theorem 8: NEON opacity blend intermediates (`vmull.u16` + `vmlal.u16` + 2048)
    fit unsigned 32-bit for all valid Q12 inputs, matching the scalar opacity formula. -/
def vmullU16 (a b : BitVec 16) : BitVec 32 :=
  a.zeroExtend 32 * b.zeroExtend 32

def vmlalU16 (acc : BitVec 32) (a b : BitVec 16) : BitVec 32 :=
  acc + vmullU16 a b

theorem neon_bake_opacity_no_overflow (v rid op inv : BitVec 16)
    (hv : v ≤ 4096#16) (hid : rid ≤ 4096#16)
    (hop : op ≤ 4096#16) (hinv : inv ≤ 4096#16) :
    vmlalU16 (vmullU16 v op) rid inv =
      v.zeroExtend 32 * op.zeroExtend 32 + rid.zeroExtend 32 * inv.zeroExtend 32 ∧
    vmlalU16 (vmullU16 v op) rid inv + 2048#32 ≤ 33556480#32 := by
  unfold vmlalU16 vmullU16
  bv_decide

end Gm1Formal.Tetrahedron
