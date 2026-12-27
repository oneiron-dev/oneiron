module
prelude
public import Decisions
public import Lemmas

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Division is unsigned. Four is nonzero, and even the largest quotient fits a u64. -/
private theorem quarter {w : Nat} (hw : w < intWidthModulus .i64) :
    evalBinOp .div (num .i64 w) (num .i64 4) = .ok (num .i64 (w / 4)) := by
  have h4 : 4 < intWidthModulus .i64 := by decide
  have hq := Nat.lt_of_le_of_lt (Nat.div_le_self w 4) hw
  unfold evalBinOp num
  dsimp only
  rw [num_int hw, num_int h4]
  change evalArithOp .div .i64 false (Int.ofNat w) (Int.ofNat 4) = _
  unfold evalArithOp
  dsimp only [intTdiv, truncateScalar]
  simp only [Bool.false_and, Bool.and_false, Bool.false_eq_true, ite_false,
    show BinOp.div.isUnchecked = false from rfl, show BinOp.div.isOverflowing = false from rfl,
    show (Int.ofNat 4 == (0 : Int)) = false from rfl]
  change Except.ok (Val.scalar ⟨.i64, false, truncateBits .i64 (bvOfInt 128 (Int.ofNat (w / 4)))⟩) = _
  rw [bv_ofInt (Nat.lt_of_lt_of_le hq (modulus_le .i64)), trunc_ofNat hq]

private theorem div_eval {bl : List MirTy} {l l1 l2 : List LocalSlot} {m : MemoryState}
    {vt : List VTableDesc} {a b : Operand} {w : Nat} (hw : w < intWidthModulus .i64)
    (hA : evalPrimitiveOperandV2 bl l m a = .ok (num .i64 w, l1, m))
    (hB : evalPrimitiveOperandV2 bl l1 m b = .ok (num .i64 4, l2, m)) :
    evalRvalueV2 bl l m (.int .i64 false) (.binaryOp .div a b) vt = .ok (num .i64 (w / 4), l2, m) := by
  unfold evalRvalueV2
  dsimp only
  rw [hA]
  dsimp only
  rw [hB]
  dsimp only
  rw [quarter hw]

macro "advance " t:term : tactic => `(tactic| refine execOutcomeStateV2_step $t ?_)

set_option maxHeartbeats 3500000 in
theorem answered (w m : Nat) (cm : CallerMemory) (hw : w < intWidthModulus .i64)
    (hm : m < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 25 { args := [num .i64 w, num .i64 m], callerMem := cm }
      (fun o => o = .returned ⟨num .i64 (reserve w m), cm⟩) := by
  have hq := Nat.lt_of_le_of_lt (Nat.div_le_self w 4) hw
  have test := num_eq hm (c := 0) (by decide)
  refine start ⟨hCM, checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, num_ok hw,
    checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, num_ok hm, rfl⟩⟩, rfl, rfl, rfl⟩ ?_
  advance rfl
  advance rfl
  advance (use_step rfl (num_ok hm) rfl rfl rfl rfl rfl rfl rfl rfl)
  cases eq : Nat.beq m 0 with
  | true =>
    rw [eq] at test
    rw [reserve, ite_eq_left (Nat.eq_of_beq_eq_true eq)]
    advance (assign_step (bin_eval .eq rfl rfl test) rfl rfl rfl rfl rfl rfl rfl rfl)
    advance rfl
    advance rfl
    advance rfl
    advance (use_step rfl (num_ok hw) rfl rfl rfl rfl rfl rfl rfl rfl)
    advance rfl
    advance rfl
    advance (assign_step (div_eval hw rfl rfl) (num_ok hq) rfl rfl rfl rfl rfl rfl rfl)
    repeat advance rfl
    exact execOutcomeStateV2_done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
  | false =>
    rw [eq] at test
    rw [reserve, ite_eq_right (Nat.ne_of_gt (pos_of_beq eq))]
    advance (assign_step (bin_eval .eq rfl rfl test) rfl rfl rfl rfl rfl rfl rfl rfl)
    advance rfl
    advance rfl
    advance rfl
    advance (use_step rfl (num_ok hm) rfl rfl rfl rfl rfl rfl rfl rfl)
    advance rfl
    advance rfl
    advance (use_step rfl (num_ok hw) rfl rfl rfl rfl rfl rfl rfl rfl)
    advance rfl
    advance rfl
    advance (assign_step (div_eval hw rfl rfl) (num_ok hq) rfl rfl rfl rfl rfl rfl rfl)
    advance rfl
    advance (core_step (min_call hm hq) (num_ok (Nat.lt_of_le_of_lt (Nat.min_le_left _ _) hm))
      rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)
    repeat advance rfl
    exact execOutcomeStateV2_done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
