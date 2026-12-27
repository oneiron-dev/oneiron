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
      have ⟨v, w, e, hv, hw⟩ := two_args hV.2.1
      have ⟨a, b, pair, ha, hb⟩ := pair_of hv
      have ⟨f, hf, ea⟩ := num_in ha
      have ⟨k, hk, eb⟩ := num_in hb
      have ⟨d, hd, ew⟩ := num_in hw
      cases asked with | mk args cm =>
      dsimp only at e
      subst e pair ea eb ew
      exact sound (answered f k d cm hf hk hd hV.1)
    | j + 1 => cases found
  · intro f k d cm hf hk hd hCM
    exact exactly (answered f k d cm hf hk hd hCM)

end Proof
