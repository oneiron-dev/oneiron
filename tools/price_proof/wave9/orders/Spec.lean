module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- Gt, Gte, Lt and Lte order numbers. Eq (0) and Neq (1) do not. -/
def ordersNumbers (k : Nat) : Bool :=
  Nat.ble 2 k

/-- Termination, exact output and unchanged empty memory (scalar profile). -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::orders::Comparison::orders" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5] ∧
    ∀ (k : Nat), k < 6 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨.bool (ordersNumbers k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
