import Std.Tactic.BVDecide

namespace Gm1Formal.Runtime

/-- Last legal pixel pair in a packed 4:2:2 row, including the final chroma byte. -/
theorem yuyv_pair (rowStart stride frameBytes x : Nat)
    (hrow : rowStart + stride ≤ frameBytes) (hx : 2*x + 4 ≤ stride)
    (hsize : frameBytes ≤ 134217728) :
    rowStart + 2*x + 3 < frameBytes ∧ rowStart + 2*x + 4 < 2^32 := by omega

theorem frame_size (w h : Nat) (hw : w ≤ 8192) (hh : h ≤ 8192) :
    w * h * 2 ≤ 134217728 := by
  exact Nat.mul_le_mul_right 2 (Nat.mul_le_mul hw hh)

theorem pair_loop (n k : Nat) (h : 4*k < n / 4 * 4) :
    4*k + 3 < n ∧ 4*(k+1) ≤ n / 4 * 4 := by omega

/-- Padding is needed because each load reads eight bytes of a six-byte triple. -/
theorem vertex_load (base off : Nat) (hb : base + 1123 ≤ 35936)
    (ho : off ≤ 6738) :
    base * 6 + off + 8 ≤ 35938 * 6 ∧ base * 6 + off + 8 < 2^32 := by omega

theorem vector_padding_required : 35936 * 6 + 8 > 35937 * 6 := by decide

theorem arena_allocation (addr old count capacity : Nat)
    (fit : old + (addr + old) % 2 + 6 * count ≤ capacity)
    (size : capacity ≤ 1048576) :
    let start := old + (addr + old) % 2
    old ≤ start ∧ (addr + start) % 2 = 0 ∧ start + 6 * count ≤ capacity ∧
    start + 6 * count < 2^32 := by dsimp; omega

theorem separate_buffers (a n b m i j : Nat)
    (disjoint : a + n ≤ b ∨ b + m ≤ a) (hi : i < n) (hj : j < m) :
    a + i ≠ b + j := by omega

theorem cache_line_cover (addr len i : Nat) (hi : i < len) :
    let line := (addr + i) / 32 * 32
    addr / 32 * 32 ≤ line ∧ line < addr + len ∧
    line ≤ addr + i ∧ addr + i < line + 32 := by dsimp; omega

theorem cache_unroll (cur finish : Nat)
    (guard : cur < finish - 96) (room : cur ≤ 4294967295 - 128) :
    cur + 96 < finish ∧ cur + 128 < 2^32 ∧
    ∀ line : Nat, line % 32 = 0 → cur % 32 = 0 → cur ≤ line → line < cur + 128 →
      line = cur ∨ line = cur + 32 ∨ line = cur + 64 ∨ line = cur + 96 := by
  refine ⟨by omega, by omega, ?_⟩
  intro line aligned base low high
  omega

/-- Atomic compare_exchange(false,true) at its linearization point. -/
def acquire (held : Bool) : Bool × Bool := (true, !held)
theorem exclusive_acquire (held : Bool) :
    (acquire (acquire held).1).2 = false ∧ (acquire held).2 = !held := by
  cases held <;> decide

inductive SaveStep where
  | beginTxn | append | stageBase | stageConfig | stageTools | commit | abort

structure Transaction where
  published : Nat
  pending : Nat
  cube : Bool
  base : Bool
  config : Bool
  tools : Bool

def step (s : Transaction) (op : SaveStep) (ok : Bool) : Transaction :=
  if !ok then {s with cube := false, base := false, config := false, tools := false} else
  match op with
  | .beginTxn | .abort =>
      {s with cube := false, base := false, config := false, tools := false}
  | .append => {s with cube := true}
  | .stageBase => {s with base := s.cube}
  | .stageConfig => {s with config := s.base}
  | .stageTools => {s with tools := s.config}
  | .commit =>
      if s.cube && s.base && s.config && s.tools then
        {s with published := s.pending}
      else s

/-- Assumes the external driver keeps unpublished files private and commit atomic. -/
theorem failure_keeps_previous (s : Transaction) (op : SaveStep) :
    (step s op false).published = s.published := by rfl

theorem publish_requires_all (s : Transaction) (op : SaveStep) (ok : Bool)
    (changed : (step s op ok).published ≠ s.published) :
    op = .commit ∧ ok = true ∧ s.cube = true ∧ s.base = true ∧
      s.config = true ∧ s.tools = true := by
  cases ok <;> cases op <;> simp [step] at *
  split at changed <;> simp_all

/-- Canonical 32-bit byte-address model: values at or above 2^32 wrap. -/
def addr32 (n : Nat) : Nat := n % 2^32

theorem no_wrap_u32 (n : Nat) (h : n < 2^32) : addr32 n = n := by
  exact Nat.mod_eq_of_lt h

/-- The packed YUYV pair bound survives 32-bit address addition without wrapping. -/
theorem yuyv_pair_u32 (rowStart stride frameBytes x : Nat)
    (hrow : rowStart + stride ≤ frameBytes) (hx : 2*x + 4 ≤ stride)
    (hsize : frameBytes ≤ 134217728) :
    rowStart + 2*x + 3 < 2^32 ∧
    addr32 (rowStart + 2*x + 3) = rowStart + 2*x + 3 ∧
    addr32 (rowStart + 2*x + 4) = rowStart + 2*x + 4 := by
  have h := yuyv_pair rowStart stride frameBytes x hrow hx hsize
  refine ⟨by omega, no_wrap_u32 _ (by omega), no_wrap_u32 _ (by omega)⟩

/-- A descriptor frame span fits the 32-bit address space after multiplication. -/
theorem frame_size_u32 (w h : Nat) (hw : w ≤ 8192) (hh : h ≤ 8192) :
    addr32 (w * h * 2) = w * h * 2 ∧ w * h * 2 < 2^32 := by
  have h := frame_size w h hw hh
  exact ⟨no_wrap_u32 _ (by omega), by omega⟩

/-- Disjoint buffers remain disjoint and wrap-free at their indexed byte addresses. -/
theorem separate_buffers_u32 (a n b m i j : Nat)
    (disjoint : a + n ≤ b ∨ b + m ≤ a)
    (fitsA : a + n < 2^32) (fitsB : b + m < 2^32)
    (hi : i < n) (hj : j < m) :
    a + i ≠ b + j ∧ addr32 (a + i) = a + i ∧ addr32 (b + j) = b + j := by
  have h := separate_buffers a n b m i j disjoint hi hj
  exact ⟨h, no_wrap_u32 _ (by omega), no_wrap_u32 _ (by omega)⟩

/-- Arena allocation arithmetic cannot wrap a 32-bit pointer or overrun its capacity. -/
theorem arena_allocation_u32 (addr old count capacity : Nat)
    (fit : old + (addr + old) % 2 + 6 * count ≤ capacity)
    (size : capacity ≤ 1048576) :
    let start := old + (addr + old) % 2
    addr32 start = start ∧ addr32 (start + 6 * count) = start + 6 * count ∧
      start + 6 * count < 2^32 := by
  have h := arena_allocation addr old count capacity fit size
  dsimp [addr32] at h ⊢
  refine ⟨no_wrap_u32 _ (by omega), no_wrap_u32 _ h.2.2.2, h.2.2.2⟩

/-- The version 2 look digest binds configuration grade bytes and Studio grade
    bytes only. Mutable roll state is deliberately outside the bound fields. -/
def lookDigest (configGrade toolsGrade roll : Nat) : Nat :=
  configGrade * 65536 + toolsGrade + 0 * roll

theorem mutable_roll_not_bound (configGrade toolsGrade rollA rollB : Nat) :
    lookDigest configGrade toolsGrade rollA = lookDigest configGrade toolsGrade rollB := by simp [lookDigest]

/-- Mount-time policy. Version 2 requires all four staged artifacts plus a
    matching bound digest; version 1 keeps the legacy config-only binding. -/
structure DiskState where
  cube : Bool
  base : Bool
  config : Bool
  tools : Bool
  digestOk : Bool
  version : Nat
  saved : Nat

def accepts (disk : DiskState) : Bool :=
  if disk.version = 2 then
    disk.cube && disk.base && disk.config && disk.tools && disk.digestOk
  else if disk.version = 1 then
    disk.cube && disk.base && disk.config
  else false

def restore (current : DiskState) (disk : DiskState) : DiskState :=
  if accepts disk then {current with saved := disk.saved} else current

theorem restore_failure_keeps_runtime (current disk : DiskState)
    (rejected : accepts disk = false) :
    (restore current disk).saved = current.saved := by
  simp [restore, rejected]

theorem restore_requires_complete_save (current disk : DiskState)
    (changed : (restore current disk).saved ≠ current.saved) :
    accepts disk = true := by
  unfold restore at changed
  by_cases ok : accepts disk = true
  · exact ok
  · have rejected : accepts disk = false := by cases accepts disk <;> simp_all
    simp [rejected] at changed

theorem bound_restore_requires_all (disk : DiskState) (hversion : disk.version = 2)
    (ok : accepts disk = true) :
    disk.cube = true ∧ disk.base = true ∧ disk.config = true ∧
      disk.tools = true ∧ disk.digestOk = true := by
  simp [accepts, hversion] at ok
  rcases ok with ⟨⟨⟨⟨hc, hb⟩, hcfg⟩, ht⟩, hd⟩
  exact ⟨hc, hb, hcfg, ht, hd⟩

theorem legacy_restore_requires_cube_base_config (disk : DiskState)
    (hversion : disk.version = 1) (ok : accepts disk = true) :
    disk.cube = true ∧ disk.base = true ∧ disk.config = true := by
  simp [accepts, hversion] at ok
  rcases ok with ⟨⟨hc, hb⟩, hcfg⟩
  exact ⟨hc, hb, hcfg⟩

theorem config_slot_bounds (slot : Nat) (h : slot < 5) :
    16 + slot * 80 + 26 + 42 ≤ 508 ∧ 16 + slot * 80 + 26 + 42 ≤ 16 + (slot+1)*80 := by omega

/-- Sequential users of the shared 90 × 60 neural workspace. -/
theorem workspace_bounds (offset size : Nat)
    (kind : size = 90*60*56 ∨ size = 3*4608*2 ∨ size = 180*120*4 ∨
        size = 4096*3 ∨ size = 180*120*3 ∨ size = 4096*9)
    (valid : offset < size) : offset / 4 < 90*60*14 := by omega

/-- A failed staged parse publishes no entries, even after a valid prefix. -/
def publish (prior : List Nat) (parsed : Option (List Nat)) : List Nat :=
  match parsed with
  | some table => if table.length = 35937 then table else prior
  | none => prior

theorem incomplete_import (prior staged : List Nat) (h : staged.length ≠ 35937) :
    publish prior none = prior ∧ publish prior (some staged) = prior := by
  simp [publish,h]

theorem packed_pair_induction (bytes i : Nat) (hi : i < bytes / 4) :
    4*i + 3 < bytes ∧ 4*i + 4 ≤ bytes / 4 * 4 ∧
    (i+1 = bytes / 4 ∨ i+1 < bytes / 4) := by omega

theorem padded_read (r g b off : Nat) (hr : r < 32) (hg : g < 32) (hb : b < 32)
    (ho : off ≤ 6738) :
    let base := r + 33*g + 1089*b
    base * 6 + off + 8 ≤ 35938 * 6 := by
  dsimp
  omega

/-- Padded eight-byte vertex loads stay inside the table and below the 32-bit limit. -/
theorem padded_read_u32 (r g b off : Nat) (hr : r < 32) (hg : g < 32) (hb : b < 32)
    (ho : off ≤ 6738) :
    let base := r + 33*g + 1089*b
    base * 6 + off + 8 ≤ 35938 * 6 ∧
      addr32 (base * 6 + off + 8) = base * 6 + off + 8 := by
  have h := padded_read r g b off hr hg hb ho
  have hlim : 35938 * 6 < 2^32 := by decide
  exact ⟨h, no_wrap_u32 _ (by omega)⟩


theorem roll_commit (shot : BitVec 16) (capture active applied : Bool) :
    let next := if capture && active && applied then shot + 1 else shot
    (next ≠ shot ↔ capture = true ∧ active = true ∧ applied = true) := by bv_decide

def ready (old current : Nat × Nat × Nat × Nat) : Bool :=
  current.2.2.2 != 0 && old == current

theorem history_reset (old current : Nat × Nat × Nat × Nat)
    (changed : old ≠ current ∨ current.2.2.2 = 0) : ready old current = false := by
  rcases changed with h | h <;> simp [ready, h]

theorem signed_route (source depth : Int) (s : -128 ≤ source ∧ source ≤ 127)
    (d : -7 ≤ depth ∧ depth ≤ 8) :
    -1024 ≤ source*depth ∧ source*depth ≤ 1024 := by
  have cases : depth = -7 ∨ depth = -6 ∨ depth = -5 ∨ depth = -4 ∨ depth = -3 ∨
    depth = -2 ∨ depth = -1 ∨ depth = 0 ∨ depth = 1 ∨ depth = 2 ∨ depth = 3 ∨
    depth = 4 ∨ depth = 5 ∨ depth = 6 ∨ depth = 7 ∨ depth = 8 := by omega
  rcases cases with h|h|h|h|h|h|h|h|h|h|h|h|h|h|h|h <;> rw [h] <;> omega

/-- Both resize directions address an entire chroma pair (or RGB pixel)
    by scaling its unit coordinate, never individual YUYV bytes. -/
theorem preview_axis (i src dst : Nat) (hi : i < src) (hd : 0 < dst) :
    i * dst / src < dst := by
  apply (Nat.div_lt_iff_lt_mul (Nat.zero_lt_of_lt hi)).mpr
  rw [Nat.mul_comm dst src]
  exact Nat.mul_lt_mul_of_pos_right hi hd

theorem preview_unit (x y cols rows bytes : Nat) (hx : x < cols) (hy : y < rows) :
    (y * cols + x) * bytes + bytes ≤ cols * rows * bytes := by
  rw [← Nat.succ_mul, Nat.mul_comm cols rows]
  apply Nat.mul_le_mul_right
  have bound := Nat.mul_le_mul_right cols hy
  rw [Nat.succ_mul] at bound
  omega

/-- The four delay lines always read an existing prior entry when ready. -/
theorem delay_index (count delay : Nat) (ready : 0 < count)
    (tap : 1 ≤ delay ∧ delay ≤ 4) :
    count - min delay count < count ∧
    (count - min delay count) % 4 < 4 := by omega

/-- Both the thumbnail row and final RGB sample fit the 36-shot sheet. -/
theorem contact_sheet (frame i : Nat) (limit : frame < 36) (pixel : i < 128) :
    3 * (frame * 128 + i) + 2 < 13824 := by omega

/-- A permitted exposure leaves a count representable by the two stored nibbles. -/
theorem limited_shutter (used limit : Nat) (ready : used < limit) (capacity : limit ≤ 36) :
    used + 1 ≤ limit ∧ (used + 1) / 16 < 16 ∧
    (used + 1) % 16 + 16 * ((used + 1) / 16) = used + 1 := by omega

/-- 90 bytes per Studio bank, including the high nibble of setting 179. -/
theorem studio_sector (slot setting : Nat) (s : slot < 5) (i : setting < 180) :
    8 + slot * 90 + setting / 2 < 508 := by omega

end Gm1Formal.Runtime
