module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- The root is reaped, the tracker is empty, and the process group is no longer live. -/
def complete (reaped empty alive : Bool) : Bool := reaped && empty && !alive

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::stopped::host_stop_complete" ∧
    ∀ (reaped empty alive : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool reaped, .bool empty, .bool alive] }
      let expected := TerminalOut.returned ⟨.bool (complete reaped empty alive), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
