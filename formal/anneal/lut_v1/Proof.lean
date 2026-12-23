module
prelude
public import Expected
import Anneal.AiPcc

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.AiPcc Anneal.AiPcc.AutoProve

set_option maxRecDepth 8192
set_option maxHeartbeats 4000000

/-- Discharge all 42 captured acyclic scalar MIR bodies in `verified_kernels.rs`
    via `Anneal.AiPcc.AutoProve.bodyVerified_of_autoVerifyAcyclic`. -/
private theorem acyclic_0 : autoVerifyAcyclic Captured.program.bodies[0] = true := by rfl
private theorem acyclic_1 : autoVerifyAcyclic Captured.program.bodies[1] = true := by rfl
private theorem acyclic_2 : autoVerifyAcyclic Captured.program.bodies[2] = true := by rfl
private theorem acyclic_3 : autoVerifyAcyclic Captured.program.bodies[3] = true := by rfl
private theorem acyclic_4 : autoVerifyAcyclic Captured.program.bodies[4] = true := by rfl
private theorem acyclic_5 : autoVerifyAcyclic Captured.program.bodies[5] = true := by rfl
private theorem acyclic_6 : autoVerifyAcyclic Captured.program.bodies[6] = true := by rfl
private theorem acyclic_7 : autoVerifyAcyclic Captured.program.bodies[7] = true := by rfl
private theorem acyclic_8 : autoVerifyAcyclic Captured.program.bodies[8] = true := by rfl
private theorem acyclic_9 : autoVerifyAcyclic Captured.program.bodies[9] = true := by rfl
private theorem acyclic_10 : autoVerifyAcyclic Captured.program.bodies[10] = true := by rfl
private theorem acyclic_11 : autoVerifyAcyclic Captured.program.bodies[11] = true := by rfl
private theorem acyclic_12 : autoVerifyAcyclic Captured.program.bodies[12] = true := by rfl
private theorem acyclic_13 : autoVerifyAcyclic Captured.program.bodies[13] = true := by rfl
private theorem acyclic_14 : autoVerifyAcyclic Captured.program.bodies[14] = true := by rfl
private theorem acyclic_15 : autoVerifyAcyclic Captured.program.bodies[15] = true := by rfl
private theorem acyclic_16 : autoVerifyAcyclic Captured.program.bodies[16] = true := by rfl
private theorem acyclic_17 : autoVerifyAcyclic Captured.program.bodies[17] = true := by rfl
private theorem acyclic_18 : autoVerifyAcyclic Captured.program.bodies[18] = true := by rfl
private theorem acyclic_19 : autoVerifyAcyclic Captured.program.bodies[19] = true := by rfl
private theorem acyclic_20 : autoVerifyAcyclic Captured.program.bodies[20] = true := by rfl
private theorem acyclic_21 : autoVerifyAcyclic Captured.program.bodies[21] = true := by rfl
private theorem acyclic_22 : autoVerifyAcyclic Captured.program.bodies[22] = true := by rfl
private theorem acyclic_23 : autoVerifyAcyclic Captured.program.bodies[23] = true := by rfl
private theorem acyclic_24 : autoVerifyAcyclic Captured.program.bodies[24] = true := by rfl
private theorem acyclic_25 : autoVerifyAcyclic Captured.program.bodies[25] = true := by rfl
private theorem acyclic_26 : autoVerifyAcyclic Captured.program.bodies[26] = true := by rfl
private theorem acyclic_27 : autoVerifyAcyclic Captured.program.bodies[27] = true := by rfl
private theorem acyclic_28 : autoVerifyAcyclic Captured.program.bodies[28] = true := by rfl
private theorem acyclic_29 : autoVerifyAcyclic Captured.program.bodies[29] = true := by rfl
private theorem acyclic_30 : autoVerifyAcyclic Captured.program.bodies[30] = true := by rfl
private theorem acyclic_31 : autoVerifyAcyclic Captured.program.bodies[31] = true := by rfl
private theorem acyclic_32 : autoVerifyAcyclic Captured.program.bodies[32] = true := by rfl
private theorem acyclic_33 : autoVerifyAcyclic Captured.program.bodies[33] = true := by rfl
private theorem acyclic_34 : autoVerifyAcyclic Captured.program.bodies[34] = true := by rfl
private theorem acyclic_35 : autoVerifyAcyclic Captured.program.bodies[35] = true := by rfl
private theorem acyclic_36 : autoVerifyAcyclic Captured.program.bodies[36] = true := by rfl
private theorem acyclic_37 : autoVerifyAcyclic Captured.program.bodies[37] = true := by rfl
private theorem acyclic_38 : autoVerifyAcyclic Captured.program.bodies[38] = true := by rfl
private theorem acyclic_39 : autoVerifyAcyclic Captured.program.bodies[39] = true := by rfl
private theorem acyclic_40 : autoVerifyAcyclic Captured.program.bodies[40] = true := by rfl
private theorem acyclic_41 : autoVerifyAcyclic Captured.program.bodies[41] = true := by rfl

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, rfl⟩
  intro id body found
  match id with
  | 0 =>
      have h : Captured.program.bodies[0] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_0
  | 1 =>
      have h : Captured.program.bodies[1] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_1
  | 2 =>
      have h : Captured.program.bodies[2] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_2
  | 3 =>
      have h : Captured.program.bodies[3] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_3
  | 4 =>
      have h : Captured.program.bodies[4] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_4
  | 5 =>
      have h : Captured.program.bodies[5] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_5
  | 6 =>
      have h : Captured.program.bodies[6] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_6
  | 7 =>
      have h : Captured.program.bodies[7] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_7
  | 8 =>
      have h : Captured.program.bodies[8] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_8
  | 9 =>
      have h : Captured.program.bodies[9] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_9
  | 10 =>
      have h : Captured.program.bodies[10] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_10
  | 11 =>
      have h : Captured.program.bodies[11] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_11
  | 12 =>
      have h : Captured.program.bodies[12] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_12
  | 13 =>
      have h : Captured.program.bodies[13] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_13
  | 14 =>
      have h : Captured.program.bodies[14] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_14
  | 15 =>
      have h : Captured.program.bodies[15] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_15
  | 16 =>
      have h : Captured.program.bodies[16] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_16
  | 17 =>
      have h : Captured.program.bodies[17] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_17
  | 18 =>
      have h : Captured.program.bodies[18] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_18
  | 19 =>
      have h : Captured.program.bodies[19] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_19
  | 20 =>
      have h : Captured.program.bodies[20] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_20
  | 21 =>
      have h : Captured.program.bodies[21] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_21
  | 22 =>
      have h : Captured.program.bodies[22] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_22
  | 23 =>
      have h : Captured.program.bodies[23] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_23
  | 24 =>
      have h : Captured.program.bodies[24] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_24
  | 25 =>
      have h : Captured.program.bodies[25] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_25
  | 26 =>
      have h : Captured.program.bodies[26] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_26
  | 27 =>
      have h : Captured.program.bodies[27] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_27
  | 28 =>
      have h : Captured.program.bodies[28] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_28
  | 29 =>
      have h : Captured.program.bodies[29] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_29
  | 30 =>
      have h : Captured.program.bodies[30] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_30
  | 31 =>
      have h : Captured.program.bodies[31] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_31
  | 32 =>
      have h : Captured.program.bodies[32] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_32
  | 33 =>
      have h : Captured.program.bodies[33] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_33
  | 34 =>
      have h : Captured.program.bodies[34] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_34
  | 35 =>
      have h : Captured.program.bodies[35] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_35
  | 36 =>
      have h : Captured.program.bodies[36] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_36
  | 37 =>
      have h : Captured.program.bodies[37] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_37
  | 38 =>
      have h : Captured.program.bodies[38] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_38
  | 39 =>
      have h : Captured.program.bodies[39] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_39
  | 40 =>
      have h : Captured.program.bodies[40] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_40
  | 41 =>
      have h : Captured.program.bodies[41] = body := Option.some.inj found
      subst body
      exact bodyVerified_of_autoVerifyAcyclic found rfl acyclic_41
  | _ + 42 => cases found

end Proof
