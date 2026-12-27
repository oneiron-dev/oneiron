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
      have ⟨w, ws, f, hw, ht⟩ := checkArgsMatchV2_cons_iff.mp hs
      have ⟨u, us, g, hu, hr⟩ := checkArgsMatchV2_cons_iff.mp ht
      have er := checkArgsMatchV2_nil_iff.mp hr
      have ⟨l, ev, hl⟩ := checkValV2_int_iff.mp hv
      have ⟨b, ew, hb⟩ := checkValV2_int_iff.mp hw
      have ⟨unit, eu⟩ := checkValV2_bool_iff.mp hu
      cases asked with | mk args cm =>
      dsimp only at e
      subst e f g er ev ew eu
      exact (exactly (answered l b unit cm hl hb hV.1)).1.1
    | j + 1 => cases found
  · intro l b unit cm hl hb hCM
    exact exactly (answered l b unit cm hl hb hCM)

end Proof
