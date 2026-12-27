module
prelude
public import Scalar

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Scalar domain and unsigned comparisons, including usize on the pinned target. -/
theorem trunc_ofNat {w : IntWidth} {n : Nat} (h : n < intWidthModulus w) :
    truncateBits w (BitVec.ofNat 128 n) = BitVec.ofNat 128 n := by
  apply truncateBits_of_toNat_lt
  exact Nat.lt_of_le_of_lt (Nat.mod_le _ _) h

theorem fits_num {w : IntWidth} {n : Nat} (h : n < intWidthModulus w) :
    checkVal (num w n) (.int w false) = true := checkVal_int_iff.mpr ⟨_, rfl, trunc_ofNat h⟩

theorem modulus_le (w : IntWidth) : intWidthModulus w ≤ 2 ^ 128 := by cases w <;> decide

theorem num_bits {w : IntWidth} {n : Nat} (h : n < intWidthModulus w) :
    (truncateBits w (BitVec.ofNat 128 n)).toNat = n := by
  rw [trunc_ofNat h]
  exact Nat.mod_eq_of_lt (Nat.lt_of_lt_of_le h (modulus_le w))

theorem num_int {w : IntWidth} {n : Nat} (h : n < intWidthModulus w) :
    decodeScalar ⟨w, false, BitVec.ofNat 128 n⟩ = Int.ofNat n := by
  unfold decodeScalar
  dsimp only
  rw [num_bits h]
  rfl

theorem widthBeq (w : IntWidth) : IntWidth.beq w w = true := by cases w <;> rfl

theorem num_eq {w : IntWidth} {n c : Nat} (hn : n < intWidthModulus w) (hc : c < intWidthModulus w) :
    evalBinOp .eq (num w n) (num w c) = .ok (.bool (Nat.beq n c)) := by
  unfold evalBinOp num
  dsimp only
  rw [num_int hn, num_int hc, widthBeq w]
  have hb : (Int.ofNat n == Int.ofNat c) = Nat.beq n c := by
    cases hN : Nat.beq n c with
    | true => rw [Nat.eq_of_beq_eq_true hN]; exact beq_self_eq_true _
    | false =>
      exact beq_eq_false_iff_ne.mpr (fun hE => by
        have := Int.ofNat.inj hE
        subst this
        rw [Nat.beq_refl] at hN
        cases hN)
  change (Except.ok (Val.bool (Int.ofNat n == Int.ofNat c)) : Except FaultKind Val) = _
  rw [hb]

/-- One captured binary assignment. The operands, destination and next frame are
checked against the actual block; only arithmetic needs symbolic reasoning. -/
theorem binary {bb : BasicBlock} {b i k : Nat} {l l1 l2 l3 : List LocalSlot} {ty : MirTy}
    {op : BinOp} {a c : Operand} {x y v : Val} {old : Option Val}
    (hV : evalBinOp op x y = .ok v) (valid : checkVal v ty = true)
    (block : Trusted.MirSemantics.getElem? Captured.body_0.basicBlocks b = some bb)
    (stmt : Trusted.MirSemantics.getElem? bb.statements i = some (.assign ⟨k, []⟩ (.binaryOp op a c)))
    (dst : Trusted.MirSemantics.getElem? Captured.body_0.locals k = some ty)
    (left : evalPrimitiveOperand Captured.body_0.locals l entryMemory a = .ok (x, l1, entryMemory))
    (right : evalPrimitiveOperand Captured.body_0.locals l1 entryMemory c = .ok (y, l2, entryMemory))
    (slot : Trusted.MirSemantics.getElem? l2 k = some (.immediate old))
    (store : Trusted.MirSemantics.setElem? l2 k (.immediate (some v)) = some l3) :
    evalStep program 0 (mkState b i l) = .step (mkState b (i + 1) l3) := by
  have step : evalStatement Captured.body_0 ⟨0, b, i, l, none, none, none⟩ entryMemory ⟨[]⟩
      (.assign ⟨k, []⟩ (.binaryOp op a c)) = .step (mkState b (i + 1) l3) := by
    simp only [evalStatement, List.isEmpty_nil, Bool.not_true, Bool.false_eq_true, ite_false,
      dst, evalRvalue, left, right, hV, writePlace, valid, slot, store]
    rfl
  unfold evalStep
  have hbody : activeFrameBody program ⟨0, b, i, l, none, none, none⟩ = some Captured.body_0 := rfl
  simp only [mkState, hbody, block, stmt, step, attachCallers]

/-- The status is first copied to local 4. -/
private theorem copy_status (n : Nat) (f : Bool) (h : n < intWidthModulus .i16) :
    let slots := [LocalSlot.immediate none, .immediate (some (num .i16 n)), .immediate (some (.bool f)),
                  .immediate none, .immediate none, .dead]
    evalStep program 0 (mkState 0 2 slots) = .step (mkState 0 3
      [.immediate none, .immediate (some (num .i16 n)), .immediate (some (.bool f)),
       .immediate none, .immediate (some (num .i16 n)), .dead]) := by
  intro slots
  change (match writePlace slots entryMemory 4 (.int .i16 false) (num .i16 n) with
    | .error k => StepResult.fault k
    | .ok (l, m) => .step (mkState 0 3 l 0 m)) = _
  unfold writePlace
  rw [fits_num h]
  rfl

set_option maxHeartbeats 1500000 in
theorem answered (n : Nat) (forced : Bool) (hn : n < 65536) :
    execProg program 15 { args := [num .i16 n, .bool forced] }
      (fun o => o = .returned ⟨.bool (renew n forced), ⟨[]⟩⟩) := by
  have h : n < intWidthModulus .i16 := hn
  have hv : ValidEntryArgs Captured.body_0 [num .i16 n, .bool forced] :=
    checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, fits_num h, rfl⟩
  unfold execProg
  rw [initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted hv]
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (copy_status n forced h) ?_
  have test := num_eq h (c := 401) (by decide)
  unfold renew
  cases eq : Nat.beq n 401 <;> rw [eq] at test <;>
    refine stepV1_exec_step (binary (ty := .bool) test rfl rfl rfl rfl rfl rfl rfl rfl) ?_ <;>
    cases forced <;> rfl

end Proof

end
