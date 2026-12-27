module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- For a Person (0), room membership allows (0) even with private membership. Private membership
alone denies (1). All other inputs including Machine and Pack require VerifyIfWrites (2). -/
def precheckTag (k : Nat) (member privateMember : Bool) : Nat :=
  if k ≠ 0 then 2 else if member then 0 else if privateMember then 1 else 2

/-- Termination, exact output and unchanged valid caller memory. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body stage state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::askagain::decide_ask_again" ∧
    stage.discriminants = [0, 1, 2] ∧
    state.discriminants = [0, 1, 2] ∧
    ∀ (k : Nat) (member privateMember : Bool) (cm : CallerMemory), k < 3 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal stage k, .bool member, .bool privateMember], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal state (precheckTag k member privateMember), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
