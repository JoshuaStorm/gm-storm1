module
prelude
public import Expected
import Anneal.AiPcc

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.AiPcc Anneal.AiPcc.AutoProve

/-- Discharge all 3 captured acyclic scalar MIR bodies (`tet_idx3`, `u8_to_q12_fast`,
    `q12_to_u8_fast`) via `Anneal.AiPcc.AutoProve.bodyVerified_of_autoVerifyAcyclic`. -/
public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, rfl⟩
  intro id body found
  cases id with
  | zero =>
      have h : Captured.program.bodies[0] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | succ id =>
      cases id with
      | zero =>
          have h : Captured.program.bodies[1] = body := Option.some.inj found
          subst body
          exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
      | succ id =>
          cases id with
          | zero =>
              have h : Captured.program.bodies[2] = body := Option.some.inj found
              subst body
              exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
          | succ id =>
              cases found

end Proof
