module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

def instant (wall monotonic : Nat) : Val := .tuple [num .i64 wall, num .i64 monotonic]

/-- The earlier of the two independent countdowns ends the wait. A clock
that moves backwards still has the full fifteen minutes left. -/
def wait (wall mono now tick : Nat) : Nat :=
  min (900000 - (now - wall)) (900000 - (tick - mono))

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::timing::wait_left_ms" ∧
    ∀ (wall mono now tick : Nat) (cm : CallerMemory), wall < 2 ^ 64 → mono < 2 ^ 64 →
      now < 2 ^ 64 → tick < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [instant wall mono, instant now tick], callerMem := cm }
      let expected := TerminalOut.returned ⟨num .i64 (wait wall mono now tick), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
