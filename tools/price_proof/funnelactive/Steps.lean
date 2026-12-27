module
prelude
public import Calls
public import Captured

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev ctx : BodyCtx := ⟨Captured.program, 0, Captured.body_0⟩

theorem admitted : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2; decide

theorem num_lt {w : IntWidth} {n c : Nat} (hn : n < intWidthModulus w) (hc : c < intWidthModulus w) :
    evalBinOp .lt (num w n) (num w c) = .ok (.bool (decide (n < c))) := by
  unfold evalBinOp num
  dsimp only
  rw [num_int hn, num_int hc, widthBeq w]
  change (Except.ok (Val.bool (decide (Int.ofNat n < Int.ofNat c))) : Except FaultKind Val) = _
  have hb : decide (Int.ofNat n < Int.ofNat c) = decide (n < c) := by
    apply Bool.eq_iff_iff.mpr
    rw [decide_eq_true_iff, decide_eq_true_iff]
    exact Int.ofNat_lt
  rw [hb]

macro "nextStep " h:term : tactic => `(tactic| refine Ends.step $h ?_)
macro "finishCase " h:term : tactic => `(tactic| (
  repeat refine Ends.step rfl ?_
  exact Ends.done (evalStepV2_return_entry_ok $h rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl))

set_option maxHeartbeats 4000000 in
theorem answered (f k d : Nat) (cm : CallerMemory) (hf : f < intWidthModulus .isize)
    (hk : k < intWidthModulus .isize) (hd : d < intWidthModulus .isize) (hCM : validCallerMemory cm = true) :
    ∃ fuel, execProgV2 ctx.entryProg fuel
      { args := [.tuple [num .isize f, num .isize k], num .isize d], callerMem := cm }
      (fun o => o = .returned ⟨.bool (active f k d), cm⟩) := by
  have fields := fields_ok (num_ok hf) (fields_ok (num_ok hk) (tys := []) (vs := []) rfl)
  have pair : checkValV2 (.tuple [num .isize f, num .isize k]) Captured.ty_0 = true := fields
  refine ran rfl admitted ⟨hCM, args_ok pair (args_ok (num_ok hd) rfl), rfl, rfl, rfl⟩ rfl ?_
  have zero : 0 < intWidthModulus .isize := by decide
  have fast := num_gt hf zero
  unfold active
  nextStep rfl
  nextStep rfl
  nextStep (assign_step (use_eval rfl rfl) (num_ok hf) rfl rfl rfl rfl rfl rfl rfl)
  cases ef : decide (0 < f) with
  | false =>
    rw [ef] at fast
    nextStep (assign_step (bin_eval .gt rfl rfl fast) rfl rfl rfl rfl rfl rfl rfl rfl)
    finishCase hCM
  | true =>
    rw [ef] at fast
    nextStep (assign_step (bin_eval .gt rfl rfl fast) rfl rfl rfl rfl rfl rfl rfl rfl)
    nextStep rfl
    nextStep rfl
    nextStep rfl
    nextStep rfl
    nextStep (assign_step (use_eval rfl rfl) (num_ok hk) rfl rfl rfl rfl rfl rfl rfl)
    have shortlist := num_gt hk zero
    cases ek : decide (0 < k) with
    | false =>
      rw [ek] at shortlist
      nextStep (assign_step (bin_eval .gt rfl rfl shortlist) rfl rfl rfl rfl rfl rfl rfl rfl)
      finishCase hCM
    | true =>
      rw [ek] at shortlist
      nextStep (assign_step (bin_eval .gt rfl rfl shortlist) rfl rfl rfl rfl rfl rfl rfl rfl)
      nextStep rfl
      nextStep rfl
      nextStep rfl
      nextStep (assign_step (use_eval rfl rfl) (num_ok hf) rfl rfl rfl rfl rfl rfl rfl)
      nextStep rfl
      nextStep (assign_step (use_eval rfl rfl) (num_ok hd) rfl rfl rfl rfl rfl rfl rfl)
      nextStep (assign_step (bin_eval .lt rfl rfl (num_lt hf hd)) rfl rfl rfl rfl rfl rfl rfl rfl)
      finishCase hCM

end Proof

end
