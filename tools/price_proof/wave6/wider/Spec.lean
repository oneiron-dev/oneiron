module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- The shared reference supplies three consecutive booleans. The result is
bound_widened OR models_widened, independent of tightened (the middle byte).
Quantify over every valid caller, including nonzero allocation offsets. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::wider::Change::widened" ∧
    ∀ (q : Query), ValidEntryArgsV2 body q →
      ∃ (id : AllocId) (off : UInt64) (bound models : Bool),
        q.args = [.ptr ⟨some id, off, .isize⟩] ∧
        loadIndirectV2 (entryMemoryWithCaller q.callerMem) .bool ⟨id, off.toNat⟩ = .ok (some (.bool bound)) ∧
        loadIndirectV2 (entryMemoryWithCaller q.callerMem) .bool ⟨id, off.toNat + 2⟩ = .ok (some (.bool models)) ∧
        let p := entryProgForBody prog 0
        let expected := TerminalOut.returned ⟨.bool (bound || models), q.callerMem⟩
        SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
