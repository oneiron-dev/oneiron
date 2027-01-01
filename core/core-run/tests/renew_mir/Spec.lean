module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Keep the old deadline or cover the requested duration, whichever is later.
Only the clock limit may truncate that duration. -/
def renewal (old now ms : Nat) : Nat := min (max old (now + ms)) (2 ^ 64 - 1)

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::executor::renewed_until" ∧
    ∀ (old now ms : Nat) (cm : CallerMemory),
      old < 2 ^ 64 → now < 2 ^ 64 → ms < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i64 old, num .i64 now, num .i64 ms], callerMem := cm }
      let expected := TerminalOut.returned ⟨num .i64 (renewal old now ms), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
