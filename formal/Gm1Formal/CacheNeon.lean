import Std.Tactic.BVDecide

/-!
# Cache-Clean & NEON Fill Loop Contracts (`Gm1Formal.CacheNeon`)

Exact range/count contracts for the ARMv7-A CP15 `DCCMVAC` cache-clean loop and the
`fill_u32_neon` 16/8-u32 block stores in `crates/gm1-firmware/src/lib.rs`.
-/

namespace Gm1Formal.CacheNeon

/-- The 16-u32 NEON store loop consumes exactly `count / 16` blocks with zero overrun and
    leaves the scalar remainder `< 16`. -/
theorem fill_u32_neon_blocks_exact (count : Nat) :
    let blocks := count / 16
    let rem := count % 16
    blocks * 16 + rem = count ∧ rem < 16 := by
  have h := Nat.div_add_mod count 16
  omega

/-- After the optional 8-u32 block, the scalar tail is strictly below 8. -/
theorem fill_u32_neon_tail_below_8 (count : Nat) (h : 8 ≤ count % 16) :
    count % 16 - 8 < 8 := by
  omega

/-- Cache-line aligned start is never past the requested address (32-byte lines). -/
theorem clean_dcache_range_align_down (addr : BitVec 32) :
    (addr &&& ~~~31#32) ≤ addr := by
  bv_decide

/-- The inclusive end alignment covers the requested last byte without wrapping. -/
theorem clean_dcache_range_end_covers (addr len : BitVec 32)
    (h_len : len ≤ 1048576#32) (h_fit : addr + len + 31#32 ≥ addr) :
    let endAddr := (addr + len + 31#32) &&& ~~~31#32
    addr ≤ addr + len ∧ addr + len ≤ endAddr := by
  bv_decide

/-- Every non-wrapping 32-byte line advance preserves alignment. -/
theorem clean_dcache_range_line_step (cur : BitVec 32)
    (h_align : (cur &&& 31#32) = 0#32) (h_no_wrap : cur ≤ 4294967263#32) :
    (cur + 32#32) > cur ∧ ((cur + 32#32) &&& 31#32) = 0#32 := by
  bv_decide

/-- Masking the cache-clean start to a 32-byte line always yields an aligned address. -/
theorem clean_dcache_range_align_mask (addr : BitVec 32) :
    ((addr &&& ~~~31#32) &&& 31#32) = 0#32 := by
  bv_decide

end Gm1Formal.CacheNeon
