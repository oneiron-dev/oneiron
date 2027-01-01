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
    rw [ofNat_toNat]

theorem tight_result (last stride width n : Nat) (result : answer last stride width = .ok n) :
    tight last stride width n := by
  unfold answer at result
  split at result
  · split at result
    · cases result
      intro bound
      constructor
      · intro fits i hi
        exact Nat.le_trans (Nat.add_le_add_right (Nat.mul_le_mul_right stride hi) width) fits
      · exact fun covers => covers last (Nat.le_refl last)
    · contradiction
  · contradiction

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, errors, rfl, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked valid _ => ?_⟩
      have ⟨v, vs, ev, hv, tailArgs⟩ := checkArgsMatchV2_cons_iff.mp valid.2.1
      have ⟨w, ws, ew, validStride, ht⟩ := checkArgsMatchV2_cons_iff.mp tailArgs
      have ⟨x, xs, ex, hx, rest⟩ := checkArgsMatchV2_cons_iff.mp ht
      have en := checkArgsMatchV2_nil_iff.mp rest
      have ⟨last, hl, el⟩ := every_size hv
      have ⟨stride, hs, es⟩ := every_size validStride
      have ⟨width, hw, ewidth⟩ := every_size hx
      cases asked with | mk args cm =>
      dsimp only at ev
      subst ev ew ex en el es ewidth
      obtain ⟨_, run⟩ := answered last stride width cm hl hs hw valid.1
      exact (exactly run).1.1
    | j + 1 => cases found
  · intro last stride width cm hl hs hw hcm
    obtain ⟨_, run⟩ := answered last stride width cm hl hs hw hcm
    exact ⟨tight_result last stride width, exactly run⟩

end Proof
