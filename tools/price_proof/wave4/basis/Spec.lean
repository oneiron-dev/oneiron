module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Testing the left basis against the right permits equality and tightening
from ActingOnly (1) to Contributors (0), never the reverse. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::basis::ContributorBasis::is_no_wider_than" ∧
    state.discriminants = [0, 1] ∧
    ∀ (x y : Nat) (cm : CallerMemory), x < 2 → y < 2 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state x, .enumVal state y], callerMem := cm }
      let expected := TerminalOut.returned ⟨.bool (Nat.ble x y), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
