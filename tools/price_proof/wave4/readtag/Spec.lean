module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Exactly 1 (DirectV1) and 2 (GroupBatchV2) yield Some. Every other byte,
including zero and 255, must return None. Option is an ADT in this capture. -/
def decoded (version : EnumTy) (n : Nat) : Val :=
  if n = 1 then .adtVal 1 (.tuple [.enumVal version 0]) else
  if n = 2 then .adtVal 1 (.tuple [.enumVal version 1]) else .adtVal 0 (.tuple [])

noncomputable def property (prog : Program) : Prop :=
  ∃ body version,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::readtag::ReceiptWireVersion::from_wire_byte" ∧
    version.discriminants = [0, 1] ∧
    ∀ (n : Nat) (cm : CallerMemory), n < 256 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i8 n], callerMem := cm }
      let expected := TerminalOut.returned ⟨decoded version n, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
