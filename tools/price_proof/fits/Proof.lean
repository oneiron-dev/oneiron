module
prelude
import Steps
public import Expected

/-! Why the walks of Steps.lean cover every input, and that they end in the answer Spec.lean gives. Written by hand. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem admitted : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2; decide

theorem valid_call {b c s l : Nat} {cm : CallerMemory} (hb : b < intWidthModulus .i64) (hc : c < intWidthModulus .i64)
    (hs : s < intWidthModulus .i64) (hl : l < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ValidEntryArgsV2 Captured.body_0 (call b c s l cm) := by
  refine ⟨hCM, ?_, rfl, rfl, rfl⟩
  change checkArgsMatchV2 [num .i64 b, num .i64 c, num .i64 s, num .i64 l]
    [.int .i64 false, .int .i64 false, .int .i64 false, .int .i64 false] = true
  dsimp only [checkArgsMatchV2]
  rw [num_ok hb, num_ok hc, num_ok hs, num_ok hl]
  rfl

theorem answered {b c s l : Nat} {cm : CallerMemory} (hb : b < intWidthModulus .i64) (hc : c < intWidthModulus .i64)
    (hs : s < intWidthModulus .i64) (hl : l < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k (call b c s l cm)
      (fun out => out = .returned ⟨answerVal errors (answer b c s l), cm⟩) := by
  have finish : Ends ctx.entryProg (entry b c s l cm) (fun out => out = .returned ⟨answerVal errors (answer b c s l), cm⟩) →
      ∃ k, execProgV2 ctx.entryProg k (call b c s l cm)
        (fun out => out = .returned ⟨answerVal errors (answer b c s l), cm⟩) := by
    intro ⟨k, hk⟩
    refine ⟨k, ?_⟩
    unfold execProgV2
    rw [ctx.initStateV2_ok_frameV2 rfl admitted (valid_call hb hc hs hl hCM)]
    exact hk
  apply finish
  unfold answer
  cases b1 : Nat.blt (s + l) (2 ^ 64) with
  | false =>
    have h1 : ¬ s + l < 2 ^ 64 := fun h => by
      rw [show Nat.blt (s + l) (2 ^ 64) = true from Nat.ble_eq_true_of_le h] at b1
      cases b1
    rw [show Nat.blt (s + l + b) (2 ^ 64) = false from
      Bool.eq_false_iff.mpr (fun h => h1 (Nat.lt_of_le_of_lt (Nat.le_add_right _ b) (Nat.le_of_ble_eq_true h)))]
    exact walk_overflow_first hCM hb hc hs hl h1
  | true =>
    have h1 : s + l < 2 ^ 64 := Nat.le_of_ble_eq_true b1
    cases b2 : Nat.blt (s + l + b) (2 ^ 64) with
    | false =>
      have h2 : ¬ s + l + b < 2 ^ 64 := fun h => by
        rw [show Nat.blt (s + l + b) (2 ^ 64) = true from Nat.ble_eq_true_of_le h] at b2
        cases b2
      exact walk_overflow_second hCM hb hc hs hl h1 h2
    | true =>
      have h2 : s + l + b < 2 ^ 64 := Nat.le_of_ble_eq_true b2
      have le := num_le (w := .i64) h2 hc
      cases b3 : Nat.ble (s + l + b) c with
      | true =>
        rw [decide_eq_true (Nat.le_of_ble_eq_true b3)] at le
        exact walk_true hCM hb hc hs hl h1 h2 le
      | false =>
        rw [decide_eq_false (fun h => by rw [Nat.ble_eq_true_of_le h] at b3; cases b3)] at le
        exact walk_false hCM hb hc hs hl h1 h2 le

/-- Every call Rust can make is one of these. -/
theorem every_call {q : Query} (hValid : ValidEntryArgsV2 Captured.body_0 q) :
    ∃ a b c d cm, a < intWidthModulus .i64 ∧ b < intWidthModulus .i64 ∧ c < intWidthModulus .i64 ∧
      d < intWidthModulus .i64 ∧ validCallerMemory cm = true ∧ q = call a b c d cm := by
  have h := hValid.2.1
  have hCM := hValid.1
  cases q with
  | mk args cm =>
    have ⟨v0, r0, e0, h0, t0⟩ := checkArgsMatchV2_cons_iff.mp h
    have ⟨v1, r1, e1, h1, t1⟩ := checkArgsMatchV2_cons_iff.mp t0
    have ⟨v2, r2, e2, h2, t2⟩ := checkArgsMatchV2_cons_iff.mp t1
    have ⟨v3, r3, e3, h3, t3⟩ := checkArgsMatchV2_cons_iff.mp t2
    have e4 := checkArgsMatchV2_nil_iff.mp t3
    have ⟨a, ha, ea⟩ := num_of h0
    have ⟨b, hb, eb⟩ := num_of h1
    have ⟨c, hc, ec⟩ := num_of h2
    have ⟨d, hd, ed⟩ := num_of h3
    refine ⟨a, b, c, d, cm, ha, hb, hc, hd, hCM, ?_⟩
    subst ea eb ec ed e4 e3 e2 e1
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
      have ⟨a, b, c, d, cm, ha, hb, hc, hd, hCM, hq⟩ := every_call hValid
      subst hq
      have ⟨k, hRun⟩ := answered ha hb hc hd hCM
      exact (wellFormed_and_spec_of_execV2_base _ _ _ _ hRun).1.1
  · intro a b c d cm ha hb hc hd hCM
    have ⟨k, hRun⟩ := answered ha hb hc hd hCM
    have ⟨hPost, hEnds, out, hBeh, hOut⟩ := wellFormed_and_spec_of_execV2_base _ _ _ _ hRun
    exact ⟨hPost, hEnds, hOut ▸ hBeh⟩

end Proof
