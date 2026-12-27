module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- AtLeastAsStrict (0) wins even when both tests hold. Only the reverse
being shown gives Looser (1). No evidence in either direction gives CannotCompare (2). -/
def ordering (forward reverse : Bool) : Nat :=
  if forward then 0 else if reverse then 1 else 2

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body dir,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::strict::Strictness::of" ∧
    dir.discriminants = [0, 1, 2] ∧
    ∀ (forward reverse : Bool) (cm : CallerMemory), validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool forward, .bool reverse], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal dir (ordering forward reverse), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
