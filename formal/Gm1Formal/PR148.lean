import Std.Tactic.BVDecide

namespace Gm1Formal.PR148

/-- Rounded Q12 output using the original upper-only clamp. -/
def pr148OldQ12 (acc : Int) : Int :=
  min ((acc + 2048) >>> 12) 4096

/-- Rounded Q12 output using the PR's explicit lower and upper clamp. -/
def pr148NewQ12 (acc : Int) : Int :=
  let x := (acc + 2048) >>> 12
  if x < 0 then 0 else if x > 4096 then 4096 else x

/-- The factored Q12 accumulation is algebraically identical to the original weighted sum. -/
theorem q12_accumulate_factored_exact
    (c000 v1 v2 c111 w1 w2 w3 : Int) :
    (4096 - w1 - w2 - w3) * c000 + w1 * v1 + w2 * v2 + w3 * c111 =
      c000 * 4096 + w1 * (v1 - c000) + w2 * (v2 - c000) + w3 * (c111 - c000) := by
  rw [Int.sub_mul, Int.sub_mul, Int.sub_mul]
  rw [Int.mul_sub, Int.mul_sub, Int.mul_sub]
  simp only [Int.sub_eq_add_neg]
  ac_rfl

/-- For nonnegative Q12 vertices and valid tetrahedral weights, the PR preserves the
rounded and clamped output exactly. -/
theorem q12_output_factored_exact
    (c000 v1 v2 c111 w1 w2 w3 : Int)
    (hc000 : 0 ≤ c000) (hv1 : 0 ≤ v1) (hv2 : 0 ≤ v2) (hc111 : 0 ≤ c111)
    (hw1 : 0 ≤ w1) (hw2 : 0 ≤ w2) (hw3 : 0 ≤ w3)
    (hsum : w1 + w2 + w3 ≤ 4096) :
    pr148OldQ12 ((4096 - w1 - w2 - w3) * c000 + w1 * v1 + w2 * v2 + w3 * c111) =
      pr148NewQ12 (c000 * 4096 + w1 * (v1 - c000) + w2 * (v2 - c000) + w3 * (c111 - c000)) := by
  let oldAcc := (4096 - w1 - w2 - w3) * c000 + w1 * v1 + w2 * v2 + w3 * c111
  let newAcc := c000 * 4096 + w1 * (v1 - c000) + w2 * (v2 - c000) + w3 * (c111 - c000)
  have hacc : oldAcc = newAcc := q12_accumulate_factored_exact c000 v1 v2 c111 w1 w2 w3
  have hw0 : 0 ≤ 4096 - w1 - w2 - w3 := by omega
  have h0 := Int.mul_nonneg hw0 hc000
  have h1 := Int.mul_nonneg hw1 hv1
  have h2 := Int.mul_nonneg hw2 hv2
  have h3 := Int.mul_nonneg hw3 hc111
  have hold : 0 ≤ oldAcc := by
    dsimp [oldAcc]
    omega
  have hnew : 0 ≤ newAcc := by omega
  calc
    pr148OldQ12 oldAcc = pr148OldQ12 newAcc := by rw [hacc]
    _ = pr148NewQ12 newAcc := by
      unfold pr148OldQ12 pr148NewQ12
      dsimp
      have hrounded : 0 ≤ (newAcc + 2048) >>> 12 :=
        Int.le_shiftRight_of_nonneg (by omega)
      omega

end Gm1Formal.PR148
