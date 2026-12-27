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
      have ⟨w, rest, ew, hw, hr⟩ := checkArgsMatch_cons_iff.mp hs
      have er := checkArgsMatch_nil_iff.mp hr
      have ⟨a, ea⟩ := checkVal_bool_iff.mp hv
      have ⟨b, eb⟩ := checkVal_bool_iff.mp hw
      rw [e, ew, er, ea, eb]
      exact (exactly (answered a b)).1.1
    | j + 1 => cases found
  · intro a b
    exact exactly (answered a b)

end Proof
