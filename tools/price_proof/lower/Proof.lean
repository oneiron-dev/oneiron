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
      refine ⟨rfl, admitted, fun args hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatch_cons_iff.mp hV
      have ⟨w, ew, hw⟩ := single (ty := .enum state) hs
      have ⟨_, x, ex⟩ := checkVal_enum_iff.mp hv
      have ⟨_, y, ey⟩ := checkVal_enum_iff.mp hw
      rw [e, ew, ex, ey]
      exact (exactly (answered x.val y.val x.isLt y.isLt)).1.1
    | j + 1 => cases found
  · intro x y hx hy
    exact exactly (answered x y hx hy)

end Proof
