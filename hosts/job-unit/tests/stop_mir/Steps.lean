module
prelude
public import Anneal.MirWp.Scalars
public import Calls
public import Captured

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev ctx : BodyCtx := ⟨Captured.program, 0, Captured.body_0⟩

theorem admitted : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2; decide

private theorem eighth {n : Nat} (hn : n < intWidthModulus .i64) :
    evalBinOp .div (num .i64 n) (num .i64 8) = .ok (num .i64 (n / 8)) := by
  have hq := Nat.lt_of_le_of_lt (Nat.div_le_self n 8) hn
  unfold evalBinOp num
  dsimp only
  rw [num_int hn]
  change evalArithOp .div .i64 false (Int.ofNat n) (Int.ofNat 8) = _
  unfold evalArithOp
  dsimp only [intTdiv, truncateScalar]
  simp only [Bool.false_and, Bool.and_false, Bool.false_eq_true, ite_false,
    show BinOp.div.isUnchecked = false from rfl, show BinOp.div.isOverflowing = false from rfl,
    show (Int.ofNat 8 == (0 : Int)) = false from rfl]
  change Except.ok (Val.scalar ⟨.i64, false, truncateBits .i64 (bvOfInt 128 (Int.ofNat (n / 8)))⟩) = _
  rw [bv_ofInt (Nat.lt_of_lt_of_le hq (modulus_le .i64)), trunc_ofNat hq]

private theorem bounded {m : MemoryState} {n : Nat} (hn : n < intWidthModulus .i64) :
    execCoreCallOpWithMemOutcome m (.cmpMax .i64 false)
      [(u64, num .i64 n), (u64, num .i64 1)] u64 = .ok (num .i64 (max n 1)) m := by
  change CoreCallOutcome.ofExcept
    (if decide (Int.ofNat 1 < decodeScalar ⟨.i64, false, BitVec.ofNat 128 n⟩) then
      Except.ok (num .i64 n, m) else Except.ok (num .i64 1, m)) = _
  rw [num_int hn]
  split
  · rename_i h
    rw [Nat.max_eq_left (Nat.le_of_lt (Int.ofNat_lt.mp (of_decide_eq_true h)))]
    rfl
  · rename_i h
    rw [Nat.max_eq_right (Nat.le_of_not_gt (fun lt => h (decide_eq_true (Int.ofNat_lt.mpr lt))))]
    rfl

private theorem triple {n : Nat} (hn : n < intWidthModulus .i64) (ht : 3 * n < intWidthModulus .i64) :
    evalBinOp .mul (num .i64 3) (num .i64 n) = .ok (num .i64 (3 * n)) := by
  have h : (BitVec.ofNat 128 n).toNat = n :=
    Nat.mod_eq_of_lt (Nat.lt_of_lt_of_le hn (modulus_le .i64))
  unfold num
  rw [evalBinOp_mul_unsigned_eq .i64 (by decide) (by rwa [h]), h]
  change Except.ok (Val.scalar ⟨.i64, false,
    BitVec.ofNat 128 ((3 * n) % intWidthModulus .i64)⟩) = _
  rw [Nat.mod_eq_of_lt ht]

private theorem arithmetic {bl : List MirTy} {l l1 l2 : List LocalSlot} {m : MemoryState}
    {vt : List VTableDesc} {a b : Operand} {op : BinOp} {x y v : Val}
    (case : op = .div ∨ op = .mul) (ha : evalPrimitiveOperandV2 bl l m a = .ok (x, l1, m))
    (hb : evalPrimitiveOperandV2 bl l1 m b = .ok (y, l2, m)) (ev : evalBinOp op x y = .ok v) :
    evalRvalueV2 bl l m u64 (.binaryOp op a b) vt = .ok (v, l2, m) := by
  rcases case with rfl | rfl <;>
    (unfold evalRvalueV2
     dsimp only
     rw [ha]
     dsimp only
     rw [hb]
     dsimp only
     rw [ev])

set_option maxHeartbeats 5000000 in
set_option maxRecDepth 4000 in
theorem answered (g : Nat) (cm : CallerMemory) (hg : g < intWidthModulus .i64)
    (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 ctx.entryProg k { args := [num .i64 g], callerMem := cm }
      (fun o => o = .returned ⟨.tuple [num .i64 (min (g / 8) 50),
        num .i64 (max (g - 3 * min (g / 8) 50) 1)], cm⟩) := by
  have hq := Nat.lt_of_le_of_lt (Nat.div_le_self g 8) hg
  have hc : 50 < intWidthModulus .i64 := by decide
  have hm := Nat.lt_of_le_of_lt (Nat.min_le_right (g / 8) 50) hc
  have ht : 3 * min (g / 8) 50 < intWidthModulus .i64 := by
    have : 150 < intWidthModulus .i64 := by decide
    omega
  have hs := Nat.lt_of_le_of_lt (Nat.sub_le g (3 * min (g / 8) 50)) hg
  have hb : max (g - 3 * min (g / 8) 50) 1 < intWidthModulus .i64 := by omega
  have fields := fields_ok (num_ok hm) (fields_ok (num_ok hb) (vs := []) (tys := []) rfl)
  refine ran rfl admitted ⟨hCM, args_ok (num_ok hg) rfl, rfl, rfl, rfl⟩ rfl ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (use_step rfl (num_ok hg) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (assign_step (arithmetic (.inl rfl) rfl rfl (eighth hg))
    (num_ok hq) rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  refine Ends.step (core_step (min_call hq hc) (num_ok hm)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (use_step rfl (num_ok hm) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (use_step rfl (num_ok hg) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (use_step rfl (num_ok hm) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step (assign_step (arithmetic (.inr rfl) rfl rfl (triple hm ht))
    (num_ok ht) rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  refine Ends.step (core_step (sub_call hg ht) (num_ok hs)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  refine Ends.step (core_step (bounded hs) (num_ok hb)
    rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine Ends.step rfl ?_
  refine Ends.step (assign_step (struct_eval rfl rfl rfl rfl (by exact fields))
    (by exact fields) rfl rfl rfl rfl rfl rfl rfl) ?_
  repeat refine Ends.step rfl ?_
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
