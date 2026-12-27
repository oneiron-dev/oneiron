module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Lowering the contribution of an act takes the more restrictive of the two counts.
Tags increase as authority decreases: Full (0), SafeMove (1), Held (2), Proposal (3).
Thus either Proposal vetoes, and neither side can be promoted by combining them. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::counts::CountsFor::lower" ∧
    state.discriminants = [0, 1, 2, 3] ∧
    ∀ (x y : Nat), x < 4 → y < 4 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state x, .enumVal state y] }
      let expected := TerminalOut.returned ⟨.enumVal state (Nat.max x y), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
