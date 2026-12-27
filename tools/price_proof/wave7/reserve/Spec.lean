module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- One quarter of the context window, rounded down. A nonzero limit can only reduce it. -/
def reserve (window most : Nat) : Nat :=
  if most = 0 then window / 4 else Nat.min most (window / 4)

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::reserve::reserve_of" ∧
    ∀ (w m : Nat) (cm : CallerMemory), w < 2 ^ 64 → m < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i64 w, num .i64 m], callerMem := cm }
      let expected := TerminalOut.returned ⟨num .i64 (reserve w m), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
