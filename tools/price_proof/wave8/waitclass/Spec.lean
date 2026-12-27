module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Unknown is an explicit wait class. Ready means queued. PersonWait and
OtherWait have their own classes. All twelve other states have no wait. -/
def waitTag : Nat → Option Nat
  | 0 => some 3
  | 1 => some 0
  | 4 => some 1
  | 5 => some 2
  | _ => none

def answer (ty : EnumTy) (k : Nat) : Val := match waitTag k with
  | none => .adtVal 0 (.tuple [])
  | some j => .adtVal 1 (.tuple [.enumVal ty j])

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage wait,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::waitclass::wait_class_of" ∧
    stage.discriminants = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15] ∧
    wait.discriminants = [0, 1, 2, 3] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 16 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k], callerMem := cm }
      let expected := TerminalOut.returned ⟨answer wait k, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
