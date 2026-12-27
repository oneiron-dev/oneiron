module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, state, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have er := checkArgsMatchV2_nil_iff.mp hs
      have ⟨person, eq⟩ := checkValV2_bool_iff.mp hv
      cases asked with | mk args cm =>
      dsimp only at e
      subst e er eq
      exact (exactly (answered person cm hV.1)).1.1
    | j + 1 => cases found
  · intro person cm hCM
    exact exactly (answered person cm hCM)

end Proof
