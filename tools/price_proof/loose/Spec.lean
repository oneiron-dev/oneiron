module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Fail closed: only Tightens (0) and Same (2) are safe. Loosens (1),
CannotCompare (3) and Changed (4) must all be treated as loose. -/
def loose (direction : Nat) : Bool := !(Nat.beq direction 0 || Nat.beq direction 2)

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body dir,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::compare::Direction::is_loose" ∧
    dir.discriminants = [0, 1, 2, 3, 4] ∧
    ∀ (k : Nat), k < 5 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal dir k] }
      let expected := TerminalOut.returned ⟨.bool (loose k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
