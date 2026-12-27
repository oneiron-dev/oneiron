module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Every admitted usize corresponds to a natural number in the specified size domain. -/
theorem every_size {v : Val} (h : checkValV2 v (.int .isize false) = true) :
    ∃ n, n < 2 ^ 64 ∧ v = num .isize n := by
  have ⟨bits, hv, ht⟩ := checkValV2_int_iff.mp h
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
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have er := checkArgsMatchV2_nil_iff.mp hs
      have ⟨n, hn, eq⟩ := every_size hv
      cases asked with | mk args cm =>
      dsimp only at e
      subst e er eq
      exact (exactly (answered n cm hn hV.1)).1.1
    | j + 1 => cases found
  · intro n cm hn hCM
    exact exactly (answered n cm hn hCM)

end Proof
