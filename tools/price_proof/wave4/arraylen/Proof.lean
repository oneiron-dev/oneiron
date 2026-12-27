module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Every admitted 64-bit input corresponds to a natural number in the specified unsigned domain. -/
theorem every_input {v : Val} (h : checkVal v (.int .isize false) = true) :
    ∃ n, n < 2 ^ 64 ∧ v = num .isize n := by
  have ⟨bits, hv, ht⟩ := checkVal_int_iff.mp h
  refine ⟨bits.toNat, ?_, ?_⟩
  · rw [← ht, toNat_truncateBits]
    exact Nat.mod_lt _ (by decide)
  · rw [hv]
    unfold num
    rw [show BitVec.ofNat 128 bits.toNat = bits from bitVec_eq_of_toNat_eq (Nat.mod_eq_of_lt bits.isLt)]

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun args hV _ => ?_⟩
      have ⟨v, e, hv⟩ := single (ty := .int .isize false) hV
      have ⟨n, hn, eq⟩ := every_input hv
      rw [e, eq]
      exact (exactly (answered n hn)).1.1
    | j + 1 => cases found
  · intro n hn
    exact exactly (answered n hn)

end Proof
