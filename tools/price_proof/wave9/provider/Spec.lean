module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- Only Lost (0) and Reclaimed (1) are provider losses. In particular, a switch is not a loss. -/
def providerLoss (k : Nat) : Bool :=
  Nat.blt k 2

/-- Termination, exact output and unchanged empty memory (scalar profile). -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::provider::Ending::is_a_loss" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5, 6, 7] ∧
    ∀ (k : Nat), k < 8 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (providerLoss k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
