module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Only Open (1), Held (2) and HeldByObjection (7) still wait for a decision.
A bound or spent permission never waits again. -/
def waiting (k : Nat) : Bool := Nat.beq k 1 || Nat.beq k 2 || Nat.beq k 7

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::asks::AskState::is_waiting" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] ∧
    ∀ (k : Nat), k < 12 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (waiting k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
