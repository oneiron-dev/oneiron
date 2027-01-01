module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Only success confirms deletion. Other than 404 and 410, a client error
confirms refusal. Absence of the resource does not establish who deleted it. -/
def evidence (status : Nat) : Val :=
  if status / 100 = 2 then .optionVal (some (.bool true))
  else if status / 100 = 4 ∧ status ≠ 404 ∧ status ≠ 410 then .optionVal (some (.bool false))
  else .optionVal none

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::body::delete_end" ∧
    ∀ (status : Nat) (cm : CallerMemory), status < 2 ^ 16 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i16 status], callerMem := cm }
      let expected := TerminalOut.returned ⟨evidence status, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
