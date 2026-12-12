module
prelude
public import Expected
import Anneal.AiPcc

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.AiPcc Anneal.AiPcc.AutoProve

set_option maxRecDepth 8192
set_option maxHeartbeats 800000

private theorem body_0_ok (body : MirBody) (h : Captured.program.bodies[0]? = some body) :
    BodyVerified Captured.program 0 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[0] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_1_ok (body : MirBody) (h : Captured.program.bodies[1]? = some body) :
    BodyVerified Captured.program 1 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[1] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_2_ok (body : MirBody) (h : Captured.program.bodies[2]? = some body) :
    BodyVerified Captured.program 2 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[2] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_3_ok (body : MirBody) (h : Captured.program.bodies[3]? = some body) :
    BodyVerified Captured.program 3 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[3] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_4_ok (body : MirBody) (h : Captured.program.bodies[4]? = some body) :
    BodyVerified Captured.program 4 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[4] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_5_ok (body : MirBody) (h : Captured.program.bodies[5]? = some body) :
    BodyVerified Captured.program 5 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[5] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_6_ok (body : MirBody) (h : Captured.program.bodies[6]? = some body) :
    BodyVerified Captured.program 6 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[6] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_7_ok (body : MirBody) (h : Captured.program.bodies[7]? = some body) :
    BodyVerified Captured.program 7 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[7] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_8_ok (body : MirBody) (h : Captured.program.bodies[8]? = some body) :
    BodyVerified Captured.program 8 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[8] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_9_ok (body : MirBody) (h : Captured.program.bodies[9]? = some body) :
    BodyVerified Captured.program 9 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[9] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_10_ok (body : MirBody) (h : Captured.program.bodies[10]? = some body) :
    BodyVerified Captured.program 10 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[10] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_11_ok (body : MirBody) (h : Captured.program.bodies[11]? = some body) :
    BodyVerified Captured.program 11 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[11] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_12_ok (body : MirBody) (h : Captured.program.bodies[12]? = some body) :
    BodyVerified Captured.program 12 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[12] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

private theorem body_13_ok (body : MirBody) (h : Captured.program.bodies[13]? = some body) :
    BodyVerified Captured.program 13 body (Spec.specs.safety body.identity) := by
  have eq : Captured.program.bodies[13] = body := Option.some.inj h
  subst body; exact bodyVerified_of_autoVerifyAcyclic h rfl rfl

/-- Discharge all 14 captured acyclic scalar MIR bodies in `verified_kernels.rs`
    via `Anneal.AiPcc.AutoProve.bodyVerified_of_autoVerifyAcyclic`. -/
public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, rfl⟩
  intro id body found
  match id with
  | 0 => exact body_0_ok body found
  | 1 => exact body_1_ok body found
  | 2 => exact body_2_ok body found
  | 3 => exact body_3_ok body found
  | 4 => exact body_4_ok body found
  | 5 => exact body_5_ok body found
  | 6 => exact body_6_ok body found
  | 7 => exact body_7_ok body found
  | 8 => exact body_8_ok body found
  | 9 => exact body_9_ok body found
  | 10 => exact body_10_ok body found
  | 11 => exact body_11_ok body found
  | 12 => exact body_12_ok body found
  | 13 => exact body_13_ok body found
  | _ + 14 => cases found

end Proof
