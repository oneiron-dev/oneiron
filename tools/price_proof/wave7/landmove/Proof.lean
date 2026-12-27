module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem scalar_enum {v : Val} (h : checkValV2 v (.enum stage) = true) : checkVal v (.enum stage) = true := by
  cases v with
  | enumVal _ _ => exact h
  | boxPtr _ o => cases o <;> cases h
  | optionVal o => cases o <;> cases h
  | _ => cases h

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, stage, moveTy, state, rfl, rfl, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have er := checkArgsMatchV2_nil_iff.mp hs
      have ⟨fields, ev, ok⟩ := checkValV2_struct_iff.mp hv
      have ⟨a, tail, ea, ha, ht⟩ := checkValV2List_cons_iff.mp ok
      have et := checkValV2List_nil_iff.mp ht
      have ⟨_, k, eq⟩ := checkVal_enum_iff.mp (scalar_enum ha)
      cases asked with | mk args cm =>
      dsimp only at e
      subst e er ev ea et eq
      exact (exactly (answered k.val cm k.isLt hV.1)).1.1
    | j + 1 => cases found
  · intro k cm hk hCM
    exact exactly (answered k cm hk hCM)

end Proof
