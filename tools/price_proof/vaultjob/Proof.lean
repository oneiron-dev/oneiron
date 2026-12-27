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
      refine ⟨rfl, admitted, fun q valid _ => ?_⟩
      have ⟨_, _, _, _, _, _, run⟩ := answered valid
      exact (exactly run).1.1
    | j + 1 => cases found
  · intro q valid
    have ⟨aid, o, k, eq, hk, load, run⟩ := answered valid
    exact ⟨aid, o, k, eq, hk, load, exactly run⟩

end Proof
