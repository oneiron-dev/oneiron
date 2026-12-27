module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Walk and Sources alone take seed rows; in particular Ranked does not. -/
def accepted (k : Nat) : Bool := Nat.beq k 3 || Nat.beq k 4

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::seeded::Own::starts_from_rows" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5] ∧
    ∀ (k : Nat), k < 6 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (accepted k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
