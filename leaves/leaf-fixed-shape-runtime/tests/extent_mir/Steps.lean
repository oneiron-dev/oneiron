module
prelude
public import Decisions
public import Lemmas
public import Init.TacticsExtra

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

private def checked (n : Nat) : Val :=
  if n < 2 ^ 64 then .optionVal (some (num .isize n)) else .optionVal none

private theorem checked_ok (n : Nat) :
    checkValV2 (checked n) (.option (.int .isize false)) = true := by
  unfold checked
  split
  · exact num_ok (w := .isize) (by assumption)
  · rfl

/-- A widened sum or product fits the interpreter's 128-bit host. Its target
    is a 64-bit usize, so values above that width produce None. -/
private theorem checked_value {n : Nat} {m : MemoryState} (h : n < 2 ^ 128) :
    (match truncateScalarWithHostOverflow .isize false (Int.ofNat n) with
      | .error k => .error k
      | .ok (value, overflow) =>
        if overflow then .ok (.optionVal none, m)
        else .ok (.optionVal (some (.scalar value)), m) : Except FaultKind (Val × MemoryState)) =
    .ok (checked n, m) := by
  unfold checked
  cases Decidable.em (n < 2 ^ 64) with
  | inl hn =>
    rw [fits (w := .isize) hn, ite_eq_left hn]
    rfl
  | inr hn =>
    have ⟨_, overflow⟩ := does_not_fit (w := .isize) hn h
    rw [overflow, ite_eq_right hn]
    rfl

private theorem checked_mul {a b : Nat} {m : MemoryState} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) :
    execCoreCallOpWithMemOutcome m (.numCheckedMul .isize false)
      [(.int .isize false, num .isize a), (.int .isize false, num .isize b)]
      (.option (.int .isize false)) = .ok (checked (a * b)) m := by
  have call : execCoreContractOpInfallible m (.numCheckedMul .isize false)
      [(.int .isize false, num .isize a), (.int .isize false, num .isize b)]
      (.option (.int .isize false)) = .ok (checked (a * b), m) := by
    change execCheckedArith .mul .isize false ⟨.isize, false, BitVec.ofNat 128 a⟩
      ⟨.isize, false, BitVec.ofNat 128 b⟩ m = _
    unfold execCheckedArith
    dsimp only
    rw [num_int (w := .isize) ha, num_int (w := .isize) hb]
    exact checked_value (product_lt ha hb)
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numCheckedMul .isize false) _ _) = _
  rw [call]
  rfl

private theorem checked_add {a b : Nat} {m : MemoryState} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) :
    execCoreCallOpWithMemOutcome m (.numCheckedAdd .isize false)
      [(.int .isize false, num .isize a), (.int .isize false, num .isize b)]
      (.option (.int .isize false)) = .ok (checked (a + b)) m := by
  have call : execCoreContractOpInfallible m (.numCheckedAdd .isize false)
      [(.int .isize false, num .isize a), (.int .isize false, num .isize b)]
      (.option (.int .isize false)) = .ok (checked (a + b), m) := by
    change execCheckedArith .add .isize false ⟨.isize, false, BitVec.ofNat 128 a⟩
      ⟨.isize, false, BitVec.ofNat 128 b⟩ m = _
    unfold execCheckedArith
    dsimp only
    rw [num_int (w := .isize) ha, num_int (w := .isize) hb]
    exact checked_value (sum_lt ha hb)
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numCheckedAdd .isize false) _ _) = _
  rw [call]
  rfl

abbrev errors : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

private theorem starts {q : Query} {post : TerminalOut → Prop}
    (valid : ValidEntryArgsV2 Captured.body_0 q)
    (walk : Ends ctx.entryProg (stateV2
      (frameV2 0 0 0 (initLocalsLoop Captured.body_0 q.args 0 Captured.body_0.locals))
      q.callerMem (entryMemoryWithCaller q.callerMem)) post) : ∃ fuel, execProgV2 ctx.entryProg fuel q post := by
  obtain ⟨k, steps⟩ := walk
  exact ⟨k, start valid steps⟩

set_option maxHeartbeats 300000 in
set_option maxRecDepth 4000 in
theorem answered (last stride width : Nat) (cm : CallerMemory)
    (hl : last < 2 ^ 64) (hs : stride < 2 ^ 64) (hw : width < 2 ^ 64)
    (hcm : validCallerMemory cm = true) :
    ∃ fuel, execProgV2 ctx.entryProg fuel
      { args := [num .isize last, num .isize stride, num .isize width], callerMem := cm }
      (fun out => out = .returned ⟨returned errors (answer last stride width), cm⟩) := by
  have h1 := num_ok (w := .isize) hl
  have h2 := num_ok (w := .isize) hs
  have h3 := num_ok (w := .isize) hw
  refine starts ⟨hcm, checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, h1,
    checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, h2,
    checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, h3, rfl⟩⟩⟩, rfl, rfl, rfl⟩ ?_
  refine Ends.step rfl ?_
  refine Ends.step rfl ?_
  refine Ends.step (use_step rfl h1 rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  refine Ends.step (use_step rfl h2 rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step (core_step (checked_mul hl hs) (checked_ok _)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  unfold checked answer
  cases Decidable.em (last * stride < 2 ^ 64) with
  | inr overflow =>
    simp only [ite_eq_right overflow]
    iterate 11 refine Ends.step rfl ?_
    exact Ends.done (evalStepV2_return_entry_ok hcm rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
  | inl hp =>
    simp only [ite_eq_left hp]
    have offset := num_ok (w := .isize) hp
    iterate 2 refine Ends.step (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step (evalStepV2_nop rfl rfl rfl) ?_
    refine Ends.step (assign_step
      (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    refine Ends.step (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step (use_step rfl offset rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl) ?_
    iterate 2 refine Ends.step (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step (use_step rfl offset rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step (use_step rfl h3 rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step (core_step (checked_add hp hw) (checked_ok _)
      rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    unfold checked
    cases Decidable.em (last * stride + width < 2 ^ 64) with
    | inr overflow =>
      simp only [ite_eq_right overflow]
      iterate 13 refine Ends.step rfl ?_
      exact Ends.done (evalStepV2_return_entry_ok hcm rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
    | inl room =>
      simp only [ite_eq_left room]
      have size := num_ok (w := .isize) room
      iterate 2 refine Ends.step (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl) ?_
      refine Ends.step (evalStepV2_nop rfl rfl rfl) ?_
      refine Ends.step (assign_step
        (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
      refine Ends.step rfl ?_
      refine Ends.step (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl) ?_
      refine Ends.step (use_step rfl size rfl rfl rfl rfl rfl rfl rfl rfl) ?_
      refine Ends.step (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl) ?_
      refine Ends.step (use_step rfl size rfl rfl rfl rfl rfl rfl rfl rfl) ?_
      refine Ends.step (assign_step
        (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok size rfl))
        (by exact fields_ok size rfl) rfl rfl rfl rfl rfl rfl rfl) ?_
      iterate 6 refine Ends.step rfl ?_
      exact Ends.done (evalStepV2_return_entry_ok hcm rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof
end
