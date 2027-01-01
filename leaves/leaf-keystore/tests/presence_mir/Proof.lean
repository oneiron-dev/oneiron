module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

private theorem read_instant {v : Val} (h : checkValV2 v Captured.ty_0 = true) :
    ∃ a b, a < intWidthModulus .i64 ∧ b < intWidthModulus .i64 ∧ v = instant a b := by
  have ⟨fields, ev, raw⟩ := checkValV2_struct_iff.mp h
  have ⟨x, rest, ex, hx, more⟩ := checkValV2List_cons_iff.mp raw
  have ⟨y, tail, ey, hy, done⟩ := checkValV2List_cons_iff.mp more
  have et := checkValV2List_nil_iff.mp done
  have ⟨a, ha, ea⟩ := num_of hx
  have ⟨b, hb, eb⟩ := num_of hy
  subst ev ex ey et ea eb
  exact ⟨a, b, ha, hb, rfl⟩

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have ⟨u, rest, eu, hu, hr⟩ := checkArgsMatchV2_cons_iff.mp hs
      have er := checkArgsMatchV2_nil_iff.mp hr
      have ⟨a, b, ha, hb, ev⟩ := read_instant hv
      have ⟨c, d, hc, hd, ew⟩ := read_instant hu
      cases asked with | mk args cm =>
      dsimp only at e
      subst e eu er ev ew
      exact sound (answered a b c d cm ha hb hc hd hV.1)
    | j + 1 => cases found
  · intro a b c d cm ha hb hc hd hCM
    exact exactly (answered a b c d cm ha hb hc hd hCM)

end Proof
