module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- The thread flag selects Thread (1); without it the record belongs to the trunk, Record (0). -/
def recordTag (threaded : Bool) : Nat :=
  if threaded then 1 else 0

/-- Termination, exact output and unchanged valid caller memory. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::thread::RecordKind::from_thread" ∧
    state.discriminants = [0, 1] ∧
    ∀ (threaded : Bool) (cm : CallerMemory), validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool threaded], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal state (recordTag threaded), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
