module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Advance a moment by the delay, stopping at the last representable moment
rather than wrapping to the beginning. This also covers a zero delay. -/
def deadline (x y : Nat) : Nat := if x + y < 2 ^ 64 then x + y else 2 ^ 64 - 1

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::deadline::later" ∧
    ∀ (x y : Nat) (cm : CallerMemory), x < 2 ^ 64 → y < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.tuple [num .i64 x], num .i64 y], callerMem := cm }
      let expected := TerminalOut.returned ⟨.tuple [num .i64 (deadline x y)], cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
