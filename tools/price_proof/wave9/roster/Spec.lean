module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- No read means Unread (0), even if handles are requested. A read takes People (1) or WithHandles (2). -/
def rosterTag (read handles : Bool) : Nat :=
  if read then (if handles then 2 else 1) else 0

/-- Termination, exact output and unchanged valid caller memory. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::roster::Roster::of" ∧
    state.discriminants = [0, 1, 2] ∧
    ∀ (read handles : Bool) (cm : CallerMemory), validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool read, .bool handles], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal state (rosterTag read handles), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
