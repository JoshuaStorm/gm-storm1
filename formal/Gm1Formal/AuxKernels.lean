import Std.Tactic.BVDecide
import Gm1Formal.GrainNeon

/-!
# Auxiliary Scalar Kernel Proofs (`Gm1Formal.AuxKernels`)

Machine-checked BitVec safety/range contracts for the scalar helpers moved into
`gm1-lut::verified_kernels` for direct Anneal MIR verification.
-/

namespace Gm1Formal.AuxKernels

open Gm1Formal.GrainNeon

/-- `light_leak_div255_fast` matches exact unsigned division by 255 on its fast path. -/
def div255Fast16 (x : BitVec 16) : BitVec 32 :=
  let w : BitVec 32 := x.zeroExtend 32
  (w + 1#32 + (w >>> 8)) >>> 8

theorem light_leak_div255_fast_exact (x : BitVec 16) (h : x ≤ 65534#16) :
    div255Fast16 x = (x.zeroExtend 32) / 255#32 := by
  unfold div255Fast16
  bv_decide

/-- The calibrated Fuji plateau weight is zero at pure black and pure white. -/
theorem fuji_plateau_endpoints :
    fujiPlateauWeightRef 0#8 = 0#8 ∧ fujiPlateauWeightRef 255#8 = 0#8 := by
  unfold fujiPlateauWeightRef
  decide

/-- The three signal-rack oscillator shapes stay within their documented signed range. -/
def signalOscBv (phase : BitVec 32) (shape : BitVec 8) : BitVec 32 :=
  let t := phase &&& 255#32
  if shape == 1#8 then
    t - 128#32
  else if shape == 2#8 then
    if t < 128#32 then -127#32 else 127#32
  else
    let d := if t < 128#32 then 128#32 - t else t - 128#32
    127#32 - 2#32 * d

theorem signal_osc_range (phase : BitVec 32) (shape : BitVec 8) :
    BitVec.sle (-129#32) (signalOscBv phase shape) ∧
    BitVec.sle (signalOscBv phase shape) 127#32 := by
  unfold signalOscBv
  bv_decide

/-- Signal-rack luma stays inside `0..=255`. -/
def signalLumaBv (r g b : BitVec 8) : BitVec 32 :=
  (r.zeroExtend 32 + 2#32 * g.zeroExtend 32 + b.zeroExtend 32) / 4#32

theorem signal_luma_bounds (r g b : BitVec 8) :
    signalLumaBv r g b ≤ 255#32 := by
  unfold signalLumaBv
  bv_decide

/-- Lens aperture scaling stays in `0..=256` for every f-stop and strength input. -/
def apertureScaleBv (f10 : BitVec 16) (strength : BitVec 8) : BitVec 32 :=
  let f := if f10 < 14#16 then 14#16 else if f10 > 220#16 then 220#16 else f10
  let f32 := f.zeroExtend 32
  let ap : BitVec 32 :=
    if f32 ≤ 20#32 then 256#32
    else if f32 ≥ 110#32 then 80#32
    else 256#32 - (f32 - 20#32) * 176#32 / 90#32
  let s := if strength > 100#8 then 100#8 else strength
  (ap * s.zeroExtend 32) / 100#32

theorem aperture_scale_bounds (f10 : BitVec 16) (strength : BitVec 8) :
    apertureScaleBv f10 strength ≤ 256#32 := by
  unfold apertureScaleBv
  bv_decide

/-- Diffusion span scaling clamps to `0..=4096`. -/
def diffusionScaleBv (combined inv_span : BitVec 32) : BitVec 16 :=
  let v := (combined * inv_span) >>> 16
  if v > 4096#32 then 4096#16 else v.truncate 16

theorem diffusion_scale_bounds (combined inv_span : BitVec 32) :
    diffusionScaleBv combined inv_span ≤ 4096#16 := by
  unfold diffusionScaleBv
  bv_decide

/-- The warped triangle wave stays within `-128..=128`. -/
def warpWaveBv (t : BitVec 32) : BitVec 32 :=
  let p := t &&& 511#32
  if p < 256#32 then p - 128#32 else 384#32 - p

theorem warp_wave_bounds (t : BitVec 32) :
    BitVec.sle (-128#32) (warpWaveBv t) ∧ BitVec.sle (warpWaveBv t) 128#32 := by
  unfold warpWaveBv
  bv_decide

/-- Rectangular luma weights never overflow their byte output. -/
def glitchLumaBv (r g b : BitVec 8) : BitVec 32 :=
  (77#32 * r.zeroExtend 32 + 150#32 * g.zeroExtend 32 + 29#32 * b.zeroExtend 32) >>> 8

theorem glitch_luma_bounds (r g b : BitVec 8) :
    glitchLumaBv r g b ≤ 255#32 := by
  unfold glitchLumaBv
  bv_decide

/-- Screen-blending a halo never darkens the destination and stays inside a byte. -/
def screenBlendBv (dst : BitVec 8) (halo : BitVec 32) : BitVec 8 :=
  let h := if halo > 255#32 then 255#32 else halo
  let inv := (255#32 - dst.zeroExtend 32) * h
  let add := (inv + 128#32) >>> 8
  let sum := dst.zeroExtend 32 + add
  if sum > 255#32 then 255#8 else sum.truncate 8

theorem halation_screen_blend_bounds (dst : BitVec 8) (halo : BitVec 32) :
    dst ≤ screenBlendBv dst halo := by
  unfold screenBlendBv
  bv_decide

/-- Twirl angle indexing always masks into the 32-entry sine table. -/
theorem twirl_angle_table_mask (angle : BitVec 32) :
    ((angle &&& 31#32).truncate 3) ≤ 7#3 ∧ (angle &&& 31#32) ≤ 31#32 := by
  bv_decide

end Gm1Formal.AuxKernels
