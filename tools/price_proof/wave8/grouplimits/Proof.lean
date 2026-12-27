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
      have e := checkArgsMatchV2_nil_iff.mp hV.2.1
      cases asked with | mk args cm =>
      dsimp only at e
      subst e
      exact (exactly (answered cm hV.1)).1.1
    | j + 1 => cases found
  · intro cm hCM
    exact exactly (answered cm hCM)

end Proof
