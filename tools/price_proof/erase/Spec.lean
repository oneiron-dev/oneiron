module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- The contiguous interval from EraseBegun (4) through ErasedClosedWithRemovedMachine (8),
including every pending and complete stage. Neither Deleted (3) nor Sealed (9) is an erase. -/
def erase (k : Nat) : Bool := Nat.ble 4 k && Nat.ble k 8

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::presence::PresenceState::is_erase" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9] ∧
    ∀ (k : Nat), k < 10 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (erase k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
