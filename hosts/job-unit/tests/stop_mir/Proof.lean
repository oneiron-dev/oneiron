module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

private theorem fits_grace (grace : Nat) :
    fitsGrace grace (min (grace / 8) 50) (max (grace - 3 * min (grace / 8) 50) 1) := by
  unfold fitsGrace
  omega

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, e, hv⟩ := one_arg hV.2.1
      have ⟨g, hg, ev⟩ := num_of hv
      cases asked with | mk args cm =>
      dsimp only at e
      subst e ev
      exact sound (answered g cm hg hV.1)
    | j + 1 => cases found
  · intro g cm hg hCM
    exact ⟨_, _, fits_grace g, exactly (answered g cm hg hCM)⟩

end Proof
