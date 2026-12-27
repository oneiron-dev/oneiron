module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- FirstCommit, Received and ReadLeft are not call outcomes. Preserve each
of the six call endings including Held and IntentWritten, even though open. -/
def outcomeTag (k : Nat) : Option Nat := if k < 6 then some k else none

def answer (ty : EnumTy) (k : Nat) : Val := match outcomeTag k with
  | none => .adtVal 0 (.tuple [])
  | some j => .adtVal 1 (.tuple [.enumVal ty j])

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage result,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::outcome::outcome_of" ∧
    stage.discriminants = [0, 1, 2, 3, 4, 5, 6, 7, 8] ∧
    result.discriminants = [0, 1, 2, 3, 4, 5] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 9 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k], callerMem := cm }
      let expected := TerminalOut.returned ⟨answer result k, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
