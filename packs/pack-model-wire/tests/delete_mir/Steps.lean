module
prelude
public import Anneal.MirWp.ProofErgonomics
public import Calls
public import Captured

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev ctx : BodyCtx := ⟨Captured.program, 0, Captured.body_0⟩

theorem admitted : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2
  decide

private abbrev bits (n : Nat) := BitVec.ofNat 128 n

private theorem skip {n c : Nat} {tail : List (BitVec 128 × BasicBlockId)}
    (hn : n < intWidthModulus .i16) (hc : c < intWidthModulus .i16) (ne : n ≠ c) :
    evalSwitchBranches .i16 (bits n) 5 ((bits c, 9) :: tail) =
    evalSwitchBranches .i16 (bits n) 5 tail := by
  have diff : bits n ≠ bits c := fun e => ne (by
    rw [← num_bits hn, ← num_bits hc]
    exact congrArg (fun x => (truncateBits .i16 x).toNat) e)
  unfold bits at *
  rw [evalSwitchBranches, trunc_ofNat hn, trunc_ofNat hc, bne_self_eq_false,
      beq_eq_false_iff_ne.mpr diff]
  rfl

private theorem ordinary {n : Nat} (hn : n < intWidthModulus .i16)
    (h404 : n ≠ 404) (h410 : n ≠ 410) :
    evalSwitchBranches .i16 (bits n) 5 [(bits 404, 9), (bits 410, 9)] = .ok 5 := by
  rw [skip hn (by decide) h404, skip hn (by decide) h410]
  rfl

private noncomputable abbrev locals (n : Nat) :=
  initLocalsLoop Captured.body_0 [num .i16 n] 0 Captured.body_0.locals

private theorem returned {cm : CallerMemory} {s : State} {actual expected : Val}
    (h : evalStepV2 ctx.entryProg s = .done (.returned ⟨actual, cm⟩))
    (eq : actual = expected) :
    Ends ctx.entryProg s (fun o => o = .returned ⟨expected, cm⟩) :=
  Ends.done h (congrArg (fun v => TerminalOut.returned ⟨v, cm⟩) eq)

private theorem ordinary_step (n : Nat) (cm : CallerMemory) (hn : n < intWidthModulus .i16)
    (h404 : n ≠ 404) (h410 : n ≠ 410) :
    evalStepV2 ctx.entryProg (stateV2 (frameV2 0 3 0 (locals n)) cm (entryMemoryWithCaller cm)) =
      .step (stateV2 (frameV2 0 5 0 (locals n)) cm (entryMemoryWithCaller cm)) := by
  refine evalStepV2_switchInt_scalar (targets := ⟨[(bits 404, 9), (bits 410, 9)], 5⟩)
    (discr := .copy ⟨1, []⟩) rfl rfl rfl rfl ?_ rfl (ordinary hn h404 h410)
  rfl

set_option maxHeartbeats 3000000 in
private theorem unsuccessful (n : Nat) (cm : CallerMemory) (hn : n < intWidthModulus .i16)
    (hCM : validCallerMemory cm = true) (bad : n / 100 ≠ 2) :
    Ends ctx.entryProg (stateV2 (frameV2 0 3 0 (locals n)) cm (entryMemoryWithCaller cm))
      (fun o => o = .returned ⟨evidence n, cm⟩) := by
  cases Decidable.em (n = 404) with
  | inl h404 =>
    subst n
    repeat refine Ends.step rfl ?_
    exact returned (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
  | inr h404 =>
    cases Decidable.em (n = 410) with
    | inl h410 =>
      subst n
      repeat refine Ends.step rfl ?_
      exact returned (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
    | inr h410 =>
      refine Ends.step (ordinary_step n cm hn h404 h410) ?_
      have server := num_le (n := 500) (by decide) hn
      cases Decidable.em (500 ≤ n) with
      | inl over =>
        rw [decide_eq_true over] at server
        refine Ends.step (assign_step (bin_eval .le rfl rfl server) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
        repeat refine Ends.step rfl ?_
        rw [evidence, ite_eq_right bad,
            ite_eq_right (show ¬ (n / 100 = 4 ∧ n ≠ 404 ∧ n ≠ 410) by omega)]
        exact returned (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
      | inr over =>
        rw [decide_eq_false over] at server
        refine Ends.step (assign_step (bin_eval .le rfl rfl server) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
        refine Ends.step rfl ?_
        have client := num_le (n := 400) (by decide) hn
        cases Decidable.em (400 ≤ n) with
        | inl refusal =>
          rw [decide_eq_true refusal] at client
          refine Ends.step (assign_step (bin_eval .le rfl rfl client) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
          refine Ends.step rfl ?_
          have upper := num_le (c := 499) hn (by decide)
          rw [decide_eq_true (show n ≤ 499 by omega)] at upper
          refine Ends.step (assign_step (bin_eval .le rfl rfl upper) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
          repeat refine Ends.step rfl ?_
          rw [evidence, ite_eq_right bad,
            ite_eq_left (show n / 100 = 4 ∧ n ≠ 404 ∧ n ≠ 410 by omega)]
          exact returned (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
        | inr refusal =>
          rw [decide_eq_false refusal] at client
          refine Ends.step (assign_step (bin_eval .le rfl rfl client) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
          repeat refine Ends.step rfl ?_
          rw [evidence, ite_eq_right bad,
            ite_eq_right (show ¬ (n / 100 = 4 ∧ n ≠ 404 ∧ n ≠ 410) by omega)]
          exact returned (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

set_option maxHeartbeats 3000000 in
theorem answered (n : Nat) (cm : CallerMemory) (hn : n < intWidthModulus .i16)
    (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k { args := [num .i16 n], callerMem := cm }
      (fun o => o = .returned ⟨evidence n, cm⟩) := by
  refine ran rfl admitted ⟨hCM, args_ok (num_ok hn) rfl, rfl, rfl, rfl⟩ rfl ?_
  refine Ends.step rfl ?_
  have lower := num_le (n := 200) (by decide) hn
  cases Decidable.em (200 ≤ n) with
  | inl lo =>
    rw [decide_eq_true lo] at lower
    refine Ends.step (assign_step (bin_eval .le rfl rfl lower) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    have upper := num_le (c := 299) hn (by decide)
    cases Decidable.em (n ≤ 299) with
    | inl hi =>
      rw [decide_eq_true hi] at upper
      refine Ends.step (assign_step (bin_eval .le rfl rfl upper) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
      repeat refine Ends.step rfl ?_
      rw [evidence, ite_eq_left (show n / 100 = 2 by omega)]
      exact returned (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
    | inr hi =>
      rw [decide_eq_false hi] at upper
      refine Ends.step (assign_step (bin_eval .le rfl rfl upper) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
      refine Ends.step rfl ?_
      exact unsuccessful n cm hn hCM (by omega)
  | inr lo =>
    rw [decide_eq_false lo] at lower
    refine Ends.step (assign_step (bin_eval .le rfl rfl lower) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    exact unsuccessful n cm hn hCM (by omega)

end Proof

end
