module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- A bound covers every occupied row and no smaller bound does. -/
def tight (last stride width size : Nat) : Prop :=
  ∀ bound : Nat, size ≤ bound ↔ ∀ i : Nat, i ≤ last → i * stride + width ≤ bound

inductive Answer where
  | ok (size : Nat)
  | offsetOverflow
  | endOverflow

def answer (last stride width : Nat) : Answer :=
  if last * stride < 2 ^ 64 then
    if last * stride + width < 2 ^ 64 then .ok (last * stride + width)
    else .endOverflow
  else .offsetOverflow

def returned (err : EnumTy) : Answer → Val
  | .ok n => .adtVal 0 (.tuple [num .isize n])
  | .offsetOverflow => .adtVal 1 (.tuple [.enumVal err 0])
  | .endOverflow => .adtVal 1 (.tuple [.enumVal err 1])

/-- For any 64-bit inputs the result is the tight extent or the first unrepresentable
    quantity. No panic, divergence or change to caller memory is allowed. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body err,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::extent::occupied_span" ∧ prog.pointerWidthBits = 64 ∧
    err.discriminants = [0, 1] ∧
    ∀ (last stride width : Nat) (cm : CallerMemory),
      last < 2 ^ 64 → stride < 2 ^ 64 → width < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .isize last, num .isize stride, num .isize width], callerMem := cm }
      let result := answer last stride width
      let expected := TerminalOut.returned ⟨returned err result, cm⟩
      (∀ n, result = .ok n → tight last stride width n) ∧
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec
end
