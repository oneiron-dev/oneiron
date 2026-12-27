module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- Preserve the role: ClaimSet, EntitySet, Timeline, QueryResult and ActionTarget (tags 0 through 4). -/
def readTag (k : Nat) : Nat :=
  k

/-- Termination, exact output and unchanged valid caller memory. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::role::role_of" ∧
    stage.discriminants = [0, 1, 2, 3, 4] ∧
    state.discriminants = [0, 1, 2, 3, 4] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 5 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal state (readTag k), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
