module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- NoHold, Held and HeldOutcomeUnknown report Held, never released or spent.
Only Spent reports Spent. GivenBack and WrittenOff both report GivenBack. -/
def summary (stage : Nat) : Nat := if stage < 3 then 0 else if stage = 3 then 1 else 2

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::summary::summary_state" ∧
    stage.discriminants = [0, 1, 2, 3, 4, 5] ∧ state.discriminants = [0, 1, 2] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 6 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal state (summary k), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
