module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- An ordinary guest (1) unless the caller explicitly requests GuestDisclaimed (2).
Neither choice constructs Organ (0). -/
def policy (optIn : Bool) : Nat := if optIn then 2 else 1

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body dir,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::guest::ChildPolicy::guest" ∧
    dir.discriminants = [0, 1, 2] ∧
    ∀ (optIn : Bool) (cm : CallerMemory), validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool optIn], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal dir (policy optIn), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
