module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Decode each stored state as its exact replica state: NotFilled, Behind, CaughtUp, BehindErase.
Only CaughtUp decodes as current; erase lag is distinct from ordinary lag. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::<peer::BehindState as core::convert::From<peer::StoredBehind>>::from" ∧
    stage.discriminants = [0, 1, 2, 3] ∧ state.discriminants = [0, 1, 2, 3] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 4 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal state k, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
