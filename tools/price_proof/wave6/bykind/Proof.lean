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

theorem scalar_enum {v : Val} (h : checkValV2 v (.enum state) = true) : checkVal v (.enum state) = true := by
  cases v with
  | enumVal _ _ => exact h
  | boxPtr _ o => cases o <;> cases h
  | optionVal o => cases o <;> cases h
  | _ => cases h

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, state, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have ⟨w, rest, ew, hw, hr⟩ := checkArgsMatchV2_cons_iff.mp hs
      have er := checkArgsMatchV2_nil_iff.mp hr
      have ⟨_, k, ek⟩ := checkVal_enum_iff.mp (scalar_enum hw)
      have ⟨xs, ev, h⟩ := checkValV2_struct_iff.mp hv
      have ⟨v1, t1, e1, h1, s1⟩ := checkValV2List_cons_iff.mp h
      have ⟨v2, t2, e2, h2, s2⟩ := checkValV2List_cons_iff.mp s1
      have ⟨v3, t3, e3, h3, s3⟩ := checkValV2List_cons_iff.mp s2
      have ⟨v4, t4, e4, h4, s4⟩ := checkValV2List_cons_iff.mp s3
      have ⟨v5, t5, e5, h5, s5⟩ := checkValV2List_cons_iff.mp s4
      have e6 := checkValV2List_nil_iff.mp s5
      have ⟨a, ha, ea⟩ := every_size h1
      have ⟨b, hb, eb⟩ := every_size h2
      have ⟨c, hc, ec⟩ := every_size h3
      have ⟨d, hd, ed⟩ := every_size h4
      have ⟨z, hz, ez⟩ := every_size h5
      cases asked with | mk args cm =>
      dsimp only at e
      subst e ew er ek ev e1 e2 e3 e4 e5 e6 ea eb ec ed ez
      exact (exactly (answered k.val a b c d z cm k.isLt ha hb hc hd hz hV.1)).1.1
    | j + 1 => cases found
  · intro k a b c d e cm hk ha hb hc hd he hCM
    exact exactly (answered k a b c d e cm hk ha hb hc hd he hCM)

end Proof
