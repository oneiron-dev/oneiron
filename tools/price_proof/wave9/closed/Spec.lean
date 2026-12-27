module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- Done (5), Failed (6) and Cancelled (7) alone close a task. Forked and the three ask states do not. -/
def closedTask (k : Nat) : Bool :=
  Nat.ble 5 k && Nat.blt k 8

/-- Termination, exact output and unchanged empty memory (scalar profile). -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::closed::ProgramBody::is_closed" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] ∧
    ∀ (k : Nat), k < 12 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (closedTask k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
