module
prelude
public import Calls
public import Captured

@[expose] public section

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

def factor (n : Nat) : Nat := if n < 64 then 2 ^ n else 2 ^ 64 - 1

theorem factor_fits (n : Nat) : factor n < 2 ^ 64 := by
  unfold factor
  split
  · exact Nat.pow_lt_pow_right (by decide) (by assumption)
  · decide

/-- For any representable cap, saturation commutes with applying the cap.
This also covers zero first delay, even for a shift greater than 63. -/
theorem delay_eq {f a c : Nat} (hc : c < 2 ^ 64) :
    min (min (a * factor (f - 1)) (2 ^ 64 - 1)) c = delay f a c := by
  rw [Nat.min_assoc, Nat.min_eq_right (show c ≤ 2 ^ 64 - 1 by omega)]
  unfold factor delay
  split
  · rfl
  next h =>
    cases Nat.eq_zero_or_pos a with
    | inl ha => rw [ha, Nat.zero_mul, Nat.zero_mul]
    | inr ha =>
      have h₁ : c ≤ a * (2 ^ 64 - 1) :=
        Nat.le_trans (by omega) (Nat.le_mul_of_pos_left _ ha)
      have h₂ : c ≤ a * 2 ^ (f - 1) :=
        Nat.le_trans (Nat.le_of_lt hc) (Nat.le_trans (Nat.pow_le_pow_right (by decide) (by omega))
          (Nat.le_mul_of_pos_left _ ha))
      rw [Nat.min_eq_right h₁, Nat.min_eq_right h₂]

theorem predecessor {m : MemoryState} {f : Nat} (hf : f < 2 ^ 32) :
    execCoreCallOpWithMemOutcome m (.numSaturatingSub .i32 false)
      [(.int .i32 false, num .i32 f), (.int .i32 false, num .i32 1)]
      (.int .i32 false) = .ok (num .i32 (f - 1)) m := by
  have hS : saturateScalar .i32 false (Int.ofNat f - 1) = .ok ⟨.i32, false, BitVec.ofNat 128 (f - 1)⟩ := by
    cases f with
    | zero => rfl
    | succ n =>
      unfold saturateScalar
      rw [show Int.ofNat (n + 1) - 1 = Int.ofNat n from (Int.ofNat_sub (Nat.succ_pos n)).symm, fits (w := .i32) (Nat.lt_of_succ_lt hf)]
      rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numSaturatingSub .i32 false) _ _) = _
  change CoreCallOutcome.ofExcept (match saturateScalar .i32 false
    (decodeScalar ⟨.i32, false, BitVec.ofNat 128 f⟩ - 1) with
      | .error k => (.error k : Except FaultKind (Val × MemoryState))
      | .ok sv => .ok (.scalar sv, m)) = _
  rw [num_int (w := .i32) hf, hS]
  rfl

theorem cappedProduct {m : MemoryState} {a b : Nat} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) :
    execCoreCallOpWithMemOutcome m (.numSaturatingMul .i64 false)
      [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)]
      (.int .i64 false) = .ok (num .i64 (min (a * b) (2 ^ 64 - 1))) m := by
  have hS : saturateScalar .i64 false (Int.ofNat a * Int.ofNat b) =
      .ok ⟨.i64, false, BitVec.ofNat 128 (min (a * b) (2 ^ 64 - 1))⟩ := by
    unfold saturateScalar
    rw [show Int.ofNat a * Int.ofNat b = Int.ofNat (a * b) from rfl]
    cases Nat.lt_or_ge (a * b) (2 ^ 64) with
    | inl h =>
      rw [fits (w := .i64) h, Nat.min_eq_left (show a * b ≤ 2 ^ 64 - 1 by omega)]
      rfl
    | inr h =>
      have ⟨_, ho⟩ := does_not_fit (w := .i64) (Nat.not_lt_of_ge h) (product_lt ha hb)
      rw [ho, Nat.min_eq_right (show 2 ^ 64 - 1 ≤ a * b by omega)]
      rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numSaturatingMul .i64 false) _ _) = _
  change CoreCallOutcome.ofExcept (match saturateScalar .i64 false
    (decodeScalar ⟨.i64, false, BitVec.ofNat 128 a⟩ * decodeScalar ⟨.i64, false, BitVec.ofNat 128 b⟩) with
      | .error k => (.error k : Except FaultKind (Val × MemoryState))
      | .ok sv => .ok (.scalar sv, m)) = _
  rw [num_int (w := .i64) ha, num_int (w := .i64) hb, hS]
  rfl

theorem shift_one {n : Nat} (h : n < 64) :
    evalShiftOp .shl .i64 false 1 (Int.ofNat n) = .ok (num .i64 (2 ^ n)) := by
  have hfit : 2 ^ n < intWidthModulus .i64 := Nat.pow_lt_pow_right (by decide) h
  have hshift : intShiftLeft 1 n = Int.ofNat (2 ^ n) := by
    change Int.ofNat (1 <<< n) = _
    rw [Nat.shiftLeft_eq, Nat.one_mul]
  have hmod : intEmod (Int.ofNat n) (Int.ofNat IntWidth.i64.bitWidth) = Int.ofNat n :=
    congrArg Int.ofNat (Nat.mod_eq_of_lt h)
  unfold evalShiftOp
  rw [hmod]
  dsimp only
  rw [show (Int.ofNat n).toNat = n from rfl, hshift]
  unfold truncateScalar
  dsimp only
  rw [ite_false' (by rfl), bv_ofInt (Nat.lt_of_lt_of_le hfit (modulus_le _)), trunc_ofNat hfit]
  rw [bne_self_eq_false (Int.ofNat n)]
  rfl

def shifted (n : Nat) : Val :=
  .optionVal (if n < 64 then some (num .i64 (factor n)) else none)

theorem checked_shift {m : MemoryState} {n : Nat} (hn : n < 2 ^ 32) :
    execCoreCallOpWithMemOutcome m (.numCheckedShl .i64 false)
      [(.int .i64 false, num .i64 1), (.int .i32 false, num .i32 n)]
      (.option (.int .i64 false)) = .ok (shifted n) m := by
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numCheckedShl .i64 false) _ _) = _
  change CoreCallOutcome.ofExcept (if !(Nat.blt (truncateBits .i32 (BitVec.ofNat 128 n)).toNat 64)
    then .ok (.optionVal none, m)
    else match evalShiftOp .shl .i64 false 1 (Int.ofNat (truncateBits .i32 (BitVec.ofNat 128 n)).toNat) with
      | .error k => (.error k : Except FaultKind (Val × MemoryState))
      | .ok res => .ok (.optionVal (some res), m)) = _
  rw [num_bits (w := .i32) hn]
  unfold shifted
  cases Nat.lt_or_ge n 64 with
  | inl h =>
    rw [show Nat.blt n 64 = true from Nat.ble_eq_true_of_le h, shift_one h, ite_eq_left h]
    unfold factor
    rw [ite_eq_left h]
    rfl
  | inr h =>
    have hfalse : Nat.blt n 64 = false := by
      cases e : Nat.blt n 64 with
      | false => rfl
      | true => exact absurd (Nat.le_of_ble_eq_true e) (Nat.not_lt_of_ge h)
    rw [hfalse, ite_eq_right (Nat.not_lt_of_ge h)]
    rfl

theorem shifted_ok (n : Nat) :
    checkValV2 (shifted n) (.option u64) = true := by
  unfold shifted
  split
  · exact some_ok (num_ok (w := .i64) (factor_fits n))
  · rfl

abbrev at_ (d : DefId) (body : Body) : BodyCtx := ⟨Captured.program, d, body⟩

noncomputable abbrev entry (d : DefId) (body : Body) (args : List Val) (cm : CallerMemory) : State :=
  stateV2 (frameV2 d 0 0 (initLocalsLoop body args 0 body.locals)) cm (entryMemoryWithCaller cm)

set_option maxHeartbeats 5000000 in
set_option maxRecDepth 4000 in
theorem walk {f a c : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (hf : f < intWidthModulus .i32) (ha : a < intWidthModulus .i64) (hc : c < intWidthModulus .i64) :
    Ends (at_ 0 Captured.body_0).entryProg
      (entry 0 Captured.body_0 [num .i32 f, num .i64 a, num .i64 c] cm)
      (fun out => out = .returned ⟨num .i64 (delay f a c), cm⟩) := by
  rw [← delay_eq hc]
  have hs : f - 1 < intWidthModulus .i32 := Nat.lt_of_le_of_lt (Nat.sub_le f 1) hf
  have hfactor : factor (f - 1) < intWidthModulus .i64 := factor_fits _
  refine Ends.step rfl ?_
  refine Ends.step rfl ?_
  refine Ends.step rfl ?_
  refine Ends.step rfl ?_
  refine Ends.step (assign_step (use_eval rfl rfl) (by exact num_ok hf) rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step (core_step (predecessor hf) (by exact num_ok hs)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  refine Ends.step (core_step (checked_shift hs) (by exact shifted_ok _)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  -- The compiler captures Option::unwrap_or as a second body.
  cases Nat.lt_or_ge (f - 1) 64
  case' inl h =>
    unfold shifted
    rw [ite_eq_left h]
    refine Ends.step (call_step (by exact args_ok (some_ok (num_ok hfactor)) rfl)
      rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl
      (fun h => by cases h) rfl rfl rfl rfl rfl) ?_
    refine Ends.step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩)
      (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl) ?_
  case' inr h =>
    have high : factor (f - 1) = 18446744073709551615 := by
      unfold factor
      rw [ite_eq_right (Nat.not_lt_of_ge h)]
    unfold shifted
    rw [ite_eq_right (Nat.not_lt_of_ge h)]
    rw [high] at hfactor ⊢
    refine Ends.step (call_step rfl
      rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl
      (fun h => by cases h) rfl rfl rfl rfl rfl) ?_
    refine Ends.step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩)
      (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl) ?_
  all_goals
    refine Ends.step rfl ?_
    refine Ends.step (assign_in (use_eval rfl rfl) (by exact num_ok hfactor) rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    refine Ends.step (ret_step rfl (by exact num_ok hfactor)
      rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    refine Ends.step rfl ?_
    refine Ends.step rfl ?_
    refine Ends.step (assign_step (use_eval rfl rfl) (by exact num_ok ha) rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    refine Ends.step (assign_step (use_eval rfl rfl) (by exact num_ok hfactor) rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step (core_step (cappedProduct ha hfactor)
      (by exact num_ok (w := .i64) (Nat.lt_of_le_of_lt (Nat.min_le_right _ _) (by decide)))
      rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    refine Ends.step rfl ?_
    refine Ends.step rfl ?_
    refine Ends.step (assign_step (use_eval rfl rfl) (by exact num_ok hc) rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step (core_step
      (min_call (Nat.lt_of_le_of_lt (Nat.min_le_right _ _) (by decide)) hc)
      (by exact num_ok (w := .i64) (Nat.lt_of_le_of_lt (Nat.min_le_right _ _) hc))
      rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    refine Ends.step rfl ?_
    refine Ends.step rfl ?_
    exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
