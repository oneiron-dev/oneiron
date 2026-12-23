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

theorem valid_call {h s a : Nat} {cost : Option Nat} {cm : CallerMemory} (hh : h < intWidthModulus .i64) (hs : s < intWidthModulus .i64)
    (ha : a < intWidthModulus .i64) (ho : ∀ c, cost = some c → c < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ValidEntryArgsV2 Captured.body_0 { args := [countVal h s, num .i64 a, costVal cost], callerMem := cm } := by
  cases cost with
  | none => exact ⟨hCM, args_ok (fields_ok (num_ok hh) (fields_ok (num_ok hs) rfl)) (args_ok (num_ok ha) (args_ok rfl rfl)), rfl, rfl, rfl⟩
  | some c => exact ⟨hCM, args_ok (fields_ok (num_ok hh) (fields_ok (num_ok hs) rfl)) (args_ok (num_ok ha) (args_ok (some_ok (num_ok (ho c rfl))) rfl)), rfl, rfl, rfl⟩

theorem min_lt {x a : Nat} (ha : a < intWidthModulus .i64) : Nat.min x a < intWidthModulus .i64 :=
  Nat.lt_of_le_of_lt (Nat.min_le_right x a) ha

theorem answered {h s a : Nat} {cost : Option Nat} {cm : CallerMemory} (hh : h < intWidthModulus .i64) (hs : s < intWidthModulus .i64)
    (ha : a < intWidthModulus .i64) (ho : ∀ c, cost = some c → c < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 (at_ 0 Captured.body_0).entryProg k { args := [countVal h s, num .i64 a, costVal cost], callerMem := cm }
      (fun out => out = .returned ⟨answerVal errors (answer h s a cost), cm⟩) := by
  refine ran rfl admitted_0 (valid_call hh hs ha ho hCM) rfl ?_
  unfold answer
  cases hB : Nat.ble a h with
  | false =>
    have hU : h < a := Nat.lt_of_not_le (fun hL => by rw [Nat.ble_eq_true_of_le hL] at hB; cases hB)
    cases cost with
    | none => exact walk_unknown_not_held hCM hh hs ha hU
    | some c => exact walk_known_not_held hCM hh hs ha (ho c rfl) hU
  | true =>
    have hL : a ≤ h := Nat.le_of_ble_eq_true hB
    have hD : h - a < intWidthModulus .i64 := Nat.lt_of_le_of_lt (Nat.sub_le h a) hh
    cases cost with
    | none =>
      have hM : charged a none = Nat.min a a := (Nat.min_self a).symm
      rw [hM]
      cases hS : Nat.blt (s + Nat.min a a) (2 ^ 64) with
      | true => exact walk_unknown hCM hh hs ha hL hD (min_lt ha) (Nat.le_of_ble_eq_true hS)
      | false => exact walk_unknown_overflow hCM hh hs ha hL hD (min_lt ha) (blt_false hS)
    | some c =>
      change Ends _ _ (fun out => out = .returned ⟨answerVal errors (match Nat.blt (s + Nat.min c a) (2 ^ 64) with
        | true => .ok (h - a) (s + Nat.min c a)
        | false => .overflow), cm⟩)
      cases hS : Nat.blt (s + Nat.min c a) (2 ^ 64) with
      | true => exact walk_known hCM hh hs ha (ho c rfl) hL hD (min_lt ha) (Nat.le_of_ble_eq_true hS)
      | false => exact walk_known_overflow hCM hh hs ha (ho c rfl) hL hD (min_lt ha) (blt_false hS)

/-- The costs a call can carry. -/
theorem cost_of {v : Val} (h : checkValV2 v (.option u64) = true) :
    ∃ cost : Option Nat, v = costVal cost ∧ ∀ c, cost = some c → c < intWidthModulus .i64 := by
  cases option_of h with
  | inl e => exact ⟨none, e, fun _ hE => by cases hE⟩
  | inr h =>
    have ⟨x, e, hx⟩ := h
    have ⟨c, hc, ec⟩ := num_in hx
    subst ec
    exact ⟨some c, e, fun _ hE => by cases hE; exact hc⟩

/-- Every call Rust can make is one of these. -/
theorem every_call {asked : Query} (hV : ValidEntryArgsV2 Captured.body_0 asked) :
    ∃ h s a, ∃ cost : Option Nat, ∃ cm, h < intWidthModulus .i64 ∧ s < intWidthModulus .i64 ∧ a < intWidthModulus .i64 ∧ (∀ c, cost = some c → c < intWidthModulus .i64) ∧
      validCallerMemory cm = true ∧ asked = { args := [countVal h s, num .i64 a, costVal cost], callerMem := cm } := by
  have hCM := hV.1
  cases asked with
  | mk args cm =>
    have ⟨x, y, z, e, hx, hy, hz⟩ := three_args hV.2.1
    have ⟨f, g, ex, hf, hg⟩ := pair_of hx
    have ⟨h, hh, eh⟩ := num_in hf
    have ⟨s, hs, es⟩ := num_in hg
    have ⟨a, ha, ea⟩ := num_in hy
    have ⟨cost, eo, ho⟩ := cost_of hz
    subst eh es ex ea eo
    dsimp only at e
    subst e
    exact ⟨h, s, a, cost, cm, hh, hs, ha, ho, hCM, rfl⟩

theorem charged_for_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_1 q) : WellFormedV2 (at_ 1 Captured.body_1).entryProg q := by
  have ⟨x, y, e, hx, hy⟩ := two_args hV.2.1
  have ⟨n, hn, eX⟩ := num_in hx
  have ⟨cost, eY, hc⟩ := cost_of hy
  refine sound (ran (post := fun _ => True) rfl admitted_1 hV rfl ?_)
  rw [e, eX, eY]
  cases cost with
  | none => exact charged_for_unknown hV.1 hn (min_lt hn)
  | some c => exact charged_for_known hV.1 hn (hc c rfl) (min_lt hn)

theorem ok_or_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_2 q) : WellFormedV2 (at_ 2 Captured.body_2).entryProg q := by
  have ⟨x, y, e, hx, hy⟩ := two_args hV.2.1
  have ⟨i, k, eY⟩ := enum_of hy
  subst eY
  refine sound (ran (post := fun _ => True) rfl admitted_2 hV rfl ?_)
  rw [e]
  cases option_of hx with
  | inl h => subst h; exact ok_or_none hV.1 hy
  | inr h =>
    have ⟨z, h1, h2⟩ := h
    have ⟨n, hn, h3⟩ := num_in h2
    subst h1 h3
    exact ok_or_some hV.1 hy hn

theorem unwrap_or_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_3 q) : WellFormedV2 (at_ 3 Captured.body_3).entryProg q := by
  have ⟨x, y, e, hx, hy⟩ := two_args hV.2.1
  have ⟨cost, eX, hc⟩ := cost_of hx
  have ⟨n, hn, eY⟩ := num_in hy
  refine sound (ran (post := fun _ => True) rfl admitted_3 hV rfl ?_)
  rw [e, eX, eY]
  cases cost with
  | none => exact unwrap_or_none hV.1 hn
  | some c => exact unwrap_or_some hV.1 (hc c rfl) hn

theorem charged_le (a : Nat) (cost : Option Nat) : charged a cost ≤ a := by
  cases cost with
  | none => exact Nat.le_refl a
  | some c => exact Nat.min_le_right c a

/-- The end of a hold never raises held plus spent. -/
theorem kept : rule := by
  intro h s a cost h' s' e
  have hC := charged_le a cost
  unfold answer at e
  cases hB : Nat.ble a h with
  | false => rw [hB] at e; cases e
  | true =>
    have hL := Nat.le_of_ble_eq_true hB
    rw [hB] at e
    dsimp only at e
    cases hS : Nat.blt (s + charged a cost) (2 ^ 64) with
    | false => rw [hS] at e; cases e
    | true => rw [hS] at e; cases e; exact ⟨by omega, rfl, by omega, by omega⟩

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, errors, rfl, rfl, rfl, ?_⟩, kept⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted_0, fun asked hV _ => ?_⟩
      have ⟨h, s, a, cost, cm, hh, hs, ha, ho, hCM, e⟩ := every_call hV
      subst e
      exact sound (answered hh hs ha ho hCM)
    | 1 => cases found; exact ⟨rfl, admitted_1, fun q hV _ => charged_for_sound hV⟩
    | 2 => cases found; exact ⟨rfl, admitted_2, fun q hV _ => ok_or_sound hV⟩
    | 3 => cases found; exact ⟨rfl, admitted_3, fun q hV _ => unwrap_or_sound hV⟩
    | n + 4 => cases found
  · intro h s a cost cm hh hs ha ho hCM
    exact exactly (answered hh hs ha ho hCM)

end Proof
