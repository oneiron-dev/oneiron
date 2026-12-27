module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- EraseBegun through closed-with-removed-machine rise strictly from 1 to 5.
Born, Shown, Archived, Deleted and Sealed have rank zero. -/
def progress (k : Nat) : Nat := if k ≤ 8 then k - 3 else 0

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::w5_eraseorder::PresenceState::erase_order" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9] ∧
    ∀ (k : Nat), k < 10 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨num .i8 (progress k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
