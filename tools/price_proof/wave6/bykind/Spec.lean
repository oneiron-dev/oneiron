module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- The field chosen by a budget kind: claims, turns, summaries, facets, other. -/
def amount (k a b c d e : Nat) : Nat :=
  match k with
  | 0 => a
  | 1 => b
  | 2 => c
  | 3 => d
  | _ => e

def counts (a b c d e : Nat) : Val :=
  .tuple [num .isize a, num .isize b, num .isize c, num .isize d, num .isize e]

noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::bykind::BudgetCounts::get" ∧
    state.discriminants = [0, 1, 2, 3, 4] ∧
    ∀ (k a b c d e : Nat) (cm : CallerMemory), k < 5 → a < 2 ^ 64 → b < 2 ^ 64 → c < 2 ^ 64 →
      d < 2 ^ 64 → e < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [counts a b c d e, .enumVal state k], callerMem := cm }
      let expected := TerminalOut.returned ⟨num .isize (amount k a b c d e), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
