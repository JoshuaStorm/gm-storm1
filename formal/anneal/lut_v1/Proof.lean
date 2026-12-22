module
prelude
public import Expected
import Anneal.AiPcc

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.AiPcc Anneal.AiPcc.AutoProve

set_option maxRecDepth 8192
set_option maxHeartbeats 2000000

/-- Discharge all 19 captured acyclic scalar MIR bodies in `verified_kernels.rs`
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
  | 3 =>
      have h : Captured.program.bodies[3] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 4 =>
      have h : Captured.program.bodies[4] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 5 =>
      have h : Captured.program.bodies[5] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 6 =>
      have h : Captured.program.bodies[6] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 7 =>
      have h : Captured.program.bodies[7] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 8 =>
      have h : Captured.program.bodies[8] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 9 =>
      have h : Captured.program.bodies[9] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 10 =>
      have h : Captured.program.bodies[10] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 11 =>
      have h : Captured.program.bodies[11] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 12 =>
      have h : Captured.program.bodies[12] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 13 =>
      have h : Captured.program.bodies[13] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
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
  | 3 =>
      have h : Captured.program.bodies[3] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 4 =>
      have h : Captured.program.bodies[4] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 5 =>
      have h : Captured.program.bodies[5] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 6 =>
      have h : Captured.program.bodies[6] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 7 =>
      have h : Captured.program.bodies[7] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 8 =>
      have h : Captured.program.bodies[8] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 9 =>
      have h : Captured.program.bodies[9] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 10 =>
      have h : Captured.program.bodies[10] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 11 =>
      have h : Captured.program.bodies[11] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 12 =>
      have h : Captured.program.bodies[12] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 13 =>
      have h : Captured.program.bodies[13] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 14 =>
      have h : Captured.program.bodies[14] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 15 =>
      have h : Captured.program.bodies[15] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 16 =>
      have h : Captured.program.bodies[16] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 17 =>
      have h : Captured.program.bodies[17] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | 18 =>
      have h : Captured.program.bodies[18] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl rfl
  | _ + 19 => cases found

end Proof
