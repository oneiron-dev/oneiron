module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- A model route floor accepts only the four ordinary levels and the sealed
sentinel. Every reserved byte from 4 through 254 inclusive must be rejected. -/
def accepted (n : Nat) : Bool := Nat.blt n 4 || Nat.beq n 255

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::routeband::is_valid_band" ∧
    ∀ (n : Nat), n < 256 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i8 n] }
      let expected := TerminalOut.returned ⟨.bool (accepted n), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
