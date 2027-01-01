module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_,
    ⟨Captured.body_0, rfl, rfl, by decide, by decide, by decide, monotone_cost, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun q hV _ => ?_⟩
      have ⟨x, e, hx⟩ := one_arg hV.2.1
      have ⟨ms, hm, ex⟩ := num_in hx
      cases q with | mk args cm =>
      dsimp only at e
      subst e ex
      exact sound (answered hm hV.1)
    | j + 1 => cases found
  · intro ms cm hm hCM
    exact ⟨bounded ms, exactly (answered hm hCM)⟩

end Proof
