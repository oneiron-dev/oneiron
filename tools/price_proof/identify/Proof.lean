module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

private theorem both {a b : Bool} (h : (a && b) = true) : a = true ∧ b = true := by
  cases a <;> cases b <;> cases h
  exact ⟨rfl, rfl⟩

/-- The two fields of every valid CircleAccess are actual booleans. -/
theorem access {v : Val} {layout : StructLayout}
    (h : checkValV2 v (.struct_ layout [.bool, .bool]) = true) :
    ∃ a b, v = .tuple [.bool a, .bool b] := by
  cases v with
  | tuple vs =>
    match vs with
    | [x, y] =>
      change (checkValV2 x .bool && (checkValV2 y .bool && true)) = true at h
      have ⟨hx, ht⟩ := both h
      have ⟨a, ea⟩ := checkValV2_bool_iff.mp hx
      have ⟨b, eb⟩ := checkValV2_bool_iff.mp (both ht).1
      exact ⟨a, b, by rw [ea, eb]⟩
    | [] => cases h
    | [_] =>
      change (checkValV2 _ .bool && false) = true at h
      cases (both h).2
    | _ :: _ :: _ :: _ =>
      change (checkValV2 _ .bool && (checkValV2 _ .bool && false)) = true at h
      cases (both (both h).2).2
  | boxPtr _ o => cases o <;> cases h
  | optionVal o => cases o <;> cases h
  | _ => cases h

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun asked hV _ => ?_⟩
      have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp hV.2.1
      have er := checkArgsMatchV2_nil_iff.mp hs
      have ⟨a, b, eq⟩ := access hv
      cases asked with | mk args cm =>
      dsimp only at e
      subst e er eq
      exact (exactly (answered a b cm hV.1)).1.1
    | j + 1 => cases found
  · intro a b cm hCM
    exact exactly (answered a b cm hCM)

end Proof
