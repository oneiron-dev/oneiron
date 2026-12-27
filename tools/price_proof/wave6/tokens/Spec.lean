module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Round once in unbounded arithmetic, including at usize::MAX. -/
def ceilDiv (a b : Nat) : Nat := (a + (b - 1)) / b

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::tokens::tokens_for_bytes" ∧
    prog.pointerWidthBits = 64 ∧
    ∀ (n : Nat) (cm : CallerMemory), n < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .isize n], callerMem := cm }
      let expected := TerminalOut.returned ⟨num .isize ((n + 3) / 4), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
