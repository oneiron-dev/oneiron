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

abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

set_option maxHeartbeats 3000000 in
theorem answered (x y : Nat) (cm : CallerMemory) (hx : x < 2) (hy : y < intWidthModulus .i8)
    (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k { args := [.enumVal state x, num .i8 y], callerMem := cm }
      (fun o => o = .returned ⟨.tuple [.enumVal state x, num .i8 y], cm⟩) := by
  have ax : checkValV2 (.enumVal state x) (.enum state) = true := by
    match x with
    | 0 => rfl
    | 1 => rfl
    | j + 2 => omega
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
