module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- An area is rejected as unrelated exactly when it is neither the current
area nor an ancestor. The separate active-roster check is not inferred. -/
def answer (here ancestor : Bool) : Bool := !(here || ancestor)

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_area::area" ∧
    ∀ (here ancestor : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool here, .bool ancestor] }
      let expected := TerminalOut.returned ⟨.bool (answer here ancestor), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
