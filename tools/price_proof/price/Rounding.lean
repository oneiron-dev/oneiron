module
prelude
public import Lemmas

@[expose] public section

/-! `Spec.ceilDiv` is the quotient rounded up (`ceil_covers`, `ceil_tight`), and it is what Rust's `div_ceil` computes. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem ceil_pos {a b : Nat} (ha : 0 < a) (hb : 0 < b) : 0 < ceilDiv a b := by
  unfold ceilDiv
  exact (Nat.le_div_iff_mul_le hb).mpr (by omega)

theorem ceil_le {a b : Nat} (_ : 0 < a) (hb : 0 < b) : ceilDiv a b ≤ a := by
  unfold ceilDiv
  apply Nat.le_of_lt_succ
  apply (Nat.div_lt_iff_lt_mul hb).mpr
  cases b with
  | zero => omega
  | succ b =>
    have h1 : a + b < (a + 1) * (b + 1) := by
      rw [Nat.add_mul, Nat.mul_add]
      omega
    exact h1

/-- A rounded-up quotient covers what it divides. -/
theorem ceil_covers {a b : Nat} (hb : 0 < b) : a ≤ ceilDiv a b * b := by
  unfold ceilDiv
  have h := Nat.div_add_mod (a + (b - 1)) b
  have hR := Nat.mod_lt (a + (b - 1)) hb
  rw [Nat.mul_comm] at h
  omega

/-- One less does not. -/
theorem ceil_tight {a b : Nat} (ha : 0 < a) (hb : 0 < b) : (ceilDiv a b - 1) * b < a := by
  unfold ceilDiv
  have h := Nat.div_add_mod (a + (b - 1)) b
  rw [Nat.mul_comm] at h
  rw [Nat.sub_mul, Nat.one_mul]
  omega

/-- What `div_ceil` computes is the quotient rounded up. -/
theorem ceil_eq {a b : Nat} (hb : 0 < b) :
    (if Nat.blt 0 (Nat.mod a b) = true then Nat.div a b + 1 else Nat.div a b) = ceilDiv a b := by
  have hSplit : b * (a / b) + a % b = a := Nat.div_add_mod a b
  have hR : a % b < b := Nat.mod_lt a hb
  change (if Nat.blt 0 (a % b) = true then a / b + 1 else a / b) = (a + (b - 1)) / b
  generalize a / b = q at hSplit
  generalize a % b = r at hSplit hR
  subst hSplit
  cases r with
  | zero =>
    change q = (b * q + 0 + (b - 1)) / b
    rw [Nat.add_zero, Nat.mul_add_div hb, Nat.div_eq_of_lt (by omega)]
    rfl
  | succ r =>
    change q + 1 = (b * q + (r + 1) + (b - 1)) / b
    rw [show b * q + (r + 1) + (b - 1) = b * (q + 1) + r from by rw [Nat.mul_add]; omega,
      Nat.mul_add_div hb, Nat.div_eq_of_lt (by omega)]

theorem divCeil_call {m : MemoryState} {w : IntWidth} {a b : Nat} (ha : a < intWidthModulus w)
    (hb : b < intWidthModulus w) (hA : 0 < a) (hB : 0 < b) (hBeq : MirTy.beq (.int w false) (.int w false) = true) :
    execCoreCallOpWithMemOutcome m (.numDivCeil w false) [(.int w false, num w a), (.int w false, num w b)]
      (.int w false) = .ok (num w (ceilDiv a b)) m := by
  have hFit : ceilDiv a b < intWidthModulus w := Nat.lt_of_le_of_lt (ceil_le hA hB) ha
  have hE : execCoreContractOpInfallible m (.numDivCeil w false) [(.int w false, num w a), (.int w false, num w b)]
      (.int w false) = .ok (num w (ceilDiv a b), m) := by
    unfold execCoreContractOpInfallible num
    dsimp only
    rw [widthBeq w, hBeq, ite_false' (by rfl), num_bits ha, num_bits hb,
      ite_false' (Bool.eq_false_iff.mpr (fun h => by have := Nat.eq_of_beq_eq_true h; omega)), ceil_eq hB,
      trunc_ofNat hFit]
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numDivCeil w false) _ _) = _
  rw [hE]
  rfl

end Proof

end
