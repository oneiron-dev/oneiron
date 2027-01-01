module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Each failure after the first doubles the delay, capped at the caller's limit.
Natural arithmetic gives the mathematical delay even when a u64 would overflow. -/
def delay (failures first cap : Nat) : Nat :=
  min (first * 2 ^ (failures - 1)) cap

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::trigger::retry_after" ∧
    ∀ (failures first cap : Nat) (cm : CallerMemory),
      failures < 2 ^ 32 → first < 2 ^ 64 → cap < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i32 failures, num .i64 first, num .i64 cap], callerMem := cm }
      let expected := TerminalOut.returned ⟨num .i64 (delay failures first cap), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
