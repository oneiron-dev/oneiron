module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Use the largest whole millisecond margin within an eighth of the grace and 50 ms.
Three margins plus the TERM-to-KILL timeout must exhaust every positive grace.
Even a zero input must give a bounded stop. -/
def fitsGrace (grace margin timeout : Nat) : Prop :=
  margin ≤ 50 ∧ 8 * margin ≤ grace ∧ (margin = 50 ∨ grace < 8 * (margin + 1)) ∧
  0 < timeout ∧ timeout + 3 * margin = max grace 1

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::timing::stop" ∧
    ∀ (grace : Nat) (cm : CallerMemory), grace < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i64 grace], callerMem := cm }
      ∃ margin timeout, fitsGrace grace margin timeout ∧
        let expected := TerminalOut.returned ⟨.tuple [num .i64 margin, num .i64 timeout], cm⟩
        SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
