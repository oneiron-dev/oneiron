module
prelude
import Steps
public import Expected

/-! Why the walks of Steps.lean cover every input, and that they end in the answer Spec.lean gives. Written by hand. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem admitted : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2; decide

theorem valid_call {c s l : Nat} {cm : CallerMemory} (hc : c < intWidthModulus .i64)
    (hs : s < intWidthModulus .i64) (hl : l < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ValidEntryArgsV2 Captured.body_0 (call c s l cm) := by
  refine ⟨hCM, ?_, rfl, rfl, rfl⟩
  change checkArgsMatchV2 [num .i64 c, num .i64 s, num .i64 l]
    [.int .i64 false, .int .i64 false, .int .i64 false] = true
  dsimp only [checkArgsMatchV2]
  rw [num_ok hc, num_ok hs, num_ok hl]
  rfl

theorem answered {c s l : Nat} {cm : CallerMemory} (hc : c < intWidthModulus .i64)
    (hs : s < intWidthModulus .i64) (hl : l < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k (call c s l cm)
      (fun out => out = .returned ⟨answerVal errors (answer c s l), cm⟩) := by
  have finish : Ends ctx.entryProg (entry c s l cm) (fun out => out = .returned ⟨answerVal errors (answer c s l), cm⟩) →
      ∃ k, execProgV2 ctx.entryProg k (call c s l cm)
        (fun out => out = .returned ⟨answerVal errors (answer c s l), cm⟩) := by
    intro ⟨k, hk⟩
    refine ⟨k, ?_⟩
    unfold execProgV2
    rw [ctx.initStateV2_ok_frameV2 rfl admitted (valid_call hc hs hl hCM)]
    exact hk
  apply finish
  unfold answer
  cases b1 : Nat.blt (s + l) (2 ^ 64) with
  | false =>
    have h1 : ¬ s + l < 2 ^ 64 := fun h => by
      rw [show Nat.blt (s + l) (2 ^ 64) = true from Nat.ble_eq_true_of_le h] at b1
      cases b1
    exact walk_overflow hCM hc hs hl h1
  | true => exact walk_ok hCM hc hs hl (Nat.le_of_ble_eq_true b1) (Nat.lt_of_le_of_lt (Nat.sub_le _ _) hc)

/-- Every call Rust can make is one of these. -/
theorem every_call {q : Query} (hValid : ValidEntryArgsV2 Captured.body_0 q) :
    ∃ a b c cm, a < intWidthModulus .i64 ∧ b < intWidthModulus .i64 ∧ c < intWidthModulus .i64 ∧
      validCallerMemory cm = true ∧ q = call a b c cm := by
  have h := hValid.2.1
  have hCM := hValid.1
  cases q with
  | mk args cm =>
    have ⟨v0, r0, e0, h0, t0⟩ := checkArgsMatchV2_cons_iff.mp h
    have ⟨v1, r1, e1, h1, t1⟩ := checkArgsMatchV2_cons_iff.mp t0
    have ⟨v2, r2, e2, h2, t2⟩ := checkArgsMatchV2_cons_iff.mp t1
    have e3 := checkArgsMatchV2_nil_iff.mp t2
    have ⟨a, ha, ea⟩ := num_of h0
    have ⟨b, hb, eb⟩ := num_of h1
    have ⟨c, hc, ec⟩ := num_of h2
    refine ⟨a, b, c, cm, ha, hb, hc, hCM, ?_⟩
    subst ea eb ec e3 e2 e1
    dsimp only at e0
    subst e0
    rfl

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, errors, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    cases id with
    | succ id => cases found
    | zero =>
      injection found with same
      subst same
      refine ⟨rfl, admitted, ?_⟩
      intro q hValid _
      have ⟨a, b, c, cm, ha, hb, hc, hCM, hq⟩ := every_call hValid
      subst hq
      have ⟨k, hRun⟩ := answered ha hb hc hCM
      exact (wellFormed_and_spec_of_execV2_base _ _ _ _ hRun).1.1
  · intro a b c cm ha hb hc hCM
    have ⟨k, hRun⟩ := answered ha hb hc hCM
    have ⟨hPost, hEnds, out, hBeh, hOut⟩ := wellFormed_and_spec_of_execV2_base _ _ _ _ hRun
    exact ⟨hPost, hEnds, hOut ▸ hBeh⟩

end Proof
