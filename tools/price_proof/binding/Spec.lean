module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- First two tests for an active binding: neither expiry nor a proved end.
The subsequent search for local ends is a separate requirement. -/
def answer (expired proved : Bool) : Bool := !expired && !proved

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_binding::binding" ∧
    ∀ (expired proved : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool expired, .bool proved] }
      let expected := TerminalOut.returned ⟨.bool (answer expired proved), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
