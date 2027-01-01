module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

def instant (wall monotonic : Nat) : Val := .tuple [num .i64 wall, num .i64 monotonic]

/-- Both readings must be in their own half-open interval of fifteen minutes.
Natural-number deadlines may exceed the largest representable timestamp. -/
def openAt (wall mono now tick : Nat) : Bool :=
  decide (wall ≤ now ∧ now < wall + 900000 ∧ mono ≤ tick ∧ tick < mono + 900000)

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::timing::within_window" ∧
    ∀ (wall mono now tick : Nat) (cm : CallerMemory), wall < 2 ^ 64 → mono < 2 ^ 64 →
      now < 2 ^ 64 → tick < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [instant wall mono, instant now tick], callerMem := cm }
      let expected := TerminalOut.returned ⟨.bool (openAt wall mono now tick), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
