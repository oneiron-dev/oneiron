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
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, state, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, w, e, hv, hw⟩ := two_args hV.2.1
      have ⟨_, x, ex⟩ := checkVal_enum_iff.mp (scalar_enum hv)
      have ⟨y, hy, ey⟩ := num_in hw
      cases asked with | mk args cm =>
      dsimp only at e
      subst e ex ey
      exact sound (answered x.val y cm x.isLt hy hV.1)
    | j + 1 => cases found
  · intro x y cm hx hy hCM
    exact exactly (answered x y cm hx hy hCM)

end Proof
