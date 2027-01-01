module
prelude
public import Calls
public import Captured

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev ctx : BodyCtx := ⟨Captured.program, 0, Captured.body_0⟩

theorem admitted : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2
  decide

private theorem advance {m : MemoryState} {a b : Nat} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) :
    execCoreCallOpWithMemOutcome m (.numSaturatingAdd .i64 false)
      [(u64, num .i64 a), (u64, num .i64 b)] u64 =
        .ok (num .i64 (min (a + b) (2 ^ 64 - 1))) m := by
  have hS : saturateScalar .i64 false (Int.ofNat a + Int.ofNat b) =
      .ok ⟨.i64, false, BitVec.ofNat 128 (min (a + b) (2 ^ 64 - 1))⟩ := by
    unfold saturateScalar
    rw [show Int.ofNat a + Int.ofNat b = Int.ofNat (a + b) from rfl]
    cases Nat.lt_or_ge (a + b) (2 ^ 64) with
    | inl h =>
      rw [fits (w := .i64) h, Nat.min_eq_left (show a + b ≤ 2 ^ 64 - 1 by omega)]
      rfl
    | inr ge =>
      have ⟨_, hO⟩ := does_not_fit (w := .i64) (Nat.not_lt_of_ge ge) (sum_lt ha hb)
      rw [hO, Nat.min_eq_right (show 2 ^ 64 - 1 ≤ a + b by omega)]
      rfl
  change CoreCallOutcome.ofExcept (match saturateScalar .i64 false
    (decodeScalar ⟨.i64, false, BitVec.ofNat 128 a⟩ + decodeScalar ⟨.i64, false, BitVec.ofNat 128 b⟩) with
    | .error k => (.error k : Except FaultKind (Val × MemoryState))
    | .ok sv => .ok (.scalar sv, m)) = _
  rw [num_int (w := .i64) ha, num_int (w := .i64) hb, hS]
  rfl

private theorem later {m : MemoryState} {a b : Nat}
    (ha : a < intWidthModulus .i64) (hb : b < intWidthModulus .i64) :
    execCoreCallOpWithMemOutcome m (.cmpMax .i64 false)
      [(u64, num .i64 a), (u64, num .i64 b)] u64 = .ok (num .i64 (max a b)) m := by
  change CoreCallOutcome.ofExcept
    (if decide (decodeScalar ⟨.i64, false, BitVec.ofNat 128 b⟩ <
        decodeScalar ⟨.i64, false, BitVec.ofNat 128 a⟩) then
      Except.ok (num .i64 a, m) else Except.ok (num .i64 b, m)) = _
  rw [num_int ha, num_int hb]
  split
  · rename_i h
    rw [Nat.max_eq_left (Nat.le_of_lt (Int.ofNat_lt.mp (of_decide_eq_true h)))]
    rfl
  · rename_i h
    rw [Nat.max_eq_right (Nat.le_of_not_gt (fun lt => h (decide_eq_true (Int.ofNat_lt.mpr lt))))]
    rfl

set_option maxHeartbeats 4000000 in
theorem answered {o n d : Nat} {cm : CallerMemory} (ho : o < intWidthModulus .i64)
    (hn : n < intWidthModulus .i64) (hd : d < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k { args := [num .i64 o, num .i64 n, num .i64 d], callerMem := cm }
      (fun out => out = .returned ⟨num .i64 (renewal o n d), cm⟩) := by
  have hs : min (n + d) (2 ^ 64 - 1) < intWidthModulus .i64 :=
    Nat.lt_of_le_of_lt (Nat.min_le_right _ _) (by decide)
  have hm := Nat.max_lt.mpr ⟨ho, hs⟩
  have h : renewal o n d = max o (min (n + d) (2 ^ 64 - 1)) := by
    change o < 2 ^ 64 at ho
    unfold renewal
    omega
  rw [h]
  refine ran rfl admitted
    ⟨hCM, args_ok (num_ok ho) (args_ok (num_ok hn) (args_ok (num_ok hd) rfl)), rfl, rfl, rfl⟩ rfl ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (use_step rfl (num_ok ho) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (use_step rfl (num_ok hn) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (use_step rfl (num_ok hd) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step (core_step (advance hn hd) (num_ok hs)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (core_step (later ho hs) (num_ok hm)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof
end
