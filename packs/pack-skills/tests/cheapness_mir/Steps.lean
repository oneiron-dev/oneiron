module
prelude
public import Anneal.MirWp.ProofErgonomics
public import Calls
public import Captured

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem monotone_cost (a b : Nat) (h : a ≤ b) : score b ≤ score a :=
  (Nat.le_div_iff_mul_le (show 0 < 3600000 + a by omega)).2
    (Nat.le_trans (Nat.mul_le_mul_left _ (Nat.add_le_add_left h 3600000))
      (Nat.div_mul_le_self 3600000000000 (3600000 + b)))

theorem bounded (ms : Nat) : score ms ≤ 1000000 :=
  Nat.le_trans (monotone_cost 0 ms (Nat.zero_le ms)) (by decide)

private theorem quotient {ms : Nat} (h : ms < intWidthModulus .i64) :
    evalBinOp .div (num .i128 3600000000000) (num .i128 (3600000 + ms)) =
      .ok (num .i128 (score ms)) := by
  have denom : 3600000 + ms < intWidthModulus .i128 := sum_lt (by decide) h
  have small : score ms < intWidthModulus .i128 := Nat.lt_of_le_of_lt (bounded ms) (by decide)
  have positive : (Int.ofNat (3600000 + ms) == (0 : Int)) = false :=
    beq_eq_false_iff_ne.mpr (fun e => Nat.ne_of_gt (show 0 < 3600000 + ms by omega) (Int.ofNat_inj.mp e))
  unfold evalBinOp num
  dsimp only
  rw [num_int (show 3600000000000 < intWidthModulus .i128 by decide), num_int denom]
  change evalArithOp .div .i128 false (Int.ofNat 3600000000000) (Int.ofNat (3600000 + ms)) = _
  unfold evalArithOp
  dsimp only [intTdiv, truncateScalar]
  simp only [positive, Bool.false_and, Bool.and_false, Bool.false_eq_true, ite_false,
    show BinOp.div.isUnchecked = false from rfl, show BinOp.div.isOverflowing = false from rfl]
  change Except.ok (Val.scalar ⟨.i128, false, truncateBits .i128 (bvOfInt 128 (Int.ofNat (score ms)))⟩) = _
  rw [bv_ofInt small, trunc_ofNat small]

private theorem denominator {ms : Nat} (h : ms < intWidthModulus .i64) :
    evalBinOp .add (num .i128 3600000) (num .i128 ms) = .ok (num .i128 (3600000 + ms)) := by
  have small : ms < intWidthModulus .i128 := Nat.lt_trans h (by decide)
  have fits : 3600000 + ms < intWidthModulus .i128 := sum_lt (by decide) h
  unfold evalBinOp num
  dsimp only
  rw [num_int (show 3600000 < intWidthModulus .i128 by decide), num_int small]
  change evalArithOp .add .i128 false (Int.ofNat 3600000) (Int.ofNat ms) = _
  unfold evalArithOp
  dsimp only [truncateScalar]
  simp only [Bool.false_and, Bool.and_false, Bool.false_eq_true, ite_false,
    show BinOp.add.isUnchecked = false from rfl, show BinOp.add.isOverflowing = false from rfl]
  change Except.ok (Val.scalar ⟨.i128, false, truncateBits .i128 (bvOfInt 128 (Int.ofNat (3600000 + ms)))⟩) = _
  rw [bv_ofInt fits, trunc_ofNat fits]

private theorem arithmetic {bl : List MirTy} {l l1 l2 : List LocalSlot} {m : MemoryState}
    {vt : List VTableDesc} {a b : Operand} {x y v : Val} {op : BinOp}
    (which : op = .add ∨ op = .div) (value : evalBinOp op x y = .ok v)
    (left : evalPrimitiveOperandV2 bl l m a = .ok (x, l1, m))
    (right : evalPrimitiveOperandV2 bl l1 m b = .ok (y, l2, m)) :
    evalRvalueV2 bl l m (.int .i128 false) (.binaryOp op a b) vt = .ok (v, l2, m) := by
  rcases which with rfl | rfl <;>
    (unfold evalRvalueV2
     dsimp only
     rw [left]
     dsimp only
     rw [right]
     dsimp only
     rw [value])

abbrev ctx : BodyCtx := ⟨Captured.program, 0, Captured.body_0⟩

theorem admitted : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2
  decide

set_option maxHeartbeats 4000000 in
theorem answered {ms : Nat} {cm : CallerMemory} (h : ms < intWidthModulus .i64)
    (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k { args := [num .i64 ms], callerMem := cm }
      (fun out => out = .returned ⟨num .i32 (score ms), cm⟩) := by
  have wide : ms < intWidthModulus .i128 := Nat.lt_trans h (by decide)
  have sum : 3600000 + ms < intWidthModulus .i128 := sum_lt (by decide) h
  have narrow : score ms < intWidthModulus .i32 := Nat.lt_of_le_of_lt (bounded ms) (by decide)
  have fit : score ms < intWidthModulus .i128 := Nat.lt_trans narrow (by decide)
  have test := num_eq sum (c := 0) (by decide)
  have nz : Nat.beq (3600000 + ms) 0 = false := by
    cases e : Nat.beq (3600000 + ms) 0 with
    | false => rfl
    | true => have := Nat.eq_of_beq_eq_true e; omega
  rw [nz] at test
  refine ran rfl admitted ⟨hCM, args_ok (num_ok h) rfl, rfl, rfl, rfl⟩ rfl ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (use_step rfl (num_ok h) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step (core_step (widen_call h wide) (num_ok wide)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (assign_step (arithmetic (.inl rfl) (denominator h) rfl rfl)
    (num_ok sum) rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  refine Ends.step (assign_step (k := 7) (bin_eval .eq rfl rfl test) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (assign_step (arithmetic (.inr rfl) (quotient h) rfl rfl)
    (num_ok fit) rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (assign_step (cast_eval fit narrow rfl rfl)
    (num_ok narrow) rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
