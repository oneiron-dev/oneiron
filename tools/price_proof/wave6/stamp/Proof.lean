module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem scalar_enum {v : Val} (h : checkValV2 v (.enum state) = true) : checkVal v (.enum state) = true := by
  cases v with
  | enumVal _ _ => exact h
  | boxPtr _ o => cases o <;> cases h
  | optionVal o => cases o <;> cases h
  | _ => cases h

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, state, err, rfl, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have ⟨w, rest, ew, hw, hr⟩ := checkArgsMatchV2_cons_iff.mp hs
      have er := checkArgsMatchV2_nil_iff.mp hr
      have ⟨_, x, ex⟩ := checkVal_enum_iff.mp (scalar_enum hv)
      have ⟨allowed, ey⟩ := checkValV2_bool_iff.mp hw
      cases asked with | mk args cm =>
      dsimp only at e
      subst e ew er ex ey
      exact (exactly (answered x.val allowed cm x.isLt hV.1)).1.1
    | j + 1 => cases found
  · intro k allowed cm hk hCM
    exact exactly (answered k allowed cm hk hCM)

end Proof
