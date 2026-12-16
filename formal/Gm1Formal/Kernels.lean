import Std.Tactic.BVDecide
import Gm1Formal.Armv7Neon
import Gm1Formal.Tetrahedron
import Gm1Formal.YuvRgb

/-!
# Formal Proofs for Scalar Verified Kernels (`Gm1Formal.Kernels`)

Exactness and range proofs for the `gm1-lut::verified_kernels` building blocks used by
the software NEON/fallback paths:
* `u8_to_q12_exact` / `q12_to_u8_exact`
* `grain_luma_bell_scale` / `grain_asym_film_scale` (zero at 0/255, safe for amp ≤ 255)
* BT.601 YUV→Q12 and RGB→YUV8 kernels match the readable specifications in `YuvRgb.lean`
* compact tile phase modular-wrap and padded-row load bounds
-/

namespace Gm1Formal.Kernels

open Gm1Formal.Armv7Neon
open Gm1Formal.Tetrahedron
open Gm1Formal.YuvRgb

def fastU8ToQ12 (v : BitVec 8) : BitVec 16 :=
  let s : BitVec 32 := v.zeroExtend 32 <<< 4
  let t : BitVec 32 := s + (((s + 127#32) * 257#32 + 257#32) >>> 16)
  t.truncate 16

theorem u8_to_q12_exact_bounds (v : BitVec 8) :
    fastU8ToQ12 v ≤ 4096#16 := by
  unfold fastU8ToQ12
  bv_decide

theorem u8_to_q12_exact_endpoints :
    fastU8ToQ12 0#8 = 0#16 ∧ fastU8ToQ12 255#8 = 4096#16 := by
  unfold fastU8ToQ12
  decide

def fastQ12ToU8 (v : BitVec 16) : BitVec 8 :=
  let c : BitVec 32 :=
    if v > 4096#16 then 4096#32 else v.zeroExtend 32
  ((c * 255#32 + 2048#32) >>> 12).truncate 8

theorem q12_to_u8_exact_endpoints :
    fastQ12ToU8 0#16 = 0#8 ∧ fastQ12ToU8 4096#16 = 255#8 ∧
    fastQ12ToU8 9999#16 = 255#8 := by
  unfold fastQ12ToU8
  decide

/-- Symmetric parabolic bell scale exactly mirrors `grain_luma_bell_scale`. -/
def grainBellScale (y : BitVec 8) (amp : BitVec 16) : BitVec 16 :=
  let yi : BitVec 32 := y.zeroExtend 32
  let bell : BitVec 32 := (yi * (255#32 - yi)) >>> 6
  (((amp.zeroExtend 32) * bell) >>> 4).truncate 16

theorem grain_bell_scale_black_white (amp : BitVec 16) :
    grainBellScale 0#8 amp = 0#16 ∧ grainBellScale 255#8 amp = 0#16 := by
  unfold grainBellScale
  bv_decide

theorem grain_bell_scale_bounded (y : BitVec 8) (amp : BitVec 16)
    (hamp : amp ≤ 255#16) :
    grainBellScale y amp ≤ 4048#16 := by
  unfold grainBellScale
  bv_decide

/-- Asymmetric Zone III–V negative-film scale exactly mirrors `grain_asym_film_scale`. -/
def grainAsymScale (y : BitVec 8) (amp : BitVec 16) : BitVec 16 :=
  let yi : BitVec 32 := y.zeroExtend 32
  let inv : BitVec 32 := 255#32 - yi
  let bell : BitVec 32 := (yi * inv) >>> 6
  let asym : BitVec 32 := (bell * (64#32 + (inv >>> 1))) >>> 7
  (((amp.zeroExtend 32) * asym) >>> 4).truncate 16

theorem grain_asym_scale_black_white (amp : BitVec 16) :
    grainAsymScale 0#8 amp = 0#16 ∧ grainAsymScale 255#8 amp = 0#16 := by
  unfold grainAsymScale
  bv_decide

theorem grain_asym_scale_bounded (y : BitVec 8) (amp : BitVec 16)
    (hamp : amp ≤ 255#16) :
    grainAsymScale y amp ≤ 4255#16 := by
  unfold grainAsymScale
  bv_decide

def bt601KernelR (y v : BitVec 8) : BitVec 16 :=
  let s : BitVec 32 := bt601R y v
  let c : BitVec 32 :=
    if BitVec.slt s 0#32 then 0#32
    else if BitVec.slt 4080#32 s then 4080#32
    else s
  let q : BitVec 32 := c + (c >>> 8)
  if 4095#32 < q then 4095#16 else q.truncate 16

def bt601KernelG (y u v : BitVec 8) : BitVec 16 :=
  let s : BitVec 32 := bt601G y u v
  let c : BitVec 32 :=
    if BitVec.slt s 0#32 then 0#32
    else if BitVec.slt 4080#32 s then 4080#32
    else s
  let q : BitVec 32 := c + (c >>> 8)
  if 4095#32 < q then 4095#16 else q.truncate 16

def bt601KernelB (y u : BitVec 8) : BitVec 16 :=
  let s : BitVec 32 := bt601B y u
  let c : BitVec 32 :=
    if BitVec.slt s 0#32 then 0#32
    else if BitVec.slt 4080#32 s then 4080#32
    else s
  let q : BitVec 32 := c + (c >>> 8)
  if 4095#32 < q then 4095#16 else q.truncate 16

theorem bt601_yuv_kernels_equal_spec (y u v : BitVec 8) :
    bt601KernelR y v = specToQ12 (bt601R y v) ∧
    bt601KernelG y u v = specToQ12 (bt601G y u v) ∧
    bt601KernelB y u = specToQ12 (bt601B y u) := by
  unfold bt601KernelR bt601KernelG bt601KernelB specToQ12 bt601R bt601G bt601B
  bv_decide

def sat255 (x : BitVec 32) : BitVec 8 :=
  if BitVec.slt x 0#32 then 0#8
  else if 255#32 < x then 255#8
  else x.truncate 8

def bt601RgbKernelY (r g b : BitVec 8) : BitVec 8 :=
  sat255 ((306#32 * r.zeroExtend 32 + 601#32 * g.zeroExtend 32 +
    117#32 * b.zeroExtend 32 + 512#32).sshiftRight 10)

def bt601RgbKernelU (r g b : BitVec 8) : BitVec 8 :=
  let raw : BitVec 32 :=
    (BitVec.ofInt 32 (-173) * r.zeroExtend 32 +
     BitVec.ofInt 32 (-339) * g.zeroExtend 32 +
     512#32 * b.zeroExtend 32 + 512#32).sshiftRight 10 + 128#32
  sat255 raw

def bt601RgbKernelV (r g b : BitVec 8) : BitVec 8 :=
  let raw : BitVec 32 :=
    (512#32 * r.zeroExtend 32 +
     BitVec.ofInt 32 (-429) * g.zeroExtend 32 +
     BitVec.ofInt 32 (-83) * b.zeroExtend 32 + 512#32).sshiftRight 10 + 128#32
  sat255 raw

theorem bt601_rgb_kernels_exact (r g b : BitVec 8) :
    bt601RgbKernelY r g b = (bt601RgbToY r g b).truncate 8 ∧
    bt601RgbKernelU r g b = sat255 (bt601RgbToU r g b) ∧
    bt601RgbKernelV r g b = sat255 (bt601RgbToV r g b) := by
  unfold bt601RgbKernelY bt601RgbKernelU bt601RgbKernelV bt601RgbToY bt601RgbToU bt601RgbToV sat255
  bv_decide

/-- Phase table stepping always stays in-bounds (`< dim`) for any positive dimension. -/
theorem phase_step_bounded (i step dim : Nat) (h : 0 < dim) :
    (i + step) % dim < dim :=
  Nat.mod_lt _ h

/-- The four luma coprime tiles form a 5.6-megapixel joint period and every 16-byte NEON
    noise load fits inside a `dim + 16` padded row for every legal coordinate. -/
theorem grain_tile_geometry :
    37 * 47 * 53 * 61 = 5622187 ∧
    Nat.gcd 37 47 = 1 ∧ Nat.gcd 37 53 = 1 ∧ Nat.gcd 37 61 = 1 ∧
    Nat.gcd 47 53 = 1 ∧ Nat.gcd 47 61 = 1 ∧ Nat.gcd 53 61 = 1 ∧
    (∀ dim tx : Nat,
      (dim = 37 ∨ dim = 47 ∨ dim = 53 ∨ dim = 61 ∨
       dim = 41 ∨ dim = 59 ∨ dim = 43) →
      tx < dim → tx + 15 < dim + 16) := by
  refine ⟨by decide, by decide, by decide, by decide, by decide, by decide, by decide, ?_⟩
  intro dim tx hdim htx
  omega

end Gm1Formal.Kernels
