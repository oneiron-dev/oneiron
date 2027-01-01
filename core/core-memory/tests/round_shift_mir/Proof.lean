module
prelude
import Steps
public import Expected

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

private theorem unsigned {v : Val} (h : checkVal v (.int .i32 false) = true) :
    ∃ n, n < 2^32 ∧ v = num .i32 n := by
  have ⟨bits, hv, ht⟩ := checkVal_int_iff.mp h
  refine ⟨bits.toNat, ?_, ?_⟩
  · rw [← ht, toNat_truncateBits]
    exact Nat.mod_lt _ (by decide)
  · rw [hv]
    exact congrArg (fun b => Val.scalar ⟨.i32, false, b⟩) (ofNat_toNat bits).symm

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 =>
      cases found
      refine ⟨rfl, admitted, fun args valid _ => ?_⟩
      have ⟨v, vs, first, hv, tail⟩ := checkArgsMatch_cons_iff.mp valid
      have ⟨w, last, hw⟩ := single (ty := .int .i32 false) tail
      have ⟨x, hx, left⟩ := unsigned hv
      have ⟨s, hs, right⟩ := unsigned hw
      rw [first, last, left, right]
      exact (exactly (answered x s hx hs)).1.1
    | j+1 => cases found
  · intro x s hx lo hi
    have run := answered x s (by change x < 2^32; omega) (by change s < 2^32; omega)
    rw [valid_round x s hx lo hi] at run
    exact exactly run
end Proof
