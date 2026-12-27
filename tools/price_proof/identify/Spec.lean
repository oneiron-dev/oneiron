module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Identifying the source requires both independent admissions: circle visibility
and inspection. Neither alone suffices. The field order is checked at extraction. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::circle::CircleAccess::may_identify" ∧
    ∀ (visibility inspect : Bool) (cm : CallerMemory), validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.tuple [.bool visibility, .bool inspect]], callerMem := cm }
      let expected := TerminalOut.returned ⟨.bool (visibility && inspect), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
