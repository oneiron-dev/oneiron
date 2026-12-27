module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

abbrev width : IntWidth := .i32
abbrev byteCount : Nat := 4
abbrev offsetAlign : Nat := 2
abbrev counterTy : MirTy := .int width false
noncomputable def counter (x : BitVec 128) : ScalarVal := ⟨width, false, truncateBits width x⟩

/-- Omit precisely the zero counter. The input is the u32 read at the
actual pointer; no assumption about the caller beyond a valid entry. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::roundzero::is_zero_u32" ∧
    ∀ q, ValidEntryArgsV2 body q →
      ∃ aid o k, q.args = [.ptr ⟨some aid, o, .isize⟩] ∧
        loadIndirectV2 (entryMemoryWithCaller q.callerMem) counterTy ⟨aid, o.toNat⟩ = .ok (some (.scalar (counter k))) ∧
        let p := entryProgForBody prog 0
        let expected := TerminalOut.returned ⟨.bool (decodeScalar (counter k) == 0), q.callerMem⟩
        SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
