module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- Asked, Running and Stopping move up two tags. Ended (3) maps to 6 and Unconfirmed (4) to 5.
Neither Waiting nor PlacedNoAttempt can describe an attempt. -/
def statusTag (k : Nat) : Nat :=
  if k < 3 then k + 2 else if k = 3 then 6 else 5

/-- Termination, exact output and unchanged valid caller memory. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::phase::phase_of_attempt" ∧
    stage.discriminants = [0, 1, 2, 3, 4] ∧
    state.discriminants = [0, 1, 2, 3, 4, 5, 6] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 5 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal state (statusTag k), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
