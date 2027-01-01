module
prelude
public import Trusted.MirSemantics

@[expose] public section
namespace Spec
open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Round x / 2^s to a nearest integer. At an exact midpoint choose the even one. -/
def nearestEven (x s : Nat) : Nat :=
  let d := 2 ^ s
  let q := x / d
  let r := x % d
  if 2 * r < d ∨ (2 * r = d ∧ q % 2 = 0) then q else q + 1

/-- The finite normal path packs at most five exponent bits and 23 fraction bits
    before dropping 13 bits. The subnormal path shifts by 14 through 24. This
    contract covers the integer rounder alone, before saturation and sign. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::vector_codec::round_shift" ∧
    ∀ (x s : Nat),
      x < 2 ^ 28 → 13 ≤ s → s ≤ 24 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i32 x, num .i32 s] }
      let expected := TerminalOut.returned ⟨num .i16 (nearestEven x s), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }
end Spec
end
