module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Forced to A (tag 0) at RESTRICTED and above, including every reserved
byte and SEALED. Below the boundary keep the requested tier (A or B). -/
def effective (requested level : Nat) : Nat := if 3 ≤ level then 0 else requested

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body tier,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::auth_tier::effective_tier" ∧
    tier.discriminants = [0, 1] ∧
    ∀ (k n : Nat) (cm : CallerMemory), k < 2 → n < 256 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal tier k, num .i8 n], callerMem := cm }
      let expected := TerminalOut.returned ⟨.enumVal tier (effective k n), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
