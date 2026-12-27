module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- The predecessor in the outer time line. Queue has no predecessor;
MemoryReads (4) is nested, not a boundary, so CommitPrepare follows PackBody. -/
def previous (k : Nat) : Option Nat :=
  if k = 0 ∨ k = 4 then none else if k = 5 then some 3 else some (k - 1)

def answer (ty : EnumTy) (k : Nat) : Val := match previous k with
  | none => .adtVal 0 (.tuple [])
  | some j => .adtVal 1 (.tuple [.enumVal ty j])

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::w5_stepbefore::Step::after" ∧
    stage.discriminants = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 12 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k], callerMem := cm }
      let expected := TerminalOut.returned ⟨answer stage k, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
