module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- For a declared risky key, report a relaxation on either a softened mark
or a looser value. Neither reason may hide the other. -/
def answer (mark_now_normal value_looser : Bool) : Bool := mark_now_normal || value_looser

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_taint::taint" ∧
    ∀ (mark_now_normal value_looser : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool mark_now_normal, .bool value_looser] }
      let expected := TerminalOut.returned ⟨.bool (answer mark_now_normal value_looser), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
