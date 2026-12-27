module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, standing, rfl, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun args hV _ => ?_⟩
      have ⟨v, e, hv⟩ := single (ty := .enum standing) hV
      have ⟨_, k, eq⟩ := checkVal_enum_iff.mp hv
      rw [e, eq]
      exact (exactly (answered k.val k.isLt)).1.1
    | j + 1 => cases found
  · intro k hk
    exact exactly (answered k hk)

end Proof
