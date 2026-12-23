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

theorem valid_call {h s a : Nat} {cap : Option Nat} {cm : CallerMemory} (hh : h < intWidthModulus .i64) (hs : s < intWidthModulus .i64)
    (ha : a < intWidthModulus .i64) (ho : ∀ c, cap = some c → c < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ValidEntryArgsV2 Captured.body_0 { args := [countVal h s, num .i64 a, capVal cap], callerMem := cm } := by
  cases cap with
  | none => exact ⟨hCM, args_ok (fields_ok (num_ok hh) (fields_ok (num_ok hs) rfl)) (args_ok (num_ok ha) (args_ok rfl rfl)), rfl, rfl, rfl⟩
  | some c => exact ⟨hCM, args_ok (fields_ok (num_ok hh) (fields_ok (num_ok hs) rfl)) (args_ok (num_ok ha) (args_ok (fields_ok (num_ok (ho c rfl)) rfl) rfl)), rfl, rfl, rfl⟩

theorem answered {h s a : Nat} {cap : Option Nat} {cm : CallerMemory} (hh : h < intWidthModulus .i64) (hs : s < intWidthModulus .i64)
    (ha : a < intWidthModulus .i64) (ho : ∀ c, cap = some c → c < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 (at_ 0 Captured.body_0).entryProg k { args := [countVal h s, num .i64 a, capVal cap], callerMem := cm }
      (fun out => out = .returned ⟨answerVal errors (answer h s a cap), cm⟩) := by
  refine ran rfl admitted_0 (valid_call hh hs ha ho hCM) rfl ?_
  cases cap with
  | none =>
    change Ends _ _ (fun out => out = .returned ⟨answerVal errors (match Nat.blt (h + a) (2 ^ 64) with
      | true => .ok (h + a) s
      | false => .overflow), cm⟩)
    cases hB : Nat.blt (h + a) (2 ^ 64) with
    | true => exact walk_uncapped hCM hh hs ha (Nat.le_of_ble_eq_true hB)
    | false => exact walk_uncapped_overflow hCM hh hs ha (blt_false hB)
  | some k =>
    have hk := ho k rfl
    have hk' : k < 2 ^ 64 := hk
    have tooMuch : 2 ^ 64 ≤ h + s + a → Nat.ble (h + s + a) k = false := fun hT =>
      Bool.eq_false_iff.mpr (fun hB => by have := Nat.le_of_ble_eq_true hB; omega)
    unfold answer
    simp only [fitsCap]
    cases Nat.lt_or_ge (h + s) (2 ^ 64) with
    | inr h1 =>
      rw [tooMuch (Nat.le_trans h1 (Nat.le_add_right _ _))]
      exact walk_over_first hCM hh hs ha hk (Nat.not_lt_of_le h1)
    | inl h1 => cases Nat.lt_or_ge (h + s + a) (2 ^ 64) with
      | inr h2 => rw [tooMuch h2]; exact walk_over_second hCM hh hs ha hk h1 (Nat.not_lt_of_le h2)
      | inl h2 =>
        have le := num_le (w := .i64) h2 hk
        cases hB : Nat.ble (h + s + a) k with
        | false =>
          rw [decide_eq_false (fun hL => by rw [Nat.ble_eq_true_of_le hL] at hB; cases hB)] at le
          exact walk_over_cap hCM hh hs ha hk h1 h2 le
        | true =>
          have h3 : h + a < 2 ^ 64 := by omega
          rw [decide_eq_true (Nat.le_of_ble_eq_true hB)] at le
          dsimp only
          rw [show Nat.blt (h + a) (2 ^ 64) = true from Nat.ble_eq_true_of_le h3]
          exact walk_within hCM hh hs ha hk h1 h2 h3 le

/-- The caps a call can carry. -/
theorem cap_of {v : Val} {l : AdtEnumLayout} {l0 l1 : StructLayout}
    (h : checkValV2 v (.adtEnum l [.struct_ l0 [], .struct_ l1 [u64]]) = true) :
    ∃ cap : Option Nat, v = capVal cap ∧ ∀ c, cap = some c → c < intWidthModulus .i64 := by
  cases v with
  | adtVal i p => cases i with
    | zero =>
      have e := empty_struct_of (v := p) (l := l0) h
      subst e
      exact ⟨none, rfl, fun _ hE => by cases hE⟩
    | succ i => cases i with
      | zero =>
        have ⟨x, e, hx⟩ := newtype_of (v := p) (l := l1) (ty := u64) h
        have ⟨k, hk, ek⟩ := num_in hx
        subst ek e
        exact ⟨some k, rfl, fun _ hE => by cases hE; exact hk⟩
      | succ i => cases h
  | boxPtr _ o => cases o <;> cases h
  | optionVal o => cases o <;> cases h
  | _ => cases h

/-- Every call Rust can make is one of these. -/
theorem every_call {asked : Query} (hV : ValidEntryArgsV2 Captured.body_0 asked) :
    ∃ h s a, ∃ cap : Option Nat, ∃ cm, h < intWidthModulus .i64 ∧ s < intWidthModulus .i64 ∧ a < intWidthModulus .i64 ∧ (∀ c, cap = some c → c < intWidthModulus .i64) ∧
      validCallerMemory cm = true ∧ asked = { args := [countVal h s, num .i64 a, capVal cap], callerMem := cm } := by
  have hCM := hV.1
  cases asked with
  | mk args cm =>
    have ⟨x, y, z, e, hx, hy, hz⟩ := three_args hV.2.1
    have ⟨f, g, ex, hf, hg⟩ := pair_of hx
    have ⟨h, hh, eh⟩ := num_in hf
    have ⟨s, hs, es⟩ := num_in hg
    have ⟨a, ha, ea⟩ := num_in hy
    have ⟨cap, eo, ho⟩ := cap_of hz
    subst eh es ex ea eo
    dsimp only at e
    subst e
    exact ⟨h, s, a, cap, cm, hh, hs, ha, ho, hCM, rfl⟩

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

/-- Held plus spent never passes the cap by a hold. -/
theorem kept : rule := by
  intro h s a cap h' s' e
  unfold answer at e
  simp only [fitsCap] at e
  cases hB : Nat.ble (h + s + a) cap with
  | false => rw [hB] at e; cases e
  | true =>
    have hT := Nat.le_of_ble_eq_true hB
    rw [hB] at e
    dsimp only at e
    cases hS : Nat.blt (h + a) (2 ^ 64) with
    | false => rw [hS] at e; cases e
    | true => rw [hS] at e; cases e; exact ⟨by omega, rfl, rfl⟩

/-- What fits a cap below 2^64 fits 64 bits. -/
theorem one_refusal : oneRefusal := by
  intro h s a cap hk e
  unfold answer at e
  simp only [fitsCap] at e
  cases hB : Nat.ble (h + s + a) cap with
  | false => rw [hB] at e; cases e
  | true =>
    have hT := Nat.le_of_ble_eq_true hB
    have hS : h + a < 2 ^ 64 := by omega
    rw [hB] at e
    dsimp only at e
    rw [show Nat.blt (h + a) (2 ^ 64) = true from Nat.ble_eq_true_of_le hS] at e
    cases e

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, errors, rfl, rfl, rfl, ?_⟩, kept, one_refusal⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted_0, fun asked hV _ => ?_⟩
      have ⟨h, s, a, cap, cm, hh, hs, ha, ho, hCM, e⟩ := every_call hV
      subst e
      exact sound (answered hh hs ha ho hCM)
    | 1 => cases found; exact ⟨rfl, admitted_1, fun q hV _ => and_then_sound hV⟩
    | 2 => cases found; exact ⟨rfl, admitted_2, fun q hV _ => closure_sound hV⟩
    | 3 => cases found; exact ⟨rfl, admitted_3, fun q hV _ => ok_or_sound hV⟩
    | n + 4 => cases found
  · intro h s a cap cm hh hs ha ho hCM
    exact exactly (answered hh hs ha ho hCM)

end Proof
