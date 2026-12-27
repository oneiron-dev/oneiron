module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem band_of {v : Val} (h : checkValV2 v Captured.ty_3 = true) :
    ∃ b, valid b ∧ v = input b := by
  cases v with
  | adtVal tag payload =>
    match tag with
    | 0 =>
      change checkValV2 payload Captured.ty_0 = true at h
      have ⟨x, hx, ok⟩ := newtype_of h
      have ⟨n, hn, ex⟩ := num_in ok
      exact ⟨.stamped n, hn, by rw [hx, ex]; rfl⟩
    | 1 =>
      change checkValV2 payload Captured.ty_1 = true at h
      exact ⟨.unstamped, trivial, by rw [empty_struct_of h]; rfl⟩
    | 2 =>
      change checkValV2 payload Captured.ty_2 = true at h
      exact ⟨.unproved, trivial, by rw [empty_struct_of h]; rfl⟩
    | k + 3 => cases h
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
      have ⟨v, e, hv⟩ := one_arg hV.2.1
      have ⟨b, hb, eq⟩ := band_of hv
      cases asked with | mk args cm =>
      dsimp only at e
      subst e eq
      exact sound (answered b cm hb hV.1)
    | j + 1 => cases found
  · intro b cm hb hCM
    exact exactly (answered b cm hb hCM)

end Proof
