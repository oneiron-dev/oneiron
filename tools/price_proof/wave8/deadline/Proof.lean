module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, w, e, hv, hw⟩ := two_args hV.2.1
      have ⟨a, ea, ha⟩ := newtype_of hv
      have ⟨x, hx, ex⟩ := num_in ha
      have ⟨y, hy, ey⟩ := num_in hw
      cases asked with | mk args cm =>
      dsimp only at e
      subst e ea ex ey
      exact sound (answered x y cm hx hy hV.1)
    | j + 1 => cases found
  · intro x y cm hx hy hCM
    exact exactly (answered x y cm hx hy hCM)

end Proof
