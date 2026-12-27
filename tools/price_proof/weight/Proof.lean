module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem scalar_enum {v : Val} (h : checkValV2 v (.enum doubt) = true) : checkVal v (.enum doubt) = true := by
  cases v with
  | enumVal _ _ => exact h
  | boxPtr _ o => cases o <;> cases h
  | optionVal o => cases o <;> cases h
  | _ => cases h

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, doubt, count, rfl, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨a, ar, e, ha, har⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have ⟨b, br, eb, hb, hbr⟩ := checkArgsMatchV2_cons_iff.mp har
      have ⟨v, vs, ev, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp hbr
      have ⟨power, hp⟩ := checkValV2_bool_iff.mp ha
      have ⟨own, ho⟩ := checkValV2_bool_iff.mp hb
      have er := checkArgsMatchV2_nil_iff.mp hs
      have ⟨_, k, eq⟩ := checkVal_enum_iff.mp (scalar_enum hv)
      cases asked with | mk args cm =>
      dsimp only at e
      subst e eb ev er hp ho eq
      exact (exactly (answered power own k.val cm k.isLt hV.1)).1.1
    | j + 1 => cases found
  · intro power own k cm hk hCM
    exact exactly (answered power own k cm hk hCM)

end Proof
