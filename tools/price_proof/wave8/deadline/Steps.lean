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

/-- A u64 sum always fits the contract's 128-bit intermediate value.
Only overflow of the destination width causes saturation. -/
theorem advance {m : MemoryState} {a b : Nat} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) :
    execCoreCallOpWithMemOutcome m (.numSaturatingAdd .i64 false)
      [(u64, num .i64 a), (u64, num .i64 b)] u64 = .ok (num .i64 (deadline a b)) m := by
  have hS : saturateScalar .i64 false (Int.ofNat a + Int.ofNat b) =
      .ok ⟨.i64, false, BitVec.ofNat 128 (deadline a b)⟩ := by
    unfold saturateScalar deadline
    rw [show Int.ofNat a + Int.ofNat b = Int.ofNat (a + b) from rfl]
    cases Nat.lt_or_ge (a + b) (2 ^ 64) with
    | inl h =>
      rw [fits (w := .i64) h, if_pos h]
      rfl
    | inr ge =>
      have h : ¬ a + b < 2 ^ 64 := Nat.not_lt_of_ge ge
      have ⟨s, hO⟩ := does_not_fit (w := .i64) h (sum_lt ha hb)
      rw [hO, if_neg h]
      rfl
  have hE : execCoreContractOpInfallible m (.numSaturatingAdd .i64 false)
      [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)] (.int .i64 false) = .ok (num .i64 (deadline a b), m) := by
    change (match saturateScalar .i64 false (decodeScalar ⟨.i64, false, BitVec.ofNat 128 a⟩ + decodeScalar ⟨.i64, false, BitVec.ofNat 128 b⟩) with
      | .error k => (.error k : Except FaultKind (Val × MemoryState))
      | .ok sv => .ok (.scalar sv, m)) = _
    rw [num_int (w := .i64) ha, num_int (w := .i64) hb, hS]
    rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numSaturatingAdd .i64 false) _ _) = _
  rw [hE]
  rfl

set_option maxHeartbeats 4000000 in
theorem answered (x y : Nat) (cm : CallerMemory) (hx : x < intWidthModulus .i64) (hy : y < intWidthModulus .i64)
    (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k { args := [.tuple [num .i64 x], num .i64 y], callerMem := cm }
      (fun o => o = .returned ⟨.tuple [num .i64 (deadline x y)], cm⟩) := by
  have xOk := num_ok hx
  have yOk := num_ok hy
  have tx : checkValV2 (.tuple [num .i64 x]) Captured.ty_0 = true :=
    fields_ok xOk (tys := []) (vs := []) rfl
  have bound : deadline x y < 2 ^ 64 := by
    unfold deadline
    split <;> first | assumption | decide
  have ok := num_ok (w := .i64) bound
  have fields := fields_ok ok (tys := []) (vs := []) rfl
  refine ran rfl admitted ⟨hCM, args_ok tx (args_ok yOk rfl), rfl, rfl, rfl⟩ rfl ?_
  refine Ends.step rfl ?_
  refine Ends.step rfl ?_
  refine Ends.step (assign_step (use_eval rfl rfl) xOk rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  refine Ends.step (assign_step (use_eval rfl rfl) yOk rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step (core_step (advance hx hy) ok rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  refine Ends.step rfl ?_
  refine Ends.step (assign_step (struct_eval rfl rfl rfl rfl (by exact fields)) (by exact fields) rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
