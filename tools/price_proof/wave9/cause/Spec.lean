module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- The first five loss reports name a cause. TransportInterruption and CouldNotTell do not. -/
def namedCause (k : Nat) : Bool :=
  Nat.blt k 5

/-- Termination, exact output and unchanged empty memory (scalar profile). -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::cause::Loss::names_a_cause" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5, 6] ∧
    ∀ (k : Nat), k < 7 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (namedCause k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
