module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- The lowercase decoder accepts ASCII decimal digits and a–f, not A–F. -/
def decode (n : Nat) : Val :=
  if 48 ≤ n ∧ n ≤ 57 then .optionVal (some (num .i8 (n - 48))) else
  if 97 ≤ n ∧ n ≤ 102 then .optionVal (some (num .i8 (n - 97 + 10))) else
  .optionVal none

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::hexbyte::nibble" ∧
    ∀ (n : Nat) (cm : CallerMemory), n < 256 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i8 n], callerMem := cm }
      let expected := TerminalOut.returned ⟨decode n, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
