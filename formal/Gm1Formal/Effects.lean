import Std.Tactic.BVDecide

namespace Gm1Formal.Effects

def wave (v : BitVec 32) : BitVec 8 :=
  let m := v &&& 511#32
  (if m > 255#32 then 511#32 - m else m).truncate 8

theorem wave_period (v : BitVec 32) : wave (v + 512#32) = wave v := by
  unfold wave
  bv_decide

theorem wave_reflection (v : BitVec 32) : wave (511#32 - v) = wave v := by
  unfold wave
  bv_decide

theorem mask_normalizes (mask : BitVec 32) :
    ((mask &&& 0x3ffff#32) >>> 18) = 0 ∧
    ((mask &&& 0x3ffff#32) &&& 0x3ffff#32) = (mask &&& 0x3ffff#32) := by bv_decide

/-- The signal rack folds a deterministic pixel function over enabled stages. -/
def rack (stages : List (Bool × (Nat → Nat))) (pixel : Nat) : Nat :=
  stages.foldl (fun p stage => if stage.1 then stage.2 p else p) pixel

theorem disabled_identity (stages : List (Bool × (Nat → Nat))) (pixel : Nat)
    (h : ∀ s ∈ stages, s.1 = false) : rack stages pixel = pixel := by
  induction stages with
  | nil => rfl
  | cons s xs ih =>
    simp only [List.forall_mem_cons] at h
    simpa [rack, h.1] using ih h.2

/-- Arithmetic right shifts implement floor division, including negative deltas. -/
theorem halation_stable (acc v scale : Int) (ha : 0 ≤ acc ∧ acc ≤ 65535)
    (hv : 0 ≤ v ∧ v ≤ 65535) (hs : scale = 2 ∨ scale = 4 ∨ scale = 8 ∨ scale = 16) :
    let next := acc + (v - acc) / scale
    min acc v ≤ next ∧ next ≤ max acc v ∧ 0 ≤ next ∧ next ≤ 65535 := by
  rcases hs with rfl | rfl | rfl | rfl <;> dsimp <;> omega

theorem feedback_index (x y c : Nat) (hx : x < 180) (hy : y < 120) (hc : c < 3) :
    (y * 180 + x) * 3 + c < 64800 := by omega

theorem feedback_decay (amount k channel : Nat) (ha : amount ≤ 100)
    (hk : k < 5) (hc : channel ≤ 255) :
    let gain := (100 + amount * 140 / 100) * (210 - k * 34) / 256
    gain ≤ 196 ∧ channel * gain / 256 ≤ channel := by
  have hp := Nat.mul_le_mul (show 100 + amount * 140 / 100 ≤ 240 by omega)
                            (show 210 - k * 34 ≤ 210 by omega)
  dsimp
  have hg : (100 + amount * 140 / 100) * (210 - k * 34) / 256 ≤ 196 := by omega
  have bound := Nat.mul_le_mul_left channel hg
  omega


/-- The sector has five disjoint 80-byte slot records and five 18-byte extensions. -/
theorem lab_sector (i : Nat) (hi : i < 5) :
    16 + 80*i + 68 + 12 ≤ 416 ∧ 416 + 18*i + 18 ≤ 506 ∧
    (if i = 4 then 506 else 8+2*i) + 2 ≤ 508 := by split <;> omega

theorem temporal_mix (a b k : Nat) (ha : a ≤ 255) (hb : b ≤ 255) (hk : k ≤ 16) :
    (a*(16-k) + b*k)/16 ≤ 255 := by
  have x := Nat.mul_le_mul_right (16-k) ha
  have y := Nat.mul_le_mul_right k hb
  omega

theorem grid_sample (x w : Nat) (hx : x < w) : x * 180 / w < 180 := by
  apply (Nat.div_lt_iff_lt_mul (by omega : 0 < w)).mpr
  rw [Nat.mul_comm 180 w]
  omega

theorem composite_signed (y c : Int) (hy : 0 ≤ y ∧ y ≤ 255)
    (hc : -128 ≤ c ∧ c ≤ 128) : -32768 ≤ y + c ∧ y + c ≤ 32767 := by omega

theorem packed_controls (lo hi : BitVec 8) (hl : lo < 16) (hh : hi < 16) :
    let packed := lo ||| (hi <<< 4)
    packed &&& 15 = lo ∧ packed >>> 4 = hi := by bv_decide

theorem sector_separation (i j : Nat) (order : i < j) (bound : j < 5) :
    16 + i*80 + 80 ≤ 16 + j*80 ∧
    416 + i*18 + 18 ≤ 416 + j*18 ∧
    (if i = 4 then 506 else 8+2*i) + 2 ≤ (if j = 4 then 506 else 8+2*j) := by
  split <;> split <;> omega

end Gm1Formal.Effects
