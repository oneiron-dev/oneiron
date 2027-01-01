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
      refine ⟨rfl, admitted, fun q hV _ => ?_⟩
      have ⟨v, e, hv⟩ := one_arg hV.2.1
      have ⟨n, hn, eq⟩ := num_in hv
      cases q with | mk args cm =>
      dsimp only at e
      subst e eq
      exact sound (answered n cm hn hV.1)
    | j + 1 => cases found
  · intro n cm hn hCM
    exact exactly (answered n cm hn hCM)

end Proof
