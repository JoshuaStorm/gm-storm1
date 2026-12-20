import Std.Tactic.BVDecide

namespace Gm1Formal.Peaking

-- One lane after VLD2 discards chroma and VEXT aligns the three columns.
-- VSUBL.U8 widens both bytes before subtraction.
private def diff (a b : BitVec 8) : BitVec 16 := a.zeroExtend 16 - b.zeroExtend 16

private theorem widenDiff (a b : BitVec 8) :
    (diff a b).signExtend 32 = a.zeroExtend 32 - b.zeroExtend 32 := by
  unfold diff
  bv_decide

private theorem small (a b : BitVec 8) :
    (diff a b).signExtend 32 = ((diff a b).signExtend 9).signExtend 32 := by
  unfold diff
  bv_decide

private theorem widenSum (a b c : BitVec 16)
    (ha : a.signExtend 32 = (a.signExtend 9).signExtend 32)
    (hb : b.signExtend 32 = (b.signExtend 9).signExtend 32)
    (hc : c.signExtend 32 = (c.signExtend 9).signExtend 32) :
    (a + b + (c <<< 1)).signExtend 32 =
      a.signExtend 32 + b.signExtend 32 + (c.signExtend 32 + c.signExtend 32) := by
  bv_decide

private theorem flipDiff (a b : BitVec 8) : -diff a b = diff b a := by
  unfold diff
  bv_decide

theorem horizontal (tl tr ml mr bl br : BitVec 8) :
    (diff br tl + diff tr bl + (diff mr ml <<< 1)).signExtend 32 =
      (tr.zeroExtend 32 + (mr.zeroExtend 32 + mr.zeroExtend 32) + br.zeroExtend 32) -
      (tl.zeroExtend 32 + (ml.zeroExtend 32 + ml.zeroExtend 32) + bl.zeroExtend 32) := by
  rw [widenSum _ _ _ (small ..) (small ..) (small ..), widenDiff, widenDiff, widenDiff]
  grind

theorem vertical (tl tc tr bl bc br : BitVec 8) :
    (diff br tl - diff tr bl + (diff bc tc <<< 1)).signExtend 32 =
      (bl.zeroExtend 32 + (bc.zeroExtend 32 + bc.zeroExtend 32) + br.zeroExtend 32) -
      (tl.zeroExtend 32 + (tc.zeroExtend 32 + tc.zeroExtend 32) + tr.zeroExtend 32) := by
  rw [BitVec.sub_eq_add_neg, flipDiff]
  rw [widenSum _ _ _ (small ..) (small ..) (small ..), widenDiff, widenDiff, widenDiff]
  grind

private def magnitude {n : Nat} (x : BitVec n) := if x.msb then -x else x

-- Each component is the difference of two sums bounded by 4 * 255.
theorem threshold (x y : BitVec 16)
    (hx : magnitude x ≤ 1020#16) (hy : magnitude y ≤ 1020#16) :
    (165#16 < magnitude x + magnitude y) ↔
      (165#32 < magnitude (x.signExtend 32) + magnitude (y.signExtend 32)) := by
  unfold magnitude at *
  bv_decide

-- VCGT masks, widened with VMOVL.S16, select the color without changing
-- unmarked overlay pixels. At most 89 groups contribute to any lane per row.
theorem selectAndCount (hit : Bool) (pixel color : BitVec 32) (count : BitVec 16)
    (h : count < 89#16) :
    let mask : BitVec 16 := if hit then 65535#16 else 0#16
    let m := mask.signExtend 32
    ((m &&& color) ||| ((~~~m) &&& pixel)) = (if hit then color else pixel) ∧
      (count - mask).zeroExtend 32 = count.zeroExtend 32 + (if hit then 1#32 else 0#32) := by
  bv_decide

end Gm1Formal.Peaking
