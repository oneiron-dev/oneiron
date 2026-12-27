module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- A later edit or a signed fold protects a retired setting from being
overwritten on open. This is the skip-write guard, not the migration. -/
def answer (later_edit from_the_fold : Bool) : Bool := later_edit || from_the_fold

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_preserve::preserve" ∧
    ∀ (later_edit from_the_fold : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool later_edit, .bool from_the_fold] }
      let expected := TerminalOut.returned ⟨.bool (answer later_edit from_the_fold), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
