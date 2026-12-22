import Std.Tactic.BVDecide

/-!
# 32-bit Machine Memory-Safety Contracts (`Gm1Formal.MemoryContracts`)

Bit-vector (`BitVec 32`) proofs complementing `Gm1Formal.Runtime`'s `Nat` lemmas by modeling
exact 32-bit ARMv7-A unsigned machine arithmetic, alignment masks, checked overflow bounds, and
SIMD row/stride boundaries:

1. **`LutArena::alloc_rgb_q12` (`crates/gm1-lut/src/lib.rs`):**
   - `align_offset(2)` (`addr & 1`) unconditionally yields a 2-byte aligned `[u16; 3]` pointer
     for both even and odd base addresses.
   - Checked 32-bit `start = offset + pad`, `bytes = count * 6`, `finish = start + bytes <= buf_len`
     is wrap-free, exact (`finish - start = bytes`), and strictly disjoint across consecutive
     allocations.
   - Four `33^3` working LUTs fit in the `1 MiB` static arena even with odd base alignment, while
     a fifth always exhausts it.
2. **ARMv7 NEON `apply_mode_b_yuyv` loop (`crates/gm1-lut/src/pipeline.rs`):**
   - `pairs = len & !3` is 4-byte aligned, `<= len`, and leaves `< 4` trailing bytes.
   - Every 4-byte pair `[off, off + 4)` with `off < pairs` and `off & 3 = 0` is wrap-free and
     strictly within `[0, len)`.
   - Every 8-byte `vld1.16` LUT vertex load at `[idx * 6, idx * 6 + 8)` (`idx <= 35_936`) stays
     within `lut_len * 6` bytes when `lut_len >= 35_938`, while `35_937` is strictly too short.
3. **ARMv7 NEON `peaking::sobel8` row bounds (`crates/gm1-firmware/src/peaking.rs`):**
   - For all `4 <= w <= 720`, `groups = (w / 8).saturating_sub(1)` keeps all `vld2.8` reads
     within `2 * w` bytes, all `vst1.32` stores inside interior `[1, w - 1)`, and `groups <= 89`.
-/

namespace Gm1Formal.MemoryContracts

/-- `align_offset(2)` for a 32-bit byte pointer `addr` is `addr & 1` (0 if even, 1 if odd). -/
def alignPad2 (addr : BitVec 32) : BitVec 32 := addr &&& 1#32

theorem arena_alloc_aligned (base offset : BitVec 32) :
    let addr := base + offset
    let pad := alignPad2 addr
    ((addr + pad) &&& 1#32) = 0#32 := by
  unfold alignPad2
  bv_decide

theorem arena_alloc_single_bounds
    (offset pad count buf_len : BitVec 32)
    (h_pad : pad ≤ 1#32)
    (h_buf : buf_len ≤ 16777216#32)
    (h_off : offset ≤ buf_len)
    (h_cnt : count ≤ 2796202#32)
    (h_end : offset + pad + count * 6#32 ≤ buf_len) :
    offset ≤ offset + pad ∧
    offset + pad ≤ offset + pad + count * 6#32 ∧
    offset + pad + count * 6#32 ≤ buf_len ∧
    (offset + pad + count * 6#32) - (offset + pad) = count * 6#32 := by
  bv_decide

theorem arena_alloc_consecutive_disjoint
    (end1 pad2 bytes2 buf_len : BitVec 32)
    (h_pad2 : pad2 ≤ 1#32)
    (h_buf : buf_len ≤ 16777216#32)
    (h_end1 : end1 ≤ buf_len)
    (h_bytes2 : bytes2 ≤ buf_len)
    (h_end2 : end1 + pad2 + bytes2 ≤ buf_len) :
    end1 ≤ end1 + pad2 ∧
    end1 + pad2 ≤ end1 + pad2 + bytes2 ∧
    end1 + pad2 + bytes2 ≤ buf_len := by
  bv_decide

theorem arena_1mib_fits_four_working_luts_not_five (base_odd : BitVec 32)
    (h_odd : base_odd ≤ 1#32) :
    base_odd + (35937#32 * 6#32) * 4#32 ≤ 1048576#32 ∧
    1048576#32 < (35937#32 * 6#32) * 5#32 := by
  bv_decide

theorem yuyv_pairs_aligned_and_bounded (len : BitVec 32) :
    (len &&& ~~~3#32) ≤ len ∧
    ((len &&& ~~~3#32) &&& 3#32) = 0#32 ∧
    (len - (len &&& ~~~3#32)) < 4#32 := by
  bv_decide

theorem yuyv_pair_access_in_bounds (len off : BitVec 32)
    (h_off_lt : off < (len &&& ~~~3#32))
    (h_off_align : (off &&& 3#32) = 0#32) :
    off < off + 4#32 ∧
    off + 4#32 ≤ (len &&& ~~~3#32) ∧
    off + 4#32 ≤ len := by
  bv_decide

theorem lut33_vld1_8byte_in_bounds (idx lut_len : BitVec 32)
    (h_idx : idx ≤ 35936#32)
    (h_lut_min : 35938#32 ≤ lut_len)
    (h_lut_max : lut_len ≤ 1000000#32) :
    idx * 6#32 + 8#32 ≤ lut_len * 6#32 := by
  bv_decide

theorem lut33_exact_35937_insufficient_for_8byte_vld1 :
    35937#32 * 6#32 < 35936#32 * 6#32 + 8#32 := by
  bv_decide

theorem peaking_sobel8_row_bounds (w : BitVec 32)
    (h_min : 4#32 ≤ w)
    (h_max : w ≤ 720#32) :
    let q := w >>> 3
    let groups := if q = 0#32 then 0#32 else q - 1#32
    groups ≤ 89#32 ∧
    (groups = 0#32 ∨
      (16#32 * (groups + 1#32) ≤ 2#32 * w ∧
       1#32 + 8#32 * groups ≤ w - 1#32)) := by
  bv_decide

end Gm1Formal.MemoryContracts
