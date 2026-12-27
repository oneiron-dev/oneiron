module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Distinct endpoints, start in 0..23, end in 0..24. Overnight spans are legal. -/
def named (a b : Nat) : Bool := decide (a ≠ b ∧ a < 24 ∧ b ≤ 24)

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::hours::hours_named" ∧
    ∀ (a b : Nat), a < 256 → b < 256 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i8 a, num .i8 b] }
      let expected := TerminalOut.returned ⟨.bool (named a b), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
