module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Raw assignments use the text delimiters plus NUL for binary strings. -/
def accepted (n : Nat) : Bool :=
  decide (n = 0 ∨ n = 10 ∨ n = 13 ∨ n = 38 ∨ n = 44 ∨ n = 59 ∨
          n = 91 ∨ n = 93 ∨ n = 123 ∨ n = 125)

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::segment::is_raw_segment_break_byte" ∧
    ∀ (n : Nat), n < 256 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i8 n] }
      let expected := TerminalOut.returned ⟨.bool (accepted n), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
