module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Set bit 62, preserving all other generation bits, including bit 63.
This does not assume or establish that generations themselves are below 2^62. -/
def answer (n : Nat) : Nat :=
  (2 ^ 62) ||| n

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::imagebit::image_piece" ∧
    prog.pointerWidthBits = 64 ∧
    ∀ (n : Nat), n < 2 ^ 64 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i64 n] }
      let expected := TerminalOut.returned ⟨num .i64 (answer n), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
