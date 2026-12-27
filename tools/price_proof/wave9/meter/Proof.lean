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
      have ⟨v1, vs1, e1, hv1, hs1⟩ := checkArgsMatch_cons_iff.mp hV
      have ⟨v2, vs2, e2, hv2, hs2⟩ := checkArgsMatch_cons_iff.mp hs1
      have ⟨v3, vs3, e3, hv3, hs3⟩ := checkArgsMatch_cons_iff.mp hs2
      have ⟨v4, vs4, e4, hv4, hs4⟩ := checkArgsMatch_cons_iff.mp hs3
      have er := checkArgsMatch_nil_iff.mp hs4
      have ⟨suspended, eq1⟩ := checkVal_bool_iff.mp hv1
      have ⟨booked, eq2⟩ := checkVal_bool_iff.mp hv2
      have ⟨cancelled, eq3⟩ := checkVal_bool_iff.mp hv3
      have ⟨attempted, eq4⟩ := checkVal_bool_iff.mp hv4
      subst e1 e2 e3 e4 er eq1 eq2 eq3 eq4
      exact (exactly (answered suspended booked cancelled attempted)).1.1
    | j + 1 => cases found
  · intro suspended booked cancelled attempted
    exact exactly (answered suspended booked cancelled attempted)

end Proof
