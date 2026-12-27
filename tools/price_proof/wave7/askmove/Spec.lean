module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- The isolated decision in ask: Delete (0) asks for deletion (0), Erase (1) for erasure (1).
No immediate end, objection or restore is selected. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::askmove::ask_move" ∧
    stage.discriminants = [0, 1] ∧ state.discriminants = [0, 1, 2, 3, 4, 5, 6, 7] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 2 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal state k, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
