module
prelude
public import Scalar

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev bits (n : Nat) := BitVec.ofNat 128 n

theorem small {n : Nat} (hn : n < 256) : (bits n).toNat = n :=
  Nat.mod_eq_of_lt (Nat.lt_trans hn (by decide : 256 < 2 ^ 128))

theorem trunc {n : Nat} (hn : n < 256) : truncateBits .i8 (bits n) = bits n :=
  truncateBits_of_toNat_lt (by rw [small hn]; exact hn)

/-- Pass over a case that differs from the input. Both fit, so truncation cannot make them equal. -/
theorem miss {n c : Nat} {tail : List (BitVec 128 × BasicBlockId)}
    (hn : n < 256) (hc : c < 256) (ne : n ≠ c) :
    evalSwitchBranches .i8 (bits n) 1 ((bits c, 2) :: tail) = evalSwitchBranches .i8 (bits n) 1 tail := by
  have diff : bits n ≠ bits c := fun e => ne (by rw [← small hn, ← small hc, e])
  rw [evalSwitchBranches]
  rw [trunc hn, trunc hc, bne_self_eq_false, beq_eq_false_iff_ne.mpr diff]
  rfl

noncomputable abbrev slots (n : Nat) := initLocalsLoop Captured.body_0 [num .i8 n] 0 Captured.body_0.locals

/-- Keep the branch list abstract during reduction. Check it against the captured
block by structural equality, before evaluating a symbolic byte against it. -/
theorem dispatch {n : Nat} {labels : List (BitVec 128 × BasicBlockId)} {target : BasicBlockId}
    (go : evalSwitchBranches .i8 (bits n) 1 labels = .ok target)
    (block : Trusted.MirSemantics.getElem? Captured.body_0.basicBlocks 0 = some {
      statements := [.nop], terminator := .switchInt (.copy ⟨1, []⟩) ⟨labels, 1⟩, cleanup := false }) :
    evalStep program 0 (mkState 0 1 (slots n)) = .step (mkState target 0 (slots n)) := by
  have hbody : activeFrameBody program ⟨0, 0, 1, slots n, none, none, none⟩ = some Captured.body_0 := rfl
  unfold evalStep
  simp only [mkState, hbody, block]
  change attachCallers [] (match evalSwitchBranches .i8 (bits n) 1 labels with
    | .error k => .fault k
    | .ok dest => .step (mkState dest 0 (slots n))) = _
  rw [go]
  rfl

end Proof

end
