module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- The MessagePack array header is 1, 3 or 5 bytes; both upper endpoints are inclusive. -/
def answer (n : Nat) : Nat :=
  if n ≤ 15 then 1 else if n ≤ 65535 then 3 else 5

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::arraylen::array_header" ∧
    prog.pointerWidthBits = 64 ∧
    ∀ (n : Nat), n < 2 ^ 64 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .isize n] }
      let expected := TerminalOut.returned ⟨num .isize (answer n), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
