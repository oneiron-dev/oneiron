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
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v1, vs1, e1, hv1, hs1⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have er := checkArgsMatchV2_nil_iff.mp hs1
      have ⟨threaded, eq1⟩ := checkValV2_bool_iff.mp hv1
      cases asked with | mk args cm =>
      dsimp only at e1
      subst e1 er eq1
      exact (exactly (answered threaded cm hV.1)).1.1
    | j + 1 => cases found
  · intro threaded cm hCM
    exact exactly (answered threaded cm hCM)

end Proof
