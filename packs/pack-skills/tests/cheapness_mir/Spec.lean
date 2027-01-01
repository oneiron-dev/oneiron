module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Score in millionths, with a one-hour run worth half the maximum.
Longer occupancy must never improve the score, even at the clock limit. -/
def score (ms : Nat) : Nat := 3600000000000 / (3600000 + ms)

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::training::cheapness" ∧
    score 0 = 1000000 ∧ score 3600000 = 500000 ∧ score (2 ^ 64 - 1) = 0 ∧
    (∀ a b, a ≤ b → score b ≤ score a) ∧
    ∀ (ms : Nat) (cm : CallerMemory), ms < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i64 ms], callerMem := cm }
      let expected := TerminalOut.returned ⟨num .i32 (score ms), cm⟩
      score ms ≤ 1000000 ∧
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
