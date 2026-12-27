module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Every admitted u16 corresponds to a natural number in the specified status domain. -/
theorem every_status {v : Val} (h : checkVal v (.int .i16 false) = true) :
    ∃ n, n < 65536 ∧ v = num .i16 n := by
  have ⟨bits, hv, ht⟩ := checkVal_int_iff.mp h
  refine ⟨bits.toNat, ?_, ?_⟩
  · rw [← ht, toNat_truncateBits]
    exact Nat.mod_lt _ (by decide)
  · rw [hv]
    unfold num
    rw [show BitVec.ofNat 128 bits.toNat = bits from bitVec_eq_of_toNat_eq (Nat.mod_eq_of_lt bits.isLt)]

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun args hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatch_cons_iff.mp hV
      have ⟨w, ew, hw⟩ := single (ty := .bool) hs
      have ⟨f, hf⟩ := checkVal_bool_iff.mp hw
      have ⟨n, hn, eq⟩ := every_status hv
      rw [e, ew, eq, hf]
      exact (exactly (answered n f hn)).1.1
    | j + 1 => cases found
  · intro n f hn
    exact exactly (answered n f hn)

end Proof
