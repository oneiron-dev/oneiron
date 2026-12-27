module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Skip a contribution on entry only if it was already visited and there
is no outstanding walk behind it. A first visit must never be skipped. -/
def answer (new walk_behind : Bool) : Bool := !new && !walk_behind

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_skip::skip" ∧
    ∀ (new walk_behind : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool new, .bool walk_behind] }
      let expected := TerminalOut.returned ⟨.bool (answer new walk_behind), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
