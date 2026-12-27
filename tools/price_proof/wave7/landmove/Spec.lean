module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- The isolated decision in land. Delete (0) pairs move Delete (4) with Deleted (3);
Erase (1) pairs Erase (7) with Erased (5). Neither can land in Gone (4). -/
def result (moveTy state : EnumTy) (k : Nat) : Val :=
  .tuple [.enumVal moveTy (if k = 0 then 4 else 7), .enumVal state (if k = 0 then 3 else 5)]

noncomputable def property (prog : Program) : Prop :=
  ∃ body stage moveTy state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::landmove::land_move" ∧
    stage.discriminants = [0, 1] ∧ moveTy.discriminants = [0, 1, 2, 3, 4, 5, 6, 7] ∧
    state.discriminants = [0, 1, 2, 3, 4, 5] ∧
    ∀ (k : Nat) (cm : CallerMemory), k < 2 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.tuple [.enumVal stage k]], callerMem := cm }
      let expected := TerminalOut.returned ⟨result moveTy state k, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
