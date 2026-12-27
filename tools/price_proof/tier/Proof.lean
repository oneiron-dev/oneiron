module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem scalar_enum {v : Val} (h : checkValV2 v (.enum tier) = true) : checkVal v (.enum tier) = true := by
  cases v with
  | enumVal _ _ => exact h
  | boxPtr _ o => cases o <;> cases h
  | optionVal o => cases o <;> cases h
  | _ => cases h

theorem byte_of {v : Val} (h : checkValV2 v (.int .i8 false) = true) : ∃ n, n < intWidthModulus .i8 ∧ v = num .i8 n := by
  have ⟨bits, hv, hT⟩ := checkValV2_int_iff.mp h
  refine ⟨bits.toNat, ?_, ?_⟩
  · rw [← hT, toNat_truncateBits]
    exact Nat.mod_lt _ (by decide)
  · rw [hv]
    unfold num
    rw [ofNat_toNat]

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, tier, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have ⟨w, rest, ew, hw, hr⟩ := checkArgsMatchV2_cons_iff.mp hs
      have er := checkArgsMatchV2_nil_iff.mp hr
      have ⟨n, hn, en⟩ := byte_of hw
      have ⟨_, k, eq⟩ := checkVal_enum_iff.mp (scalar_enum hv)
      cases asked with | mk args cm =>
      dsimp only at e
      subst e ew er eq en
      exact (exactly (answered k.val n cm k.isLt hn hV.1)).1.1
    | j + 1 => cases found
  · intro k n cm hk hn hCM
    exact exactly (answered k n cm hk hn hCM)

end Proof
