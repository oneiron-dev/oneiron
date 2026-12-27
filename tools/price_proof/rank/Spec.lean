module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Rank for row reconciliation (OP-2). None < Live < Bound < any terminal state.
Spent, TakenBack and Ended all tie for last; no nonterminal outranks even one of them. -/
def rank (state : Nat) : Nat := Nat.min state 3

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::passes::pass_rank" ∧
    state.discriminants = [0, 1, 2, 3, 4, 5] ∧
    ∀ (k : Nat), k < 6 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k] }
      let expected := TerminalOut.returned ⟨num .i8 (rank k), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
