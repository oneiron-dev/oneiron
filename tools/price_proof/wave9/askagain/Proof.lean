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
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, stage, state, rfl, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v1, vs1, e1, hv1, hs1⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have ⟨v2, vs2, e2, hv2, hs2⟩ := checkArgsMatchV2_cons_iff.mp hs1
      have ⟨v3, vs3, e3, hv3, hs3⟩ := checkArgsMatchV2_cons_iff.mp hs2
      have er := checkArgsMatchV2_nil_iff.mp hs3
      have ⟨_, k, eq1⟩ := checkVal_enum_iff.mp (scalar_enum hv1)
      have ⟨member, eq2⟩ := checkValV2_bool_iff.mp hv2
      have ⟨privateMember, eq3⟩ := checkValV2_bool_iff.mp hv3
      cases asked with | mk args cm =>
      dsimp only at e1
      subst e1 e2 e3 er eq1 eq2 eq3
      exact (exactly (answered k.val member privateMember cm k.isLt hV.1)).1.1
    | j + 1 => cases found
  · intro k member privateMember cm hk hCM
    exact exactly (answered k member privateMember cm hk hCM)

end Proof
