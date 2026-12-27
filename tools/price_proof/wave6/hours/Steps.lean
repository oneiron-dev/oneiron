module
prelude
public import Compare

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Evaluate the unequal-endpoints test and, when needed, the start limit. -/
macro "distinctStep " valid:term:max x:term:max y:term:max ne:term:max : tactic => `(tactic| (
  unfold execProg
  rw [initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted $valid]
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step rfl ?_
  loadNum $x
  refine stepV1_exec_step rfl ?_
  loadNum $y
  refine stepV1_exec_step (binary (ty := .bool) $ne rfl rfl rfl rfl rfl rfl rfl rfl) ?_))

macro "startStep " x:term:max lt:term:max : tactic => `(tactic| (
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step rfl ?_
  loadNum $x
  refine stepV1_exec_step (binary (ty := .bool) $lt rfl rfl rfl rfl rfl rfl rfl rfl) ?_))

set_option maxHeartbeats 1000000 in
theorem answered (a b : Nat) (ha : a < 256) (hb : b < 256) :
    execProg program 23 { args := [num .i8 a, num .i8 b] } (fun o => o = .returned ⟨.bool (named a b), ⟨[]⟩⟩) := by
  have x : a < intWidthModulus .i8 := ha
  have y : b < intWidthModulus .i8 := hb
  have day : 24 < intWidthModulus .i8 := by decide
  have hv : ValidEntryArgs Captured.body_0 [num .i8 a, num .i8 b] :=
    checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, fits_num x,
      checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, fits_num y, rfl⟩⟩
  have ntest := num_ne x y
  have atest := num_lt x day
  have btest := num_le y day
  cases Decidable.em (a ≠ b) with
  | inl ne =>
    rw [decide_eq_true ne] at ntest
    cases Decidable.em (a < 24) with
    | inl early =>
      rw [decide_eq_true early] at atest
      have out : named a b = decide (b ≤ 24) := by simp [named, ne, early]
      rw [out]
      distinctStep hv x y ntest
      startStep x atest
      refine stepV1_exec_step rfl ?_
      refine stepV1_exec_step rfl ?_
      refine stepV1_exec_step rfl ?_
      loadNum y
      refine stepV1_exec_step (binary (ty := .bool) btest rfl rfl rfl rfl rfl rfl rfl rfl) ?_
      rfl
    | inr early =>
      rw [decide_eq_false early] at atest
      have out : named a b = false := by simp [named, early]
      rw [out]
      distinctStep hv x y ntest
      startStep x atest
      rfl
  | inr ne =>
    rw [decide_eq_false ne] at ntest
    have out : named a b = false := by simp [named, ne]
    rw [out]
    distinctStep hv x y ntest
    rfl

end Proof

end
