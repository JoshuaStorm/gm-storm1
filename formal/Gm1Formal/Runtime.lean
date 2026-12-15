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
  | beginTxn | append | stageBase | stageConfig | commit | abort

structure Transaction where
  published : Nat
  pending : Nat
  cube : Bool
  base : Bool
  config : Bool

def step (s : Transaction) (op : SaveStep) (ok : Bool) : Transaction :=
  if !ok then {s with cube := false, base := false, config := false} else
  match op with
  | .beginTxn | .abort => {s with cube := false, base := false, config := false}
  | .append => {s with cube := true}
  | .stageBase => {s with base := s.cube}
  | .stageConfig => {s with config := s.base}
  | .commit => if s.cube && s.base && s.config then {s with published := s.pending} else s

/-- Assumes the external driver keeps unpublished files private and commit atomic. -/
theorem failure_keeps_previous (s : Transaction) (op : SaveStep) :
    (step s op false).published = s.published := by rfl

theorem publish_requires_all (s : Transaction) (op : SaveStep) (ok : Bool)
    (changed : (step s op ok).published ≠ s.published) :
    op = .commit ∧ ok = true ∧ s.cube = true ∧ s.base = true ∧ s.config = true := by
  cases ok <;> cases op <;> simp [step] at *
  split at changed <;> simp_all

theorem config_slot_bounds (slot : Nat) (h : slot < 5) :
    16 + slot * 80 + 26 + 42 ≤ 508 ∧ 16 + slot * 80 + 26 + 42 ≤ 16 + (slot+1)*80 := by omega

/-- Sequential users of the shared 90 × 60 neural workspace. -/
theorem workspace_bounds (offset size : Nat)
    (kind : size = 90*60*56 ∨ size = 3*4608*2 ∨ size = 180*120*4 ∨
        size = 4096*3 ∨ size = 180*120*3 ∨ size = 4096*9)
    (valid : offset < size) : offset / 4 < 90*60*14 := by omega

end Gm1Formal.Runtime
