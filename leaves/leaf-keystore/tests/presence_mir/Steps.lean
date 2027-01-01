module
prelude
public import Anneal.MirWp.ProofErgonomics
public import Calls
public import Captured

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev ctx : BodyCtx := ⟨Captured.program, 0, Captured.body_0⟩

theorem admitted : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2; decide

private theorem elapsed {n base : Nat} (h : n < intWidthModulus .i64) (le : base ≤ n) :
    evalBinOp .sub (num .i64 n) (num .i64 base) = .ok (num .i64 (n - base)) := by
  have hb := Nat.lt_of_le_of_lt le h
  have hr := Nat.lt_of_le_of_lt (Nat.sub_le n base) h
  unfold evalBinOp num
  dsimp only
  rw [num_int h, num_int hb]
  change evalArithOp .sub .i64 false (Int.ofNat n) (Int.ofNat base) = _
  unfold evalArithOp
  dsimp only [truncateScalar]
  have diff : Int.ofNat n - Int.ofNat base = Int.ofNat (n - base) := (Int.ofNat_sub le).symm
  simp only [Bool.false_and, Bool.and_false, Bool.false_eq_true, ite_false,
    show BinOp.sub.isUnchecked = false from rfl, show BinOp.sub.isOverflowing = false from rfl, diff,
    bv_ofInt (Nat.lt_of_lt_of_le hr (modulus_le .i64)), trunc_ofNat hr]

private theorem num_lt {w : IntWidth} {n c : Nat} (hn : n < intWidthModulus w) (hc : c < intWidthModulus w) :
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

private theorem subtract {bl : List MirTy} {l l1 l2 : List LocalSlot} {m : MemoryState}
    {vt : List VTableDesc} {a b : Operand} {n base : Nat} (h : n < intWidthModulus .i64) (le : base ≤ n)
    (hA : evalPrimitiveOperandV2 bl l m a = .ok (num .i64 n, l1, m))
    (hB : evalPrimitiveOperandV2 bl l1 m b = .ok (num .i64 base, l2, m)) :
    evalRvalueV2 bl l m (.int .i64 false) (.binaryOp .sub a b) vt =
      .ok (num .i64 (n - base), l2, m) := by
  unfold evalRvalueV2
  dsimp only
  rw [hA]
  dsimp only
  rw [hB]
  dsimp only
  rw [elapsed h le]

private theorem instant_ok {x y : Nat} (hx : x < intWidthModulus .i64)
    (hy : y < intWidthModulus .i64) : checkValV2 (instant x y) Captured.ty_0 = true :=
  checkValV2_struct_iff.mpr ⟨_, rfl, fields_ok (num_ok hx) (fields_ok (num_ok hy) rfl)⟩

macro "advance " t:term : tactic => `(tactic| refine Ends.step $t ?_)

set_option maxHeartbeats 5500000 in
set_option maxRecDepth 4000 in
theorem answered (a b c d : Nat) (cm : CallerMemory)
    (ha : a < intWidthModulus .i64) (hb : b < intWidthModulus .i64)
    (hc : c < intWidthModulus .i64) (hd : d < intWidthModulus .i64)
    (hCM : validCallerMemory cm = true) :
    ∃ fuel, execProgV2 ctx.entryProg fuel { args := [instant a b, instant c d], callerMem := cm }
      (fun o => o = .returned ⟨.bool (openAt a b c d), cm⟩) := by
  have limit : 900000 < intWidthModulus .i64 := by decide
  refine ran rfl admitted ⟨hCM, args_ok (instant_ok ha hb) (args_ok (instant_ok hc hd) rfl),
    rfl, rfl, rfl⟩ rfl ?_
  have closed (h : ¬(a ≤ c ∧ c < a + 900000 ∧ b ≤ d ∧ d < b + 900000)) :
      openAt a b c d = false := decide_eq_false h
  -- A rollback on either clock returns false before the first subtraction.
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (use_step rfl (num_ok ha) rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (use_step rfl (num_ok hc) rfl rfl rfl rfl rfl rfl rfl rfl)
  have wall := num_le ha hc
  cases Decidable.em (a ≤ c) with
  | inl wallForward =>
    rw [decide_eq_true wallForward] at wall
    advance (assign_step (bin_eval .le rfl rfl wall) rfl rfl rfl rfl rfl rfl rfl rfl)
    advance (evalStepV2_switchInt_bool rfl rfl rfl rfl rfl rfl rfl)
    advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
    advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
    advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
    advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
    advance (use_step rfl (num_ok hb) rfl rfl rfl rfl rfl rfl rfl rfl)
    advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
    advance (use_step rfl (num_ok hd) rfl rfl rfl rfl rfl rfl rfl rfl)
    have mono := num_le hb hd
    cases Decidable.em (b ≤ d) with
    | inl monoForward =>
      rw [decide_eq_true monoForward] at mono
      advance (assign_step (bin_eval .le rfl rfl mono) rfl rfl rfl rfl rfl rfl rfl rfl)
      advance (evalStepV2_switchInt_bool rfl rfl rfl rfl rfl rfl rfl)
      advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
      advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
      advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
      advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
      advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
      advance (use_step rfl (num_ok hc) rfl rfl rfl rfl rfl rfl rfl rfl)
      advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
      advance (use_step rfl (num_ok ha) rfl rfl rfl rfl rfl rfl rfl rfl)
      have span := Nat.lt_of_le_of_lt (Nat.sub_le c a) hc
      advance (assign_step (subtract hc wallForward rfl rfl) (num_ok span) rfl rfl rfl rfl rfl rfl rfl)
      advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
      advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
      have within := num_lt span limit
      cases Decidable.em (c - a < 900000) with
      | inl wallRecent =>
        rw [decide_eq_true wallRecent] at within
        advance (assign_step (bin_eval .lt rfl rfl within) rfl rfl rfl rfl rfl rfl rfl rfl)
        advance (evalStepV2_switchInt_bool rfl rfl rfl rfl rfl rfl rfl)
        advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
        advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
        advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
        advance (use_step rfl (num_ok hd) rfl rfl rfl rfl rfl rfl rfl rfl)
        advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
        advance (use_step rfl (num_ok hb) rfl rfl rfl rfl rfl rfl rfl rfl)
        have ticks := Nat.lt_of_le_of_lt (Nat.sub_le d b) hd
        advance (assign_step (subtract hd monoForward rfl rfl) (num_ok ticks) rfl rfl rfl rfl rfl rfl rfl)
        advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
        advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
        advance (assign_step (bin_eval .lt rfl rfl (num_lt ticks limit)) rfl rfl rfl rfl rfl rfl rfl rfl)
        have result : openAt a b c d = decide (d - b < 900000) := by
          apply Bool.eq_iff_iff.mpr
          simp only [openAt, decide_eq_true_iff]
          omega
        rw [result]
        repeat advance rfl
        exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
      | inr wallRecent =>
        rw [decide_eq_false wallRecent] at within
        rw [closed (by omega)]
        advance (assign_step (bin_eval .lt rfl rfl within) rfl rfl rfl rfl rfl rfl rfl rfl)
        repeat advance rfl
        exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
    | inr monoForward =>
      rw [decide_eq_false monoForward] at mono
      rw [closed (by omega)]
      advance (assign_step (bin_eval .le rfl rfl mono) rfl rfl rfl rfl rfl rfl rfl rfl)
      repeat advance rfl
      exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
  | inr wallForward =>
    rw [decide_eq_false wallForward] at wall
    rw [closed (by omega)]
    advance (assign_step (bin_eval .le rfl rfl wall) rfl rfl rfl rfl rfl rfl rfl rfl)
    repeat advance rfl
    exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
