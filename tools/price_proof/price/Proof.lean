module
prelude
import Steps
public import Expected

/-! Why the walks of Steps.lean cover every input, and that they end in the answer Spec.lean gives. Written by hand. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem admitted : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2; decide

theorem valid_call {d q u v : Nat} {cm : CallerMemory} (hd : d < intWidthModulus .i64) (hq : q < intWidthModulus .i64)
    (hu : u < intWidthModulus .i64) (hv : v < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ValidEntryArgsV2 Captured.body_0 (call d q u v cm) := by
  refine ⟨hCM, ?_, rfl, rfl, rfl⟩
  change checkArgsMatchV2 [num .i64 d, num .i64 q, num .i64 u, num .i64 v]
    [.int .i64 false, .int .i64 false, .int .i64 false, .int .i64 false] = true
  dsimp only [checkArgsMatchV2]
  rw [num_ok hd, num_ok hq, num_ok hu, num_ok hv]
  rfl

theorem zero_i64 : 0 < intWidthModulus .i64 := by decide

theorem answered {d q u v : Nat} {cm : CallerMemory} (hd : d < intWidthModulus .i64) (hq : q < intWidthModulus .i64)
    (hu : u < intWidthModulus .i64) (hv : v < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k (call d q u v cm)
      (fun out => out = .returned ⟨answerVal errors (answer d q u v), cm⟩) := by
  have finish : Ends ctx.entryProg (entry d q u v cm) (fun out => out = .returned ⟨answerVal errors (answer d q u v), cm⟩) →
      ∃ k, execProgV2 ctx.entryProg k (call d q u v cm)
        (fun out => out = .returned ⟨answerVal errors (answer d q u v), cm⟩) := by
    intro ⟨k, hk⟩
    refine ⟨k, ?_⟩
    unfold execProgV2
    rw [ctx.initStateV2_ok_frameV2 rfl admitted (valid_call hd hq hu hv hCM)]
    exact hk
  apply finish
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
