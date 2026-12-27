module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- The thread basis match records Roster (0) for a member, Outside (1)
otherwise. It does not decide who is entitled to an outside standing. -/
def basis (member : Bool) : Nat := if member then 0 else 1

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body basisTy,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_thread_basis::basis" ∧
    basisTy.discriminants = [0, 1] ∧
    ∀ (member : Bool) (cm : CallerMemory), validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool member], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal basisTy (basis member), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
