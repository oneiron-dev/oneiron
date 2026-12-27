module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- A roster line counts exactly when its footing survives and no concurrent
end defeats it. The two facts have already been computed by the fold. -/
def answer (footing_fell met_an_end : Bool) : Bool := !footing_fell && !met_an_end

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_roster::roster" ∧
    ∀ (footing_fell met_an_end : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool footing_fell, .bool met_an_end] }
      let expected := TerminalOut.returned ⟨.bool (answer footing_fell met_an_end), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
