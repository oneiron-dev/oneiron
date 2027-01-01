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
      have ⟨x, y, z, e, hx, hy, hz⟩ := three_args hV.2.1
      have ⟨o, ho, ex⟩ := num_in hx
      have ⟨n, hn, ey⟩ := num_in hy
      have ⟨d, hd, ez⟩ := num_in hz
      cases q with | mk args cm =>
      dsimp only at e
      subst e ex ey ez
      exact sound (answered ho hn hd hV.1)
    | j + 1 => cases found
  · intro o n d cm ho hn hd hCM
    exact exactly (answered ho hn hd hCM)

end Proof
