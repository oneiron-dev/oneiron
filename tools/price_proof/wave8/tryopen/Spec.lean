module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- From Ready (1) through Unconfirmed (6) the try blocks its successor.
There is no blocker before creation, after closure or after write-off. -/
def blocks (k : Nat) : Bool := Nat.ble 1 k && Nat.ble k 6

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::tryopen::TryState::is_open" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5, 6, 7, 8] ∧
    ∀ (k : Nat), k < 9 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (blocks k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
