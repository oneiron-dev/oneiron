module
prelude
public import Decisions
public import Lemmas

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

private theorem sub_digit {n base : Nat} (h : n < intWidthModulus .i8) (le : base ≤ n) :
    evalBinOp .sub (num .i8 n) (num .i8 base) = .ok (num .i8 (n - base)) := by
  have hb := Nat.lt_of_le_of_lt le h
  have hr := Nat.lt_of_le_of_lt (Nat.sub_le n base) h
  unfold evalBinOp num
  dsimp only
  rw [num_int h, num_int hb]
  change evalArithOp .sub .i8 false (Int.ofNat n) (Int.ofNat base) = _
  unfold evalArithOp
  dsimp only [truncateScalar]
  have diff : Int.ofNat n - Int.ofNat base = Int.ofNat (n - base) := (Int.ofNat_sub le).symm
  simp only [Bool.false_and, Bool.and_false, Bool.false_eq_true, ite_false,
    show BinOp.sub.isUnchecked = false from rfl, show BinOp.sub.isOverflowing = false from rfl, diff,
    bv_ofInt (Nat.lt_of_lt_of_le hr (modulus_le .i8)), trunc_ofNat hr]

private theorem add_ten {n : Nat} (h : n < intWidthModulus .i8) (hr : n + 10 < intWidthModulus .i8) :
    evalBinOp .add (num .i8 n) (num .i8 10) = .ok (num .i8 (n + 10)) := by
  unfold evalBinOp num
  dsimp only
  rw [num_int h, num_int (w := .i8) (n := 10) (by decide)]
  change evalArithOp .add .i8 false (Int.ofNat n) (Int.ofNat 10) = _
  unfold evalArithOp
  dsimp only [truncateScalar]
  have sum : Int.ofNat n + Int.ofNat 10 = Int.ofNat (n + 10) := rfl
  simp only [Bool.false_and, Bool.and_false, Bool.false_eq_true, ite_false,
    show BinOp.add.isUnchecked = false from rfl, show BinOp.add.isOverflowing = false from rfl, sum,
    bv_ofInt (Nat.lt_of_lt_of_le hr (modulus_le .i8)), trunc_ofNat hr]

private theorem arithmetic {bl : List MirTy} {l l1 l2 : List LocalSlot} {m : MemoryState}
    {vt : List VTableDesc} {a b : Operand} {x y v : Val} {op : BinOp} (which : op = .add ∨ op = .sub)
    (hEval : evalBinOp op x y = .ok v)
    (hA : evalPrimitiveOperandV2 bl l m a = .ok (x, l1, m))
    (hB : evalPrimitiveOperandV2 bl l1 m b = .ok (y, l2, m)) :
    evalRvalueV2 bl l m (.int .i8 false) (.binaryOp op a b) vt = .ok (v, l2, m) := by
  cases which with
  | inl e | inr e =>
    subst op
    unfold evalRvalueV2
    dsimp only
    rw [hA]
    dsimp only
    rw [hB]
    dsimp only
    rw [hEval]

private theorem pack {bl : List MirTy} {l l1 : List LocalSlot} {m : MemoryState}
    {vt : List VTableDesc} {a : Operand} {n : Nat} (hn : n < intWidthModulus .i8)
    (ha : evalOperandToSlotV2 bl l m a = .ok (.int .i8 false, some (num .i8 n), l1, m)) :
    evalRvalueV2 bl l m (.option (.int .i8 false)) (.aggregateOption 1 (.int .i8 false) (some a)) vt =
      .ok (.optionVal (some (num .i8 n)), l1, m) := by
  unfold evalRvalueV2
  dsimp only
  change (match evalOperandToSlotV2 bl l m a with
    | .error k => Except.error k
    | .ok (ty, some v, l', m') =>
      if (!MirTy.beq ty (.int .i8 false) || !checkValV2 v (.int .i8 false)) = true then
        Except.error FaultKind.unsupported
      else .ok (Val.optionVal (some v), l', m')
    | .ok (_, none, _, _) => .error FaultKind.undefined) = _
  rw [ha]
  dsimp only
  rw [num_ok hn]
  rfl

private theorem some_num {n : Nat} (h : n < intWidthModulus .i8) :
    checkValV2 (.optionVal (some (num .i8 n))) (.option (.int .i8 false)) = true := num_ok h

private theorem compare_byte {a b : Nat} {out : Bool}
    (ha : a < intWidthModulus .i8) (hb : b < intWidthModulus .i8) (eq : decide (a ≤ b) = out) :
    evalBinOp .le (num .i8 a) (num .i8 b) = .ok (.bool out) := by rw [num_le ha hb, eq]

macro "advance " t:term : tactic => `(tactic| refine execOutcomeStateV2_step $t ?_)
macro "branch " a:term:max ppSpace b:term:max ppSpace value:term:max : tactic => `(tactic| (
  advance (assign_step (bin_eval .le rfl rfl (compare_byte (out := $value) $a $b
    (by first | exact decide_eq_true (by omega) | exact decide_eq_false (by omega))))
    rfl rfl rfl rfl rfl rfl rfl rfl)
  advance rfl))
macro "finishByte " h:term : tactic => `(tactic| (
  repeat advance rfl
  exact execOutcomeStateV2_done (evalStepV2_return_entry_ok $h rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl))

set_option maxHeartbeats 5000000 in
set_option maxRecDepth 4000 in
theorem answered (n : Nat) (cm : CallerMemory) (hn : n < 256) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 28 { args := [num .i8 n], callerMem := cm }
      (fun o => o = .returned ⟨decode n, cm⟩) := by
  have h : n < intWidthModulus .i8 := hn
  have lo : 48 < intWidthModulus .i8 := by decide
  have hi : 57 < intWidthModulus .i8 := by decide
  have a : 97 < intWidthModulus .i8 := by decide
  have f : 102 < intWidthModulus .i8 := by decide
  refine start ⟨hCM, checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, num_ok h, rfl⟩, rfl, rfl, rfl⟩ ?_
  advance rfl
  unfold decode
  cases Nat.lt_or_ge n 48 with
  | inl low =>
    rw [ite_eq_right (by omega), ite_eq_right (by omega)]
    branch lo h false
    branch a h false
    finishByte hCM
  | inr lower =>
    branch lo h true
    cases Nat.lt_or_ge 57 n with
    | inr upper =>
      rw [ite_eq_left ⟨lower, upper⟩]
      branch h hi true
      have hr := Nat.lt_of_le_of_lt (Nat.sub_le n 48) h
      advance rfl
      advance rfl
      advance (use_step rfl (num_ok h) rfl rfl rfl rfl rfl rfl rfl rfl)
      advance (assign_step (arithmetic (.inr rfl) (sub_digit h lower) rfl rfl) (num_ok hr) rfl rfl rfl rfl rfl rfl rfl)
      advance rfl
      advance (assign_step (pack hr rfl) (some_num hr) rfl rfl rfl rfl rfl rfl rfl)
      finishByte hCM
    | inl above =>
      rw [ite_eq_right (by omega)]
      branch h hi false
      cases Nat.lt_or_ge n 97 with
      | inl gap =>
        rw [ite_eq_right (by omega)]
        branch a h false
        finishByte hCM
      | inr lowerLetter =>
        branch a h true
        cases Nat.lt_or_ge 102 n with
        | inl high =>
          rw [ite_eq_right (by omega)]
          branch h f false
          finishByte hCM
        | inr upperLetter =>
          rw [ite_eq_left ⟨lowerLetter, upperLetter⟩]
          branch h f true
          have hr := Nat.lt_of_le_of_lt (Nat.sub_le n 97) h
          have hv : n - 97 + 10 < intWidthModulus .i8 := by change n - 97 + 10 < 256; omega
          advance rfl
          advance rfl
          advance rfl
          advance (use_step rfl (num_ok h) rfl rfl rfl rfl rfl rfl rfl rfl)
          advance (assign_step (arithmetic (.inr rfl) (sub_digit h lowerLetter) rfl rfl) (num_ok hr) rfl rfl rfl rfl rfl rfl rfl)
          advance rfl
          advance (assign_step (arithmetic (.inl rfl) (add_ten hr hv) rfl rfl) (num_ok hv) rfl rfl rfl rfl rfl rfl rfl)
          advance rfl
          advance (assign_step (pack hv rfl) (some_num hv) rfl rfl rfl rfl rfl rfl rfl)
          finishByte hCM

end Proof

end
