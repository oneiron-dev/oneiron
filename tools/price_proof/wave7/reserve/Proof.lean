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
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have ⟨u, rest, eu, hu, hr⟩ := checkArgsMatchV2_cons_iff.mp hs
      have er := checkArgsMatchV2_nil_iff.mp hr
      have ⟨w, hw, ew⟩ := num_of hv
      have ⟨m, hm, em⟩ := num_of hu
      cases asked with | mk args cm =>
      dsimp only at e
      subst e eu er ew em
      exact (exactly (answered w m cm hw hm hV.1)).1.1
    | j + 1 => cases found
  · intro w m cm hw hm hCM
    exact exactly (answered w m cm hw hm hCM)

end Proof
