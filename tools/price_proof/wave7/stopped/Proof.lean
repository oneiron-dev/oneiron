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
      refine ⟨rfl, admitted, fun args hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatch_cons_iff.mp hV
      have ⟨w, ws, ew, hw, hr⟩ := checkArgsMatch_cons_iff.mp hs
      have ⟨z, ez, hz⟩ := single (ty := .bool) hr
      have ⟨a, ha⟩ := checkVal_bool_iff.mp hv
      have ⟨b, hb⟩ := checkVal_bool_iff.mp hw
      have ⟨c, hc⟩ := checkVal_bool_iff.mp hz
      rw [e, ew, ez, ha, hb, hc]
      exact (exactly (answered a b c)).1.1
    | j + 1 => cases found
  · intro a b c
    exact exactly (answered a b c)

end Proof
