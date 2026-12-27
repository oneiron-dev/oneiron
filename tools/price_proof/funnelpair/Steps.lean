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

set_option maxHeartbeats 3000000 in
theorem answered (x y : Nat) (cm : CallerMemory) (hx : x < intWidthModulus .isize) (hy : y < intWidthModulus .isize)
    (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k { args := [num .isize x, num .isize y], callerMem := cm }
      (fun o => o = .returned ⟨.tuple [num .isize x, num .isize y], cm⟩) := by
  have ax := num_ok hx
  have ay := num_ok hy
  have fields := fields_ok ax (fields_ok ay (tys := []) (vs := []) rfl)
  refine ran rfl admitted ⟨hCM, args_ok ax (args_ok ay rfl), rfl, rfl, rfl⟩ rfl ?_
  refine Ends.step rfl ?_
  refine Ends.step (assign_step (use_eval rfl rfl) ax rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  refine Ends.step (assign_step (use_eval rfl rfl) ay rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step (assign_step (struct_eval rfl rfl rfl rfl (by exact fields)) (by exact fields) rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  refine Ends.step rfl ?_
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
