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

private theorem max_call {m : MemoryState} {a b : Nat}
    (ha : a < intWidthModulus .i64) (hb : b < intWidthModulus .i64) :
    execCoreCallOpWithMemOutcome m (.cmpMax .i64 false)
      [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)]
      (.int .i64 false) = .ok (num .i64 (max a b)) m := by
  have hE : execCoreContractOpInfallible m (.cmpMax .i64 false)
      [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)]
      (.int .i64 false) = .ok (num .i64 (max a b), m) := by
    change (if decide (decodeScalar ⟨.i64, false, BitVec.ofNat 128 b⟩ <
        decodeScalar ⟨.i64, false, BitVec.ofNat 128 a⟩) then
      Except.ok (Val.scalar ⟨.i64, false, BitVec.ofNat 128 a⟩, m)
      else Except.ok (Val.scalar ⟨.i64, false, BitVec.ofNat 128 b⟩, m)) = _
    rw [num_int ha, num_int hb]
    cases Nat.lt_or_ge b a with
    | inl h =>
      rw [show decide (Int.ofNat b < Int.ofNat a) = true from decide_eq_true (Int.ofNat_lt.mpr h),
        show max a b = a from Nat.max_eq_left (Nat.le_of_lt h)]
      rfl
    | inr h =>
      rw [show decide (Int.ofNat b < Int.ofNat a) = false from
        decide_eq_false (fun lt => absurd (Int.ofNat_lt.mp lt) (Nat.not_lt_of_ge h)),
        show max a b = b from Nat.max_eq_right h]
      rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.cmpMax .i64 false) _ _) = _
  rw [hE]
  rfl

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
      (fun o => o = .returned ⟨num .i64 (wait a b c d), cm⟩) := by
  have limit : 900000 < intWidthModulus .i64 := by decide
  refine ran rfl admitted ⟨hCM, args_ok (instant_ok ha hb) (args_ok (instant_ok hc hd) rfl),
    rfl, rfl, rfl⟩ rfl ?_
  have wall := Nat.lt_of_le_of_lt (Nat.sub_le c a) hc
  have mono := Nat.lt_of_le_of_lt (Nat.sub_le d b) hd
  have elapsed : max (c - a) (d - b) < intWidthModulus .i64 := by omega
  have remaining := Nat.lt_of_le_of_lt (Nat.sub_le 900000 (max (c - a) (d - b))) limit
  have countdown : wait a b c d = 900000 - max (c - a) (d - b) := by
    unfold wait
    omega
  rw [countdown]
  -- The two saturated elapsed times.
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (use_step rfl (num_ok hc) rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (use_step rfl (num_ok ha) rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (core_step (sub_call hc ha) (num_ok wall)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (use_step rfl (num_ok hd) rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (use_step rfl (num_ok hb) rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (core_step (sub_call hd hb) (num_ok mono)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
  -- A fixed fifteen-minute limit, independent of argument magnitudes.
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (assign_step (v := num .i64 900000) (by rfl) (num_ok limit) rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (use_step rfl (num_ok wall) rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageLive rfl rfl rfl rfl rfl rfl rfl)
  advance (use_step rfl (num_ok mono) rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (core_step (max_call wall mono) (num_ok elapsed)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
  advance (core_step (sub_call limit elapsed) (num_ok remaining)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
  advance (evalStepV2_storageDead rfl rfl rfl rfl rfl rfl rfl)
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
