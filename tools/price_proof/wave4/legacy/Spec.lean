module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Old tags Once, Always and Deny (0,1,2) become Reply tags 0,3,2.
No old opening choice decodes to StopAsking (1). -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::<legacy::Reply as core::convert::From<legacy::LegacyOpeningChoice>>::from" ∧
    stage.discriminants = [0, 1, 2] ∧ state.discriminants = [0, 1, 2, 3] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 3 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal state (if k = 1 then 3 else k), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
