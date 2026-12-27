module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Page data batches under PageData or Declared. Other declared writes
require Declared. DirectOnly never batches, nor does any write under None. -/
def eligible (kind policy : Nat) : Bool :=
  (kind == 0 && policy != 0) || (kind == 1 && policy == 2)

noncomputable def property (prog : Program) : Prop :=
  ∃ body state policy,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::tables::WriteClass::is_eligible_under" ∧
    state.discriminants = [0, 1, 2] ∧
    policy.discriminants = [0, 1, 2] ∧
    ∀ (x y : Nat) (cm : CallerMemory), x < 3 → y < 3 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state x, .enumVal policy y], callerMem := cm }
      let expected := TerminalOut.returned ⟨.bool (eligible x y), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
