module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Activate the shortlisting pass exactly for a nonempty, strictly shorter
prefix and a nonzero shortlist. The original dimension count is arbitrary. -/
def active (fast shortlist dimensions : Nat) : Bool :=
  decide (0 < fast) && decide (0 < shortlist) && decide (fast < dimensions)

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::w5_funnelactive::MrlFunnel::active" ∧
    ∀ (f k d : Nat) (cm : CallerMemory), f < 2 ^ 64 → k < 2 ^ 64 → d < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.tuple [num .isize f, num .isize k], num .isize d], callerMem := cm }
      let expected := TerminalOut.returned ⟨.bool (active f k d), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
