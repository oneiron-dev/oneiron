module
prelude
public import Scalar
public import Lemmas
public import Init.Data.Nat.Bitwise.Lemmas

@[expose] public section
namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Any midpoint can be distinguished using the low bit of the quotient.
    Adding half a unit minus one preserves that tie only for an even quotient. -/
theorem round_exact (x s : Nat) (hs : 0 < s) :
    (x + (2 ^ (s-1) - 1) + (x / 2^s) % 2) / 2^s = nearestEven x s := by
  have half : 2^s = 2^(s-1) * 2 := by
    rw [← Nat.pow_succ, show (s-1).succ = s by omega]
  have pos : 0 < 2^(s-1) := Nat.pow_pos (by decide)
  have splitX := Nat.div_add_mod x (2^s)
  rw [Nat.mul_comm] at splitX
  have rem := Nat.mod_lt x (Nat.pow_pos (n := s) (by decide : 0 < 2))
  unfold nearestEven
  dsimp only
  split
  · apply Nat.div_eq_of_lt_le
    · omega
    · rw [Nat.succ_mul]
      omega
  · apply Nat.div_eq_of_lt_le
    · rw [Nat.succ_mul]
      omega
    · rw [Nat.succ_mul, Nat.succ_mul]
      omega

def down (x s : Nat) := x / 2^(s % 32)
def pred32 (n : Nat) := if n = 0 then 2^32-1 else n-1
def rounded (x s : Nat) :=
  let odd := down x s % 2
  let half := 2^(pred32 s % 32)
  let biased := (x + pred32 half) % 2^32
  down ((biased + odd) % 2^32) s % 2^16

theorem valid_round (x s : Nat) (hx : x < 2^28) (lo : 13 ≤ s) (hi : s ≤ 24) :
    rounded x s = nearestEven x s := by
  have hp : 0 < 2^(s-1) := Nat.pow_pos (by decide)
  have hb : 2^(s-1) ≤ 2^23 := Nat.pow_le_pow_right (by decide) (by omega)
  have sum : x + (2^(s-1)-1) + (x / 2^s) % 2 < 2^29 := by omega
  have div : (x + (2^(s-1)-1) + (x / 2^s) % 2) / 2^s < 2^16 := by
    apply (Nat.div_lt_iff_lt_mul (Nat.pow_pos (by decide))).mpr
    rw [← Nat.pow_add]
    exact Nat.lt_of_lt_of_le sum (Nat.pow_le_pow_right (by decide) (by omega))
  unfold rounded down pred32
  dsimp only
  rw [ite_eq_right (by omega : s ≠ 0), Nat.mod_eq_of_lt (by omega : s - 1 < 32)]
  rw [ite_eq_right (by omega : 2^(s-1) ≠ 0), Nat.mod_eq_of_lt (by omega : s < 32)]
  rw [Nat.mod_eq_of_lt (by omega : x + (2^(s-1)-1) < 2^32)]
  rw [Nat.mod_eq_of_lt (by omega : x + (2^(s-1)-1) + (x / 2^s) % 2 < 2^32)]
  exact (Nat.mod_eq_of_lt div).trans (round_exact x s (by omega))

/-- Anneal models the release profile's unsigned truncations, even
    outside the nonoverflowing input domain in Spec.property. -/
private theorem low {w : IntWidth} {n : Nat} (h : n < 2^128) :
    truncateBits w (BitVec.ofNat 128 n) = BitVec.ofNat 128 (n % intWidthModulus w) := by
  apply bitVec_eq_of_toNat_eq
  rw [toNat_truncateBits]
  have hmod : n % intWidthModulus w < 2^128 := Nat.lt_of_le_of_lt (Nat.mod_le _ _) h
  change n % 2^128 % intWidthModulus w = n % intWidthModulus w % 2^128
  rw [Nat.mod_eq_of_lt h, Nat.mod_eq_of_lt hmod]

private theorem plus {x y : Nat} (hx : x < intWidthModulus .i32) (hy : y < intWidthModulus .i32) :
    evalBinOp .add (num .i32 x) (num .i32 y) = .ok (num .i32 ((x+y) % 2^32)) := by
  have bound : x+y < 2^128 := sum_lt (by change x < 2^32 at hx; omega)
    (by change y < 2^32 at hy; omega)
  unfold evalBinOp num
  dsimp only
  rw [num_int hx, num_int hy]
  change evalArithOp .add .i32 false (Int.ofNat x) (Int.ofNat y) = _
  unfold evalArithOp
  dsimp only [truncateScalar]
  simp only [Bool.false_and, Bool.and_false, Bool.false_eq_true, ite_false,
    show BinOp.add.isUnchecked = false from rfl, show BinOp.add.isOverflowing = false from rfl,
    show Int.ofNat x + Int.ofNat y = Int.ofNat (x+y) from rfl, bv_ofInt bound, low bound]
  rfl

private theorem decrement {x : Nat} (hx : x < intWidthModulus .i32) :
    evalBinOp .sub (num .i32 x) (num .i32 1) = .ok (num .i32 (pred32 x)) := by
  cases x with
  | zero => rfl
  | succ n =>
    have diff : Int.ofNat (n+1) - Int.ofNat 1 = Int.ofNat n :=
      (Int.ofNat_sub (Nat.succ_pos _)).symm
    have h : n < intWidthModulus .i32 := Nat.lt_of_succ_lt hx
    unfold evalBinOp num
    dsimp only
    rw [num_int hx, num_int (w := .i32) (n := 1) (by decide)]
    change evalArithOp .sub .i32 false (Int.ofNat (n+1)) (Int.ofNat 1) = _
    unfold evalArithOp
    dsimp only [truncateScalar]
    simp only [Bool.false_and, Bool.and_false, Bool.false_eq_true, ite_false,
      show BinOp.sub.isUnchecked = false from rfl, show BinOp.sub.isOverflowing = false from rfl,
      diff, bv_ofInt (Nat.lt_of_lt_of_le h (modulus_le .i32)), trunc_ofNat h]
    rfl

private theorem right {x s : Nat} (hx : x < intWidthModulus .i32) (hs : s < intWidthModulus .i32) :
    evalBinOp .shr (num .i32 x) (num .i32 s) = .ok (num .i32 (down x s)) := by
  have fit : down x s < intWidthModulus .i32 := Nat.lt_of_le_of_lt (Nat.div_le_self _ _) hx
  have shift : intShiftRight (Int.ofNat x) (s % 32) = Int.ofNat (down x s) := by
    change Int.ofNat (x >>> (s % 32)) = _
    rw [Nat.shiftRight_eq_div_pow]
    rfl
  unfold evalBinOp num
  dsimp only
  rw [num_int hx, num_int hs]
  change evalShiftOp .shr .i32 false (Int.ofNat x) (Int.ofNat s) = _
  unfold evalShiftOp
  dsimp only [truncateScalar]
  rw [show (intEmod (Int.ofNat s) (Int.ofNat IntWidth.i32.bitWidth)).toNat = s%32 from rfl,
    shift, bv_ofInt (Nat.lt_of_lt_of_le fit (modulus_le .i32)), trunc_ofNat fit]
  simp only [show BinOp.shr.isUnchecked = false from rfl, Bool.and_false, Bool.false_eq_true,
    ite_false]

private theorem left {s : Nat} (hs : s < intWidthModulus .i32) :
    evalBinOp .shl (num .i32 1) (num .i32 s) = .ok (num .i32 (2^(s%32))) := by
  have fit : 2^(s%32) < intWidthModulus .i32 :=
    Nat.pow_lt_pow_right (by decide) (Nat.mod_lt _ (by decide : 0 < 32))
  have shift : intShiftLeft (Int.ofNat 1) (s%32) = Int.ofNat (2^(s%32)) := by
    change Int.ofNat (1 <<< (s%32)) = _
    rw [Nat.shiftLeft_eq, Nat.one_mul]
  unfold evalBinOp num
  dsimp only
  rw [num_int (w := .i32) (n := 1) (by decide), num_int hs]
  change evalShiftOp .shl .i32 false (Int.ofNat 1) (Int.ofNat s) = _
  unfold evalShiftOp
  dsimp only [truncateScalar]
  rw [show (intEmod (Int.ofNat s) (Int.ofNat IntWidth.i32.bitWidth)).toNat = s%32 from rfl,
    shift, bv_ofInt (Nat.lt_of_lt_of_le fit (modulus_le .i32)), trunc_ofNat fit]
  simp only [show BinOp.shl.isUnchecked = false from rfl, Bool.and_false, Bool.false_eq_true,
    ite_false]

private theorem parity {x : Nat} (hx : x < intWidthModulus .i32) :
    evalBinOp .bitAnd (num .i32 x) (num .i32 1) = .ok (num .i32 (x%2)) := by
  change Except.ok (Val.scalar ⟨.i32, false, truncateBits .i32 (bvAnd
    (truncateBits .i32 (BitVec.ofNat 128 x)) (truncateBits .i32 (BitVec.ofNat 128 1)))⟩) = _
  unfold bvAnd
  rw [num_bits hx, num_bits (w := .i32) (n := 1) (by decide)]
  have one : Nat.land x 1 = x%2 := Nat.and_one_is_mod x
  rw [one, trunc_ofNat (w := .i32) (n := x%2) (by change x%2 < 2^32; omega)]
  rfl

private theorem narrow {x : Nat} (hx : x < intWidthModulus .i32) :
    evalIntToIntCast (num .i32 x) (.int .i16 false) = .ok (num .i16 (x % 2^16)) := by
  have bits : intLikeBits (num .i32 x) = some x := congrArg some (num_bits hx)
  unfold evalIntToIntCast
  rw [bits]
  dsimp only
  rw [low (Nat.lt_of_lt_of_le hx (modulus_le .i32))]
  rfl

private theorem checks {w : IntWidth} {n : Nat} (h : n < intWidthModulus w) :
    checkVal (num w n) (.int w false) = true := checkVal_int_iff.mpr ⟨_, rfl, trunc_ofNat h⟩

/-- The destination, expression, operands and locals are checked against
    the captured statements. No indirect places occur in this function. -/
private theorem store {bb : BasicBlock} {i k n : Nat} {l l1 l2 : List LocalSlot}
    {w : IntWidth} {expr : Rvalue} {old : Option Val} (h : n < intWidthModulus w)
    (block : Trusted.MirSemantics.getElem? Captured.body_0.basicBlocks 0 = some bb)
    (stmt : Trusted.MirSemantics.getElem? bb.statements i = some (.assign ⟨k, []⟩ expr))
    (dst : Trusted.MirSemantics.getElem? Captured.body_0.locals k = some (.int w false))
    (value : evalRvalue Captured.body_0.locals l entryMemory (.int w false) expr =
      .ok (num w n, l1, entryMemory))
    (slot : Trusted.MirSemantics.getElem? l1 k = some (.immediate old))
    (update : Trusted.MirSemantics.setElem? l1 k (.immediate (some (num w n))) = some l2) :
    evalStep program 0 (mkState 0 i l) = .step (mkState 0 (i+1) l2) := by
  have step : evalStatement Captured.body_0 ⟨0, 0, i, l, none, none, none⟩ entryMemory ⟨[]⟩
      (.assign ⟨k, []⟩ expr) = .step (mkState 0 (i+1) l2) := by
    simp only [evalStatement, List.isEmpty_nil, Bool.not_true, Bool.false_eq_true, ite_false,
      dst, value, writePlace, checks h, slot, update]
    rfl
  unfold evalStep
  have hbody : activeFrameBody program ⟨0, 0, i, l, none, none, none⟩ = some Captured.body_0 := rfl
  simp only [mkState, hbody, block, stmt, step, attachCallers]

private theorem binary32 {a b : Operand} {op : BinOp} {x y v : Val} {l l1 l2 : List LocalSlot}
    (hV : evalBinOp op x y = .ok v)
    (left : evalPrimitiveOperand Captured.body_0.locals l entryMemory a = .ok (x, l1, entryMemory))
    (right : evalPrimitiveOperand Captured.body_0.locals l1 entryMemory b = .ok (y, l2, entryMemory)) :
    evalRvalue Captured.body_0.locals l entryMemory (.int .i32 false) (.binaryOp op a b) =
      .ok (v, l2, entryMemory) := by
  simp only [evalRvalue, left, right, hV]

private theorem cast16 {a : Operand} {x : Nat} {l l1 : List LocalSlot}
    (h : x < intWidthModulus .i32)
    (src : evalOperandToSlot Captured.body_0.locals l entryMemory isIntLikeTy a =
      .ok (.int .i32 false, some (num .i32 x), l1, entryMemory)) :
    evalRvalue Captured.body_0.locals l entryMemory (.int .i16 false)
      (.cast .intToInt a (.int .i16 false)) = .ok (num .i16 (x % 2^16), l1, entryMemory) := by
  unfold evalRvalue
  dsimp only
  rw [src]
  dsimp only
  rw [ite_false' (by rfl), narrow h]

private theorem pred_fit {x : Nat} (hx : x < intWidthModulus .i32) :
    pred32 x < intWidthModulus .i32 := by
  change x < 2^32 at hx
  change pred32 x < 2^32
  unfold pred32
  split <;> omega

private theorem shift_fit {x : Nat} (s : Nat) (hx : x < intWidthModulus .i32) :
    down x s < intWidthModulus .i32 := Nat.lt_of_le_of_lt (Nat.div_le_self _ _) hx

set_option maxHeartbeats 5000000 in
theorem answered (x s : Nat) (hx : x < intWidthModulus .i32) (hs : s < intWidthModulus .i32) :
    execProg program 44 { args := [num .i32 x, num .i32 s] }
      (fun o => o = .returned ⟨num .i16 (rounded x s), ⟨[]⟩⟩) := by
  have hq := shift_fit s hx
  have odd : down x s % 2 < intWidthModulus .i32 :=
    Nat.lt_of_le_of_lt (Nat.mod_le _ _) hq
  have half : 2^(pred32 s % 32) < intWidthModulus .i32 :=
    Nat.pow_lt_pow_right (by decide) (Nat.mod_lt _ (by decide : 0 < 32))
  have biased : (x + pred32 (2^(pred32 s % 32))) % 2^32 < intWidthModulus .i32 :=
    Nat.mod_lt _ (by decide)
  have total : ((x + pred32 (2^(pred32 s % 32))) % 2^32 + down x s % 2) % 2^32 <
      intWidthModulus .i32 := Nat.mod_lt _ (by decide)
  have out := shift_fit s total
  have hv : ValidEntryArgs Captured.body_0 [num .i32 x, num .i32 s] :=
    checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, checks hx,
      checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, checks hs, rfl⟩⟩
  unfold execProg
  rw [initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted hv]
  repeat refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store hx rfl rfl rfl rfl rfl rfl) ?_
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store hs rfl rfl rfl rfl rfl rfl) ?_
  refine stepV1_exec_step (store hq rfl rfl rfl (binary32 (right hx hs) rfl rfl) rfl rfl) ?_
  repeat refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store odd rfl rfl rfl (binary32 (parity hq) rfl rfl) rfl rfl) ?_
  repeat refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store hx rfl rfl rfl rfl rfl rfl) ?_
  repeat refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store hs rfl rfl rfl rfl rfl rfl) ?_
  refine stepV1_exec_step (store (pred_fit hs) rfl rfl rfl (binary32 (decrement hs) rfl rfl) rfl rfl) ?_
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store half rfl rfl rfl (binary32 (left (pred_fit hs)) rfl rfl) rfl rfl) ?_
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store (pred_fit half) rfl rfl rfl (binary32 (decrement half) rfl rfl) rfl rfl) ?_
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store biased rfl rfl rfl (binary32 (plus hx (pred_fit half)) rfl rfl) rfl rfl) ?_
  repeat refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store odd rfl rfl rfl rfl rfl rfl) ?_
  refine stepV1_exec_step (store total rfl rfl rfl (binary32 (plus biased odd) rfl rfl) rfl rfl) ?_
  repeat refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store hs rfl rfl rfl rfl rfl rfl) ?_
  refine stepV1_exec_step (store out rfl rfl rfl (binary32 (right total hs) rfl rfl) rfl rfl) ?_
  repeat refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (store (w := .i16) (n := rounded x s) (Nat.mod_lt _ (by decide))
    rfl rfl rfl (cast16 out rfl) rfl rfl) ?_
  rfl

end Proof
end
