module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Only GuestDisclaimed (2) opts in. Neither Organ (0) nor Guest (1) does. -/
def accepts (k : Nat) : Bool := decide (k = 2)

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::disclaim::ChildPolicy::disclaims_responsibility" ∧
    state.discriminants = [0, 1, 2] ∧
    ∀ (k : Nat), k < 3 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (accepts k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
