module
prelude
import Steps
public import Expected

/-! Why the walks of Steps.lean cover every input, and that they end in the answer Spec.lean gives. Written by hand. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem admitted_0 : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by unfold BodyStaticAdmittedV2; decide
theorem admitted_1 : BodyStaticAdmittedV2 Captured.program Captured.body_1 = true := by unfold BodyStaticAdmittedV2; decide
theorem admitted_2 : BodyStaticAdmittedV2 Captured.program Captured.body_2 = true := by unfold BodyStaticAdmittedV2; decide
theorem admitted_3 : BodyStaticAdmittedV2 Captured.program Captured.body_3 = true := by unfold BodyStaticAdmittedV2; decide

theorem valid_call {b c s l : Nat} {cm : CallerMemory} (hb : b < intWidthModulus .i64) (hc : c < intWidthModulus .i64) (hs : s < intWidthModulus .i64) (hl : l < intWidthModulus .i64)
    (hCM : validCallerMemory cm = true) : ValidEntryArgsV2 Captured.body_0 { args := [num .i64 b, num .i64 c, num .i64 s, num .i64 l], callerMem := cm } :=
  ⟨hCM, args_ok (num_ok hb) (args_ok (num_ok hc) (args_ok (num_ok hs) (args_ok (num_ok hl) rfl))), rfl, rfl, rfl⟩

theorem answered {b c s l : Nat} {cm : CallerMemory} (hb : b < intWidthModulus .i64) (hc : c < intWidthModulus .i64) (hs : s < intWidthModulus .i64) (hl : l < intWidthModulus .i64)
    (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 (at_ 0 Captured.body_0).entryProg k { args := [num .i64 b, num .i64 c, num .i64 s, num .i64 l], callerMem := cm }
      (fun out => out = .returned ⟨answerVal errors (answer b c s l), cm⟩) := by
  refine ran rfl admitted_0 (valid_call hb hc hs hl hCM) rfl ?_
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
theorem every_call {asked : Query} (hV : ValidEntryArgsV2 Captured.body_0 asked) :
    ∃ b c s l cm, b < intWidthModulus .i64 ∧ c < intWidthModulus .i64 ∧ s < intWidthModulus .i64 ∧ l < intWidthModulus .i64 ∧
      validCallerMemory cm = true ∧ asked = { args := [num .i64 b, num .i64 c, num .i64 s, num .i64 l], callerMem := cm } := by
  have hCM := hV.1
  cases asked with
  | mk args cm =>
    have ⟨v0, r, e, h0, t⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
    have ⟨v1, v2, v3, e', h1, h2, h3⟩ := three_args t
    have ⟨b, hb, e0⟩ := num_in h0
    have ⟨c, hc, e1⟩ := num_in h1
    have ⟨s, hs, e2⟩ := num_in h2
    have ⟨l, hl, e3⟩ := num_in h3
    subst e0 e1 e2 e3 e'
    dsimp only at e
    subst e
    exact ⟨b, c, s, l, cm, hb, hc, hs, hl, hCM, rfl⟩

theorem and_then_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_1 q) : WellFormedV2 (at_ 1 Captured.body_1).entryProg q := by
  have ⟨x, y, e, hx, hy⟩ := two_args hV.2.1
  have hR := hV.2.2.1
  rw [e] at hR
  have ⟨aid, o, n, ey, hB⟩ := holder_of hy (refs_of_two hR).2
  refine sound (ran (post := fun _ => True) rfl admitted_1 hV rfl ?_)
  rw [e, ey]
  cases option_of hx with
  | inl h => subst h; exact and_then_none hV.1 hB
  | inr h =>
    have ⟨z, h1, h2⟩ := h
    have ⟨m, hm, h3⟩ := num_in h2
    subst h1 h3
    cases Nat.lt_or_ge (m + n) (2 ^ 64) with
    | inl h => exact and_then_fits hV.1 hB hB.fits hm h
    | inr h => exact and_then_over hV.1 hB hB.fits hm (Nat.not_lt_of_le h)

theorem closure_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_2 q) : WellFormedV2 (at_ 2 Captured.body_2).entryProg q := by
  have ⟨x, y, e, hx, hy⟩ := two_args hV.2.1
  have hR := hV.2.2.1
  rw [e] at hR
  have ⟨aid, o, n, ex, hB⟩ := holder_of hx (refs_of_two hR).1
  have ⟨m, hm, ey⟩ := num_in hy
  refine sound (ran (post := fun _ => True) rfl admitted_2 hV rfl ?_)
  rw [e, ex, ey]
  cases Nat.lt_or_ge (m + n) (2 ^ 64) with
  | inl h => exact closure_fits hV.1 hB hB.fits hm h
  | inr h => exact closure_over hV.1 hB hB.fits hm (Nat.not_lt_of_le h)

theorem ok_or_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_3 q) : WellFormedV2 (at_ 3 Captured.body_3).entryProg q := by
  have ⟨x, y, e, hx, hy⟩ := two_args hV.2.1
  have ⟨i, k, eY⟩ := enum_of hy
  subst eY
  refine sound (ran (post := fun _ => True) rfl admitted_3 hV rfl ?_)
  rw [e]
  cases option_of hx with
  | inl h => subst h; exact ok_or_none hV.1 hy
  | inr h =>
    have ⟨z, h1, h2⟩ := h
    have ⟨n, hn, h3⟩ := num_in h2
    subst h1 h3
    exact ok_or_some hV.1 hy hn

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, errors, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted_0, fun asked hV _ => ?_⟩
      have ⟨b, c, s, l, cm, hb, hc, hs, hl, hCM, e⟩ := every_call hV
      subst e
      exact sound (answered hb hc hs hl hCM)
    | 1 => cases found; exact ⟨rfl, admitted_1, fun q hV _ => and_then_sound hV⟩
    | 2 => cases found; exact ⟨rfl, admitted_2, fun q hV _ => closure_sound hV⟩
    | 3 => cases found; exact ⟨rfl, admitted_3, fun q hV _ => ok_or_sound hV⟩
    | n + 4 => cases found
  · intro b c s l cm hb hc hs hl hCM
    exact exactly (answered hb hc hs hl hCM)

end Proof
