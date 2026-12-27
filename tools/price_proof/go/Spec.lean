module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- ApproveOnce (0), StopAsking (1) and ApproveAlways (3) count as positive replies.
Deny (2) never does, including in a tally of several replies. -/
def go (k : Nat) : Bool := Nat.beq k 0 || Nat.beq k 1 || Nat.beq k 3

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::replies::Reply::is_go" ∧
    state.discriminants = [0, 1, 2, 3] ∧
    ∀ (k : Nat), k < 4 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (go k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
