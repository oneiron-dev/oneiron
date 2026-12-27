module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Normal (0) and only Normal is ordinary. Risky is not. -/
def answer (k : Nat) : Bool := Nat.beq k 0

/-- Every valid entry points at a readable tag. Return its exact classification,
terminate without panic and preserve the caller's entire memory. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::w5_normalkey::SetBy::is_normal" ∧
    state.discriminants = [0, 1] ∧
    ∀ q, ValidEntryArgsV2 body q →
      ∃ aid o k, q.args = [.ptr ⟨some aid, o, .isize⟩] ∧ k < 2 ∧
        loadIndirectV2 (entryMemoryWithCaller q.callerMem) (.enum state) ⟨aid, o.toNat⟩ = .ok (some (.enumVal state k)) ∧
        let p := entryProgForBody prog 0
        let expected := TerminalOut.returned ⟨.bool (answer k), q.callerMem⟩
        SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
