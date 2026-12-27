module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- The two retrieval limits survive construction in order: fast dimensions
first, shortlist size second. Zero and the full usize range are included. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::w5_funnelpair::MrlFunnel::new" ∧
    ∀ (x y : Nat) (cm : CallerMemory), x < 2 ^ 64 → y < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .isize x, num .isize y], callerMem := cm }
      let expected := TerminalOut.returned ⟨.tuple [num .isize x, num .isize y], cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
