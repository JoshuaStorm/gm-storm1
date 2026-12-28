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
    ((mask &&& 0x3fffff#32) >>> 22) = 0 ∧
    ((mask &&& 0x3fffff#32) &&& 0x3fffff#32) = (mask &&& 0x3fffff#32) := by bv_decide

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

/-- Multiply two bounded signed integers without needing nonlinear arithmetic. -/
theorem int_mul_bounds (a b A B : Int) (hA : 0 ≤ A) (hB : 0 ≤ B)
    (ha : -A ≤ a ∧ a ≤ A) (hb : -B ≤ b ∧ b ≤ B) :
    -(A * B) ≤ a * b ∧ a * b ≤ A * B := by
  have haN : a.natAbs ≤ A.natAbs := by omega
  have hbN : b.natAbs ≤ B.natAbs := by omega
  have hmul : (a * b).natAbs ≤ A.natAbs * B.natAbs := by
    rw [Int.natAbs_mul]
    exact Nat.mul_le_mul haN hbN
  have hAB : A.natAbs * B.natAbs = A * B := by
    rw [Int.natAbs_of_nonneg hA, Int.natAbs_of_nonneg hB]
  have hbound : (a * b).natAbs ≤ A * B := by omega
  have hle : a * b ≤ (a * b).natAbs := Int.le_natAbs
  have hge : -(a * b) ≤ (-(a * b)).natAbs := Int.le_natAbs
  rw [Int.natAbs_neg] at hge
  constructor
  · have hlow : -(a * b) ≤ A * B := Int.le_trans hge hbound
    have hneg : -(A * B) ≤ a * b := by
      rw [show a * b = - (-(a * b)) by simp]
      exact Int.neg_le_neg_iff.mpr hlow
    exact hneg
  · exact Int.le_trans hle hbound

/-- Twirl angle index (`0..32` before 5-bit table mask) can never exceed 32. -/
theorem twirl_angle_bounded (r2 maxR amt : Nat) (hmax : 0 < maxR) (hr : r2 ≤ maxR) :
    (r2 * min amt 100 * 32) / (maxR * 100) ≤ 32 := by
  have hmin := Nat.min_le_right amt 100
  have h1 : r2 * min amt 100 ≤ maxR * 100 :=
    Nat.mul_le_mul hr hmin
  have h2 : r2 * min amt 100 * 32 ≤ maxR * 100 * 32 :=
    Nat.mul_le_mul_right 32 h1
  have hd : 0 < maxR * 100 := Nat.mul_pos hmax (by decide)
  rw [Nat.div_le_iff_le_mul hd]
  have h2' : r2 * min amt 100 * 32 ≤ 32 * (maxR * 100) := by
    simpa [Nat.mul_comm] using h2
  omega

/-- For GM1 image dimensions up to 8192×8192, the widened i64 twirl numerator always fits
    below `2^63` (while the old i32 form could overflow on sensors above ~1.6k px). -/
theorem twirl_i64_intermediate_safe (w h r2 : Nat)
    (hw : w ≤ 8192) (hh : h ≤ 8192)
    (hr : r2 ≤ (w / 2) * (w / 2) + (h / 2) * (h / 2)) :
    r2 * min 100 100 * 32 < 2 ^ 63 := by
  have hw2 : w / 2 ≤ 4096 := by omega
  have hh2 : h / 2 ≤ 4096 := by omega
  have hw_sq : (w / 2) * (w / 2) ≤ 4096 * 4096 := Nat.mul_le_mul hw2 hw2
  have hh_sq : (h / 2) * (h / 2) ≤ 4096 * 4096 := Nat.mul_le_mul hh2 hh2
  have hmax : r2 ≤ 4096 * 4096 + 4096 * 4096 := by omega
  have h1 : r2 * 100 ≤ (4096 * 4096 + 4096 * 4096) * 100 :=
    Nat.mul_le_mul_right 100 hmax
  have h2 : r2 * 100 * 32 ≤ (4096 * 4096 + 4096 * 4096) * 100 * 32 :=
    Nat.mul_le_mul_right 32 h1
  have hconst : (4096 * 4096 + 4096 * 4096) * 100 * 32 < 2 ^ 63 := by decide
  exact Nat.lt_of_le_of_lt h2 hconst

theorem ediv_bounds (x lo hi d : Int) (hd : 0 < d)
    (hlo : lo * d ≤ x) (hhi : x ≤ hi * d) :
    lo ≤ x / d ∧ x / d ≤ hi := by
  constructor
  · exact Int.le_ediv_of_mul_le hd hlo
  · exact Int.ediv_le_of_le_mul hd hhi

/-- An eight-sample DCT dot product and its scaled delta fit signed 32-bit arithmetic. -/
theorem dct_delta_bounds (dot k amount : Int)
    (hdot : -1485120 ≤ dot ∧ dot ≤ 1485120)
    (hk : -126 ≤ k ∧ k ≤ 126) (ha : 0 ≤ amount ∧ amount ≤ 15) :
    let product := dot * k
    let delta := product / 65536 * amount / 8
    (-187125120) ≤ product ∧ product ≤ 187125120 ∧ (-5355) ≤ delta ∧ delta ≤ 5355 := by
  have hp := int_mul_bounds dot k 1485120 126 (by decide) (by decide)
    ⟨by omega, by omega⟩ ⟨by omega, by omega⟩
  dsimp
  have hq := ediv_bounds (dot * k) (-2856) 2856 65536 (by decide)
    (by omega) (by omega)
  have hr := int_mul_bounds (dot * k / 65536) amount 2856 15 (by decide) (by decide)
    ⟨by omega, by omega⟩ ⟨by omega, by omega⟩
  have hd := ediv_bounds (dot * k / 65536 * amount) (-5355) 5355 8 (by decide)
    (by omega) (by omega)
  omega

/-- Reaction-diffusion and feed steps stay in bounded signed intermediates before clamp. -/
theorem reaction_diffusion_bounds (a b lap feed : Int)
    (ha : 0 ≤ a ∧ a ≤ 255) (hb : 0 ≤ b ∧ b ≤ 255)
    (hl : -1020 ≤ lap ∧ lap ≤ 1020) (hf : 0 ≤ feed ∧ feed ≤ 15) :
    let reaction := a * b * b / 65536
    let nextA := a + lap / 6 - reaction + (255 - a) * (5 + feed) / 256
    let nextB := b + lap / 12 + reaction - b * (21 + feed) / 256
    (-600) ≤ nextA ∧ nextA ≤ 600 ∧ (-600) ≤ nextB ∧ nextB ≤ 600 := by
  have hab := int_mul_bounds a b 255 255 (by decide) (by decide)
    ⟨by omega, by omega⟩ ⟨by omega, by omega⟩
  have habn : 0 ≤ a * b := Int.mul_nonneg ha.1 hb.1
  have habb := int_mul_bounds (a * b) b 65025 255 (by decide) (by decide)
    ⟨by omega, by omega⟩ ⟨by omega, by omega⟩
  have habbn : 0 ≤ a * b * b := Int.mul_nonneg habn hb.1
  have hreact := ediv_bounds (a * b * b) 0 254 65536 (by decide)
    (by omega) (by omega)
  have hlap6 := ediv_bounds lap (-170) 170 6 (by decide) (by omega) (by omega)
  have hlap12 := ediv_bounds lap (-85) 85 12 (by decide) (by omega) (by omega)
  have hfill := int_mul_bounds (255 - a) (5 + feed) 255 20 (by decide) (by decide)
    ⟨by omega, by omega⟩ ⟨by omega, by omega⟩
  have hfilln : 0 ≤ (255 - a) * (5 + feed) := Int.mul_nonneg (by omega) (by omega)
  have hfillq := ediv_bounds ((255 - a) * (5 + feed)) 0 20 256 (by decide)
    (by omega) (by omega)
  have hdecay := int_mul_bounds b (21 + feed) 255 36 (by decide) (by decide)
    ⟨by omega, by omega⟩ ⟨by omega, by omega⟩
  have hdecayn : 0 ≤ b * (21 + feed) := Int.mul_nonneg hb.1 (by omega)
  have hdecayq := ediv_bounds (b * (21 + feed)) 0 36 256 (by decide)
    (by omega) (by omega)
  dsimp
  omega

/-- Selective-color hue mixing and its divided adjustment stay in bounded intermediates. -/
theorem selective_mix_bounds (a b t : Int)
    (ha : -8 ≤ a ∧ a ≤ 7) (hb : -8 ≤ b ∧ b ≤ 7) (ht : 0 ≤ t ∧ t ≤ 192) :
    let mix := a * (192 - t) + b * t
    (-3072) ≤ mix ∧ mix ≤ 3072 ∧ (-192) ≤ mix / 16 ∧ mix / 16 ≤ 192 := by
  have h1 := int_mul_bounds a (192 - t) 8 192 (by decide) (by decide)
    ⟨by omega, by omega⟩ ⟨by omega, by omega⟩
  have h2 := int_mul_bounds b t 8 192 (by decide) (by decide)
    ⟨by omega, by omega⟩ ⟨by omega, by omega⟩
  have hq := ediv_bounds (a * (192 - t) + b * t) (-192) 192 16 (by decide)
    (by omega) (by omega)
  dsimp
  omega

/-- Selective saturation scales chroma within the Q12 gamut after the hue mix. -/
theorem selective_saturation_bounds (c mix mid : Int)
    (hc : 0 ≤ c ∧ c ≤ 4096) (hm : -128 ≤ mix ∧ mix ≤ 112)
    (hmid : 0 ≤ mid ∧ mid ≤ 4096) :
    let scaled := c * (3072 + mix) / 3072
    let limit := 2 * min mid (4096 - mid)
    let sat := min scaled limit
    0 ≤ sat ∧ sat ≤ 4096 := by
  have hprod := int_mul_bounds c (3072 + mix) 4096 3200 (by decide) (by decide)
    ⟨by omega, by omega⟩ ⟨by omega, by omega⟩
  have hpos : 0 ≤ c * (3072 + mix) := Int.mul_nonneg hc.1 (by omega)
  have hq := ediv_bounds (c * (3072 + mix)) 0 4267 3072 (by decide)
    (by omega) (by omega)
  dsimp
  have hlim : 2 * min mid (4096 - mid) ≤ 4096 := by omega
  have hmin : min (c * (3072 + mix) / 3072) (2 * min mid (4096 - mid)) ≤ 4096 := by omega
  omega

/-- Exact 32-bit BitVec proof that Halation's exponential IIR recurrence
    `acc + ((v - acc) >> shift)` stays strictly in `[0, 65280]` for `shift ∈ {1, 2, 3, 4}`
    with zero wraparound and no clamp required (safe for scalar & NEON i32 vectorization). -/
theorem halation_iir_bv32_no_clamp (acc v : BitVec 32)
    (ha : acc ≤ 65280#32) (hv : v ≤ 65280#32) :
    (acc + BitVec.sshiftRight (v - acc) 1) ≤ 65280#32 ∧
    (acc + BitVec.sshiftRight (v - acc) 2) ≤ 65280#32 ∧
    (acc + BitVec.sshiftRight (v - acc) 3) ≤ 65280#32 ∧
    (acc + BitVec.sshiftRight (v - acc) 4) ≤ 65280#32 := by
  bv_decide

/-- Unsigned halving add in 32-bit BitVec form (inputs fit below `2^16` so `a+v` does not
    wrap): `(a + b) >>> 1 = floor((a+b)/2)`. -/
def halationHadd (a b : BitVec 32) : BitVec 32 := (a + b) >>> 1

/-- Exact BitVec proof that repeated unsigned halving-adds implement the signed floor-decay
    IIR recurrence `a + ((v - a) >> s)` for `s ∈ {1, 2, 3, 4}` with no 16-bit overflow for
    all field values in `[0, 65280]`. -/
theorem halation_hadd_iir_bv (a v : BitVec 32)
    (ha : a ≤ 65280#32) (hv : v ≤ 65280#32) :
    let t1 := halationHadd a v
    let t2 := halationHadd a t1
    let t3 := halationHadd a t2
    let t4 := halationHadd a t3
    (a + BitVec.sshiftRight (v - a) 1) = t1 ∧
    (a + BitVec.sshiftRight (v - a) 2) = t2 ∧
    (a + BitVec.sshiftRight (v - a) 3) = t3 ∧
    (a + BitVec.sshiftRight (v - a) 4) = t4 ∧
    t1 ≤ 65280#32 ∧ t2 ≤ 65280#32 ∧ t3 ≤ 65280#32 ∧ t4 ≤ 65280#32 := by
  dsimp [halationHadd]
  bv_decide

/-- Exact BitVec proof that the 720-wide horizontal expansion weights `(3a+b)>>2` and
    `(a+3b)>>2` are produced by two unsigned halving-adds with shared first sum. -/
theorem halation_hadd_expand_bv (a b : BitVec 32)
    (ha : a ≤ 65280#32) (hb : b ≤ 65280#32) :
    let t := halationHadd a b
    ((3#32 * a + b) >>> 2) = halationHadd a t ∧
    ((a + 3#32 * b) >>> 2) = halationHadd b t := by
  dsimp [halationHadd]
  bv_decide

/-- The vectorized 720×480 field copy moves `675 × 4 × 8 = 21,600` `u16` cells. -/
theorem halation_copy_cells : 675 * 4 * 8 = 21600 := by decide

/-- Exact BitVec proof that `screen_blend_u8` is bounded in `[dst, 255]` with zero overflow
    and preserves `dst` identically when `halo = 0`. -/
theorem halation_screen_blend_bv_bounds (dst halo : BitVec 8) :
    let d := dst.zeroExtend 32
    let h := halo.zeroExtend 32
    let out := d + (((255#32 - d) * h + 128#32) >>> 8)
    d ≤ out ∧ out ≤ 255#32 := by
  bv_decide

theorem halation_screen_blend_zero (dst : BitVec 8) :
    let d := dst.zeroExtend 32
    d + (((255#32 - d) * 0#32 + 128#32) >>> 8) = d := by
  bv_decide

/-- Exact BitVec proof that `glitch_lerp_u8` stays in `[0, 255]` with exact endpoints `w=0` and `w=256`. -/
theorem glitch_lerp_u8_bv_bounds (a b : BitVec 8) (w : BitVec 16) (hw : w ≤ 256#16) :
    let a32 := a.zeroExtend 32
    let b32 := b.zeroExtend 32
    let w32 := w.zeroExtend 32
    let out := (a32 * (256#32 - w32) + b32 * w32 + 128#32) >>> 8
    out ≤ 255#32 := by
  bv_decide

theorem glitch_lerp_u8_endpoints (a b : BitVec 8) :
    let a32 := a.zeroExtend 32
    let b32 := b.zeroExtend 32
    ((a32 * 256#32 + b32 * 0#32 + 128#32) >>> 8) = a32 ∧
    ((a32 * 0#32 + b32 * 256#32 + 128#32) >>> 8) = b32 := by
  bv_decide

/-- Exact BitVec proof that the NEON Cine800T 4x4 cell aggregation identity
    `((3 * ((sum8*256) >> 4) + peak8*256) >> 2) = 12*sum8 + 64*peak8` holds for
    every valid 16-pixel sum (`<= 4064`) and peak (`<= 254`) without overflow. -/
theorem halation_cell_weight_bv (sum8 peak : BitVec 16)
    (hs : sum8 ≤ 4064#16) (hp : peak ≤ 254#16) :
    let s32 := sum8.zeroExtend 32
    let p32 := peak.zeroExtend 32
    ((3#32 * ((s32 <<< 8) >>> 4) + (p32 <<< 8)) >>> 2) =
      12#32 * s32 + 64#32 * p32 := by
  bv_decide

/-- Exhaustive BitVec proof of the Cine800T (`threshold = 200`, `D = 55`) exact
    reciprocal-multiply normalization used by the NEON field extractor:
    `floor(x * 1187 / 256) = floor(x * 255 / 55)` for every `x in 0..=55`. -/
theorem halation_cine800t_norm_bv (x : BitVec 16) (hx : x ≤ 55#16) :
    ((x * 1187#16) >>> 8) = ((x * 255#16) / 55#16) := by
  bv_decide

/-- Exact BitVec proof that the NEON `vqdmulh.s16` chroma-bias multiply
    `((2 * v * 12288) >>> 16)` equals `floor(3v/8)` for every `v in 0..=255`. -/
theorem halation_vqdmulh_bias_bv (v : BitVec 32) (hv : v ≤ 255#32) :
    (((v * 12288#32) <<< 1) >>> 16) = ((v * 3#32) >>> 3) := by
  bv_decide

/-- Exact BitVec proof that the NEON `vqdmulh.s16` attenuation path with
    `atten << 7` equals the ordered `(du_raw * atten) >> 8` for every signed
    8-bit `du_raw` and unsigned 8-bit attenuation. -/
theorem halation_vqdmulh_atten_bv (d8 a8 : BitVec 8) :
    let d : BitVec 32 := BitVec.signExtend 32 d8
    let a : BitVec 32 := a8.zeroExtend 32
    BitVec.sshiftRight ((d * (a <<< 7)) <<< 1) 16 =
      BitVec.sshiftRight (d * a) 8 := by
  bv_decide

/-- The no-clamp direct color path is exact whenever `max_h_in + max_h_out ≤ 255`
    and every tint multiplier is at most 256: each channel interpolant fits unsigned
    16-bit and the signed `du`/`dv` combinations stay inside `i16`. -/
theorem halation_direct_color_bounds (hr hg hb : Int)
    (hr0 : 0 ≤ hr) (hrb : hr ≤ 255)
    (hg0 : 0 ≤ hg) (hgb : hg ≤ 255)
    (hb0 : 0 ≤ hb) (hbb : hb ≤ 255) :
    77 * hr + 150 * hg + 29 * hb ≤ 65280 ∧
    77 * hr + 150 * hg + 29 * hb ≥ 0 ∧
    -43 * hr - 85 * hg + 128 * hb ≤ 32640 ∧
    -43 * hr - 85 * hg + 128 * hb ≥ -32640 ∧
    128 * hr - 107 * hg - 21 * hb ≤ 32640 ∧
    128 * hr - 107 * hg - 21 * hb ≥ -32640 := by
  omega

/-- For any nonnegative field pair with `hi + ho ≤ 255` and tint ≤ 256, the
    direct channel interpolants stay ≤ 255 (matching the LUT clamp). -/
theorem halation_direct_interp_bounds (hi ho tinr tr : Nat)
    (hsum : hi + ho ≤ 255) (htin : tinr ≤ 256) (htr : tr ≤ 256) :
    (hi * tinr + ho * tr) / 256 ≤ 255 := by
  have h1 : hi * tinr ≤ hi * 256 := Nat.mul_le_mul_left hi htin
  have h2 : ho * tr ≤ ho * 256 := Nat.mul_le_mul_left ho htr
  have h3 : hi * 256 + ho * 256 = (hi + ho) * 256 := by
    rw [Nat.add_mul]
  have h4 : (hi + ho) * 256 ≤ 255 * 256 := Nat.mul_le_mul_right 256 hsum
  have hnum : hi * tinr + ho * tr ≤ 255 * 256 := by omega
  exact (Nat.div_le_iff_le_mul (by decide : 0 < 256)).mpr (by omega)

end Gm1Formal.Effects
