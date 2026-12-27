module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Setting's counting table after a decider was found. With neither power nor
an own row, always Proposal (3). OwnCounting doubt forces Held (2) otherwise.
Full (0) needs live power and no doubt. The remaining cases give SafeMove (1). -/
def weight (power own : Bool) (k : Nat) : Nat :=
  if !(power || own) then 3 else if k = 2 then 2 else if power && k == 0 then 0 else 1

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body doubt count,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_weight::weight" ∧
    doubt.discriminants = [0, 1, 2] ∧ count.discriminants = [0, 1, 2, 3] ∧
    ∀ (power own : Bool) (k : Nat) (cm : CallerMemory), k < 3 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool power, .bool own, .enumVal doubt k], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal count (weight power own k), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
