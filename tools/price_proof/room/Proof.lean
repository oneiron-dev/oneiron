module
prelude
import Steps
public import Expected

/-! Why the walks of Steps.lean cover every input, and that they end in the answer Spec.lean gives. Written by hand. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem admitted_0 : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by unfold BodyStaticAdmittedV2; decide
theorem admitted_1 : BodyStaticAdmittedV2 Captured.program Captured.body_1 = true := by unfold BodyStaticAdmittedV2; decide

theorem valid_call {c s l : Nat} {cm : CallerMemory} (hc : c < intWidthModulus .i64) (hs : s < intWidthModulus .i64) (hl : l < intWidthModulus .i64)
    (hCM : validCallerMemory cm = true) : ValidEntryArgsV2 Captured.body_0 { args := [num .i64 c, num .i64 s, num .i64 l], callerMem := cm } :=
  ⟨hCM, args_ok (num_ok hc) (args_ok (num_ok hs) (args_ok (num_ok hl) rfl)), rfl, rfl, rfl⟩

theorem answered {c s l : Nat} {cm : CallerMemory} (hc : c < intWidthModulus .i64) (hs : s < intWidthModulus .i64) (hl : l < intWidthModulus .i64)
    (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 (at_ 0 Captured.body_0).entryProg k { args := [num .i64 c, num .i64 s, num .i64 l], callerMem := cm }
      (fun out => out = .returned ⟨answerVal errors (answer c s l), cm⟩) := by
  refine ran rfl admitted_0 (valid_call hc hs hl hCM) rfl ?_
  unfold answer
  cases b1 : Nat.blt (s + l) (2 ^ 64) with
  | false =>
    have h1 : ¬ s + l < 2 ^ 64 := fun h => by
      rw [show Nat.blt (s + l) (2 ^ 64) = true from Nat.ble_eq_true_of_le h] at b1
      cases b1
    exact walk_overflow hCM hc hs hl h1
  | true => exact walk_ok hCM hc hs hl (Nat.le_of_ble_eq_true b1) (Nat.lt_of_le_of_lt (Nat.sub_le _ _) hc)

/-- Every call Rust can make is one of these. -/
theorem every_call {asked : Query} (hV : ValidEntryArgsV2 Captured.body_0 asked) :
    ∃ c s l cm, c < intWidthModulus .i64 ∧ s < intWidthModulus .i64 ∧ l < intWidthModulus .i64 ∧
      validCallerMemory cm = true ∧ asked = { args := [num .i64 c, num .i64 s, num .i64 l], callerMem := cm } := by
  have hCM := hV.1
  cases asked with
  | mk args cm =>
    have ⟨v0, v1, v2, e, h0, h1, h2⟩ := three_args hV.2.1
    have ⟨c, hc, e0⟩ := num_in h0
    have ⟨s, hs, e1⟩ := num_in h1
    have ⟨l, hl, e2⟩ := num_in h2
    subst e0 e1 e2
    dsimp only at e
    subst e
    exact ⟨c, s, l, cm, hc, hs, hl, hCM, rfl⟩

theorem ok_or_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_1 q) : WellFormedV2 (at_ 1 Captured.body_1).entryProg q := by
  have ⟨x, y, e, hx, hy⟩ := two_args hV.2.1
  have ⟨i, k, eY⟩ := enum_of hy
  subst eY
  refine sound (ran (post := fun _ => True) rfl admitted_1 hV rfl ?_)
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
      have ⟨c, s, l, cm, hc, hs, hl, hCM, e⟩ := every_call hV
      subst e
      exact sound (answered hc hs hl hCM)
    | 1 => cases found; exact ⟨rfl, admitted_1, fun q hV _ => ok_or_sound hV⟩
    | n + 2 => cases found
  · intro c s l cm hc hs hl hCM
    exact exactly (answered hc hs hl hCM)

end Proof
