module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- The rooting exemption requires both a proved rooting batch and a checked
key before testing act kind and history. Neither flag alone suffices. -/
def answer (rootings_batch checked : Bool) : Bool := rootings_batch && checked

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_rooting::rooting" ∧
    ∀ (rootings_batch checked : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool rootings_batch, .bool checked] }
      let expected := TerminalOut.returned ⟨.bool (answer rootings_batch checked), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
