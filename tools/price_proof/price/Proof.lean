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
theorem admitted_4 : BodyStaticAdmittedV2 Captured.program Captured.body_4 = true := by unfold BodyStaticAdmittedV2; decide

theorem valid_call {d q u v : Nat} {cm : CallerMemory} (hd : d < intWidthModulus .i64) (hq : q < intWidthModulus .i64) (hu : u < intWidthModulus .i64) (hv : v < intWidthModulus .i64)
    (hCM : validCallerMemory cm = true) : ValidEntryArgsV2 Captured.body_0 { args := [num .i64 d, num .i64 q, num .i64 u, num .i64 v], callerMem := cm } :=
  ⟨hCM, args_ok (num_ok hd) (args_ok (num_ok hq) (args_ok (num_ok hu) (args_ok (num_ok hv) rfl))), rfl, rfl, rfl⟩

theorem zero_i64 : 0 < intWidthModulus .i64 := by decide

theorem answered {d q u v : Nat} {cm : CallerMemory} (hd : d < intWidthModulus .i64) (hq : q < intWidthModulus .i64) (hu : u < intWidthModulus .i64) (hv : v < intWidthModulus .i64)
    (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 (at_ 0 Captured.body_0).entryProg k { args := [num .i64 d, num .i64 q, num .i64 u, num .i64 v], callerMem := cm }
      (fun out => out = .returned ⟨answerVal errors (answer d q u v), cm⟩) := by
  refine ran rfl admitted_0 (valid_call hd hq hu hv hCM) rfl ?_
  have eD := num_eq hd zero_i64
  have eQ := num_eq hq zero_i64
  have eU := num_eq hu zero_i64
  have eV := num_eq hv zero_i64
  unfold answer
  cases bD : Nat.beq d 0 with
  | true => rw [bD] at eD; exact walk_zero_d hCM hd hq hu hv eD
  | false =>
    rw [bD] at eD
    cases bQ : Nat.beq q 0 with
    | true => rw [bQ] at eQ; exact walk_zero_q hCM hd hq hu hv eD eQ
    | false =>
      rw [bQ] at eQ
      cases bU : Nat.beq u 0 with
      | true => rw [bU] at eU; exact walk_zero_u hCM hd hq hu hv eD eQ eU
      | false =>
        rw [bU] at eU
        cases bV : Nat.beq v 0 with
        | true => rw [bV] at eV; exact walk_zero_v hCM hd hq hu hv eD eQ eU eV
        | false =>
          rw [bV] at eV
          have pD : 0 < d := pos_of_beq bD
          have pQ : 0 < q := pos_of_beq bQ
          have pU : 0 < u := pos_of_beq bU
          have pV : 0 < v := pos_of_beq bV
          have hE : ceilDiv d q < intWidthModulus .i64 := Nat.lt_of_le_of_lt (ceil_le pD pQ) hd
          have pE : 0 < ceilDiv d q * u := Nat.mul_pos (ceil_pos pD pQ) pU
          have hP : ceilDiv d q * u < intWidthModulus .i128 := product_lt hE hu
          have hB : price d q u v < intWidthModulus .i128 := Nat.lt_of_le_of_lt (ceil_le pE pV) hP
          have pB : 0 < price d q u v := ceil_pos pE pV
          have up : ∀ {n : Nat}, n < intWidthModulus .i64 → n < intWidthModulus .i128 :=
            fun h => Nat.lt_trans h (by decide)
          have gt := num_gt hB (show 18446744073709551615 < intWidthModulus .i128 by decide)
          cases bB : Nat.blt (price d q u v) (2 ^ 64) with
          | true =>
            have hLt : price d q u v < 2 ^ 64 := Nat.le_of_ble_eq_true bB
            rw [decide_eq_false (by omega)] at gt
            have e0 := num_eq hLt zero_i64
            rw [show Nat.beq (price d q u v) 0 = false from
              Bool.eq_false_iff.mpr (fun h => by have := Nat.eq_of_beq_eq_true h; omega)] at e0
            exact walk_ok hCM hd hq hu hv (up hv) (up hu) pD pQ pV pE hE (up hE) hP hB hLt eD eQ eU eV gt e0
          | false =>
            have hNot : ¬ price d q u v < 2 ^ 64 := fun h => by
              rw [show Nat.blt (price d q u v) (2 ^ 64) = true from Nat.ble_eq_true_of_le h] at bB
              cases bB
            rw [decide_eq_true (by omega)] at gt
            exact walk_overflow hCM hd hq hu hv (up hv) (up hu) pD pQ pV pE hE (up hE) hP hB eD eQ eU eV gt

/-- Every call Rust can make is one of these. -/
theorem every_call {asked : Query} (hV : ValidEntryArgsV2 Captured.body_0 asked) :
    ∃ d q u v cm, d < intWidthModulus .i64 ∧ q < intWidthModulus .i64 ∧ u < intWidthModulus .i64 ∧ v < intWidthModulus .i64 ∧
      validCallerMemory cm = true ∧ asked = { args := [num .i64 d, num .i64 q, num .i64 u, num .i64 v], callerMem := cm } := by
  have hCM := hV.1
  cases asked with
  | mk args cm =>
    have ⟨v0, r, e, h0, t⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
    have ⟨v1, v2, v3, e', h1, h2, h3⟩ := three_args t
    have ⟨d, hd, e0⟩ := num_in h0
    have ⟨q, hq, e1⟩ := num_in h1
    have ⟨u, hu, e2⟩ := num_in h2
    have ⟨v, hv, e3⟩ := num_in h3
    subst e0 e1 e2 e3 e'
    dsimp only at e
    subst e
    exact ⟨d, q, u, v, cm, hd, hq, hu, hv, hCM, rfl⟩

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

theorem try_from_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_2 q) : WellFormedV2 (at_ 2 Captured.body_2).entryProg q := by
  have ⟨x, e, hx⟩ := one_arg hV.2.1
  have ⟨n, hn, e1⟩ := num_in hx
  refine sound (ran (post := fun _ => True) rfl admitted_2 hV rfl ?_)
  rw [e, e1]
  have gt := num_gt hn (show 18446744073709551615 < intWidthModulus .i128 by decide)
  cases hB : decide (18446744073709551615 < n) with
  | true => rw [hB] at gt; exact try_from_over hV.1 hn gt
  | false =>
    rw [hB] at gt
    exact try_from_fits hV.1 hn (by have := of_decide_eq_false hB; change n < 2 ^ 64; omega) gt

theorem map_err_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_3 q) : WellFormedV2 (at_ 3 Captured.body_3).entryProg q := by
  have ⟨x, y, e, hx, hy⟩ := two_args hV.2.1
  have eY := empty_struct_of hy
  refine sound (ran (post := fun _ => True) rfl admitted_3 hV rfl ?_)
  rw [e, eY]
  cases result_of hx with
  | inl h =>
    have ⟨z, h1, h2⟩ := h
    have ⟨n, hn, h3⟩ := num_in h2
    subst h1 h3
    exact map_err_ok hV.1 hn
  | inr h =>
    have ⟨z, h1, h2⟩ := h
    have ⟨r, h3, hr⟩ := newtype_of h2
    have ⟨i, k, h4⟩ := enum_of hr
    subst h4 h3 h1
    exact map_err_err hV.1 hr

theorem closure_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_4 q) : WellFormedV2 (at_ 4 Captured.body_4).entryProg q := by
  have ⟨x, y, e, hx, hy⟩ := two_args hV.2.1
  have eX := empty_struct_of hx
  have ⟨r, eY, hr⟩ := newtype_of hy
  have ⟨i, k, eR⟩ := enum_of hr
  subst eR
  refine sound (ran (post := fun _ => True) rfl admitted_4 hV rfl ?_)
  rw [e, eX, eY]
  exact closure_any hV.1 hr

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, errors, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted_0, fun asked hV _ => ?_⟩
      have ⟨d, q, u, v, cm, hd, hq, hu, hv, hCM, e⟩ := every_call hV
      subst e
      exact sound (answered hd hq hu hv hCM)
    | 1 => cases found; exact ⟨rfl, admitted_1, fun q hV _ => ok_or_sound hV⟩
    | 2 => cases found; exact ⟨rfl, admitted_2, fun q hV _ => try_from_sound hV⟩
    | 3 => cases found; exact ⟨rfl, admitted_3, fun q hV _ => map_err_sound hV⟩
    | 4 => cases found; exact ⟨rfl, admitted_4, fun q hV _ => closure_sound hV⟩
    | n + 5 => cases found
  · intro d q u v cm hd hq hu hv hCM
    exact exactly (answered hd hq hu hv hCM)

end Proof
