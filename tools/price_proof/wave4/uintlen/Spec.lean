module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- MessagePack byte count for one unsigned integer. Every boundary belongs
to the shorter form, including 2^32 - 1. -/
def answer (n : Nat) : Nat :=
  if n ≤ 127 then 1 else if n ≤ 255 then 2 else if n ≤ 65535 then 3 else
  if n ≤ 4294967295 then 5 else 9

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::uintlen::uint" ∧
    prog.pointerWidthBits = 64 ∧
    ∀ (n : Nat), n < 2 ^ 64 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i64 n] }
      let expected := TerminalOut.returned ⟨num .isize (answer n), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
