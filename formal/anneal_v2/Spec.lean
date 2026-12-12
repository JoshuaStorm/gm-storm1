module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def loadLutWordIdentity : String := "rust-path-v1::load_lut_word_u32"

/-- Caller precondition for `unsafe fn load_lut_word_u32(p: *const u32) -> u32`:
    `p` must point to a live, in-bounds (4 bytes), 4-byte aligned (`2^2`),
    fully initialized allocation in caller memory. -/
def loadLutWordSafety (q : Query) : Prop :=
  match q.args with
  | [.ptr pv] =>
    match pv.allocId with
    | none => False
    | some aid =>
      ∃ a : Allocation,
        findAllocation aid q.callerMem.allocations = some a ∧
        a.live = true ∧
        isInBounds a pv.offsetBytes.toNat 4 = true ∧
        isAligned a pv.offsetBytes.toNat 2 = true ∧
        isSliceAllInit ((a.bytes.drop pv.offsetBytes.toNat).take 4) = true
  | _ => False

def safetyPre (identity : String) (q : Query) : Prop :=
  if identity = loadLutWordIdentity then loadLutWordSafety q else False

/-- Functional postcondition: under `loadLutWordSafety`, `load_lut_word_u32`
    terminates cleanly without UB, returns the exact little-endian `u32` at `p`,
    and leaves `q.callerMem` completely unmodified. -/
def loadLutWordPost (p : Program) : Prop :=
  match Trusted.MirSemantics.getElem? p.bodies 0 with
  | none => False
  | some body =>
    ∀ (q : Query),
      ValidEntryArgsV2 body q →
      loadLutWordSafety q →
      match q.args with
      | [.ptr pv] =>
        match pv.allocId with
        | none => False
        | some aid =>
          ∃ v : Val,
            loadIndirectV2 (entryMemoryWithCaller q.callerMem) (.int .i32 false)
              ⟨aid, pv.offsetBytes.toNat⟩ = .ok (some v) ∧
            BehaviorV2 (entryProgForBody p 0) q
              (TerminalOut.returned ⟨v, q.callerMem⟩)
      | _ => False

def specs : SpecsV2 := ⟨safetyPre, loadLutWordPost⟩

end Spec

end
