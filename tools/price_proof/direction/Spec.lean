module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Exact direction from the two order tests (new ≤ old and old ≤ new).
Both: Same (2); only forward: Tightens (0); only reverse: Loosens (1);
neither: CannotCompare (3), not a safe move. Never Changed (4). -/
def direction (forward reverse : Bool) : Nat :=
  if forward then (if reverse then 2 else 0) else (if reverse then 1 else 3)

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body dir,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::compare::direction_from" ∧
    dir.discriminants = [0, 1, 2, 3, 4] ∧
    ∀ (forward reverse : Bool) (cm : CallerMemory), validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool forward, .bool reverse], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal dir (direction forward reverse), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
