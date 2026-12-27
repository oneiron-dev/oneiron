module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- Allow (0) only a member Person or a Pack called by a body. DenyNotInRoom (1) otherwise,
including every Machine. Holder order: Person, Machine, Pack. -/
def writeTag (k : Nat) (nested member : Bool) : Nat :=
  if (k == 0 && member) || (k == 2 && nested) then 0 else 1

/-- Termination, exact output and unchanged valid caller memory. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::roomwrite::decide_write" ∧
    stage.discriminants = [0, 1, 2] ∧
    state.discriminants = [0, 1] ∧
    ∀ (k : Nat) (nested member : Bool) (cm : CallerMemory), k < 3 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k, .bool nested, .bool member], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal state (writeTag k nested member), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
