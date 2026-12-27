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

theorem wrap {bl : List MirTy} {l l1 : List LocalSlot} {m : MemoryState} {vt : List VTableDesc}
    {op : Operand} {v : Val} (ok : checkValV2 v (.int .i8 false) = true)
    (get : evalOperandToSlotV2 bl l m op = .ok (.int .i8 false, some v, l1, m)) :
    evalRvalueV2 bl l m (.option (.int .i8 false)) (.aggregateOption 1 (.int .i8 false) (some op)) vt =
      .ok (.optionVal (some v), l1, m) := by
  change (match evalOperandToSlotV2 bl l m op with
    | .error k => Except.error k
    | .ok (ty, some x, ls, mem) =>
      if !MirTy.beq ty (.int .i8 false) || !checkValV2 x (.int .i8 false) then
        Except.error FaultKind.unsupported
      else Except.ok (Val.optionVal (some x), ls, mem)
    | .ok (_, none, _, _) => Except.error FaultKind.undefined) = _
  rw [get]
  dsimp only
  rw [ok]
  rfl

set_option maxHeartbeats 4000000 in
theorem answered (b : Band) (cm : CallerMemory) (hb : valid b) (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k { args := [input b], callerMem := cm }
      (fun o => o = .returned ⟨answer b, cm⟩) := by
  have ok : checkValV2 (input b) Captured.ty_3 = true := by
    cases b with
    | unstamped | unproved => rfl
    | stamped n => exact fields_ok (num_ok (w := .i8) (n := n) hb) (tys := []) (vs := []) rfl
  refine ran rfl admitted ?_ rfl ?_
  · refine ⟨hCM, args_ok ok rfl, ?_, ?_, ?_⟩ <;> cases b <;> rfl
  cases b with
  | unstamped | unproved =>
    repeat refine Ends.step rfl ?_
    exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
  | stamped n =>
    have hn := num_ok (w := .i8) (n := n) hb
    refine Ends.step rfl ?_
    refine Ends.step rfl ?_
    refine Ends.step rfl ?_
    refine Ends.step rfl ?_
    refine Ends.step (assign_step (use_eval rfl rfl) hn rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    refine Ends.step (assign_step (use_eval rfl rfl) hn rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step (assign_step (wrap hn rfl) (some_ok hn) rfl rfl rfl rfl rfl rfl rfl) ?_
    repeat refine Ends.step rfl ?_
    exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
