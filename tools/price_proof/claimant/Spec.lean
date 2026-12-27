module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- A held row passes the claimant test for a named holder or an owner.
The independent reader and source checks still have to succeed. -/
def answer (named the_owner : Bool) : Bool := named || the_owner

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_claimant::claimant" ∧
    ∀ (named the_owner : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool named, .bool the_owner] }
      let expected := TerminalOut.returned ⟨.bool (answer named the_owner), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
