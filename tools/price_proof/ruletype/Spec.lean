module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Int (1), Bool (0), List (4) or Map (5) for the seven fixed-type rules;
the two remaining rules do not constrain the type. -/
def valueType (k : Nat) : Option Nat :=
  if k < 2 then some 1 else if k < 4 then some 0 else if k < 6 then some 4
  else if k = 6 then some 5 else none

def answer (ty : EnumTy) (k : Nat) : Val := match valueType k with
  | none => .adtVal 0 (.tuple [])
  | some j => .adtVal 1 (.tuple [.enumVal ty j])

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::w5_ruletype::CompareRule::takes" ∧
    stage.discriminants = [0, 1, 2, 3, 4, 5, 6, 7, 8] ∧ state.discriminants = [0, 1, 2, 3, 4, 5, 6] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 9 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k], callerMem := cm }
      let expected := TerminalOut.returned ⟨answer state k, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
