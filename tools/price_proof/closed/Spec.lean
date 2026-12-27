module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Closed without a go (CK-12) means exactly LetGo (4), Withdrawn (8) or Replaced (9).
Not the complement of waiting: e.g. Bound and Spent are neither. -/
def closed (k : Nat) : Bool := Nat.beq k 4 || Nat.beq k 8 || Nat.beq k 9

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::asks::AskState::is_closed" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] ∧
    ∀ (k : Nat), k < 12 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (closed k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
