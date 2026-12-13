module
prelude
public import Expected
import Anneal.AiPcc

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.AiPcc Anneal.AiPcc.AutoProve

set_option maxRecDepth 8192
set_option maxHeartbeats 1000000

/-- Discharge all 3 captured acyclic scalar glitch MIR bodies in `verified_kernels.rs`
    via `Anneal.AiPcc.AutoProve.bodyVerified_of_autoVerifyAcyclic`. -/
public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, rfl⟩
  intro id body found
  match id with
  | 0 =>
      have h : Captured.program.bodies[0] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 1 =>
      have h : Captured.program.bodies[1] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 2 =>
      have h : Captured.program.bodies[2] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | _ + 3 => cases found

end Proof
