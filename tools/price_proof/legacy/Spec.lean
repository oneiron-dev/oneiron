module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Ordinary evaluation for a legacy opening is requested on either route.
Requesting evaluation is not granting the power. -/
def answer (legacy_named legacy_vault : Bool) : Bool := legacy_named || legacy_vault

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_legacy::legacy" ∧
    ∀ (legacy_named legacy_vault : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool legacy_named, .bool legacy_vault] }
      let expected := TerminalOut.returned ⟨.bool (answer legacy_named legacy_vault), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
