module
prelude
public import Decisions
public import Lemmas

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

/-- Aggregate assembly, as in Calls (which has a different `exactly` lemma). -/
private theorem struct_eval {bl : List MirTy} {l l1 : List LocalSlot} {m : MemoryState} {vt : List VTableDesc}
    {ops : List Operand} {typed : List (MirTy × Val)} {lay : StructLayout} {tys : List MirTy} {vs : List Val}
    (hBeq : MirTy.beq (.struct_ lay tys) (.struct_ lay tys) = true)
    (hArgs : evalArgOperandsV2 bl l m ops = .ok (typed, l1, m))
    (hVals : argValues typed = vs) (hTys : typedArgsMatchV2 typed tys = true) (hOk : checkValV2List vs tys = true) :
    evalRvalueV2 bl l m (.struct_ lay tys) (.aggregateStruct (.struct_ lay tys) ops) vt = .ok (.tuple vs, l1, m) := by
  unfold evalRvalueV2
  dsimp only
  rw [hBeq, ite_false' (by rfl), hArgs]
  dsimp only
  rw [hVals, hTys, hOk]
  rfl

set_option maxHeartbeats 3000000 in
theorem answered (level bytes : BitVec 128) (unit : Bool) (cm : CallerMemory)
    (hl : truncateBits .i32 level = level) (hb : truncateBits .i64 bytes = bytes) (hCM : validCallerMemory cm = true) :
    let l := Val.scalar ⟨.i32, true, level⟩
    let b := Val.scalar ⟨.i64, false, bytes⟩
    execProgV2 ctx.entryProg 14 { args := [l, b, .bool unit], callerMem := cm }
      (fun o => o = .returned ⟨.tuple [.enumVal state 1, l, b, .bool unit], cm⟩) := by
  intro l b
  have lv : checkValV2 l (.int .i32 true) = true := checkValV2_int_iff.mpr ⟨_, rfl, hl⟩
  have bv : checkValV2 b (.int .i64 false) = true := checkValV2_int_iff.mpr ⟨_, rfl, hb⟩
  have ok : checkValV2 (.tuple [.enumVal state 1, l, b, .bool unit]) Captured.ty_1 = true :=
    checkValV2_struct_iff.mpr ⟨_, rfl, fields_ok rfl (fields_ok lv (fields_ok bv rfl))⟩
  refine start ⟨hCM, checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, lv,
    checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, bv, rfl⟩⟩, rfl, rfl, rfl⟩ ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step (use_step rfl lv rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step (use_step rfl bv rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step (assign_step
    (struct_eval rfl rfl rfl rfl (by exact fields_ok rfl (fields_ok lv (fields_ok bv rfl))))
    (by exact ok) rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine execOutcomeStateV2_step rfl ?_
  exact execOutcomeStateV2_done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
