module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Select Zstd (tag 1), preserving all three supplied fields. In particular
the signed i32 is copied bit for bit. This constructor does not validate levels. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::packing::zstd" ∧
    state.discriminants = [0, 1] ∧
    ∀ (level bytes : BitVec 128) (unit : Bool) (cm : CallerMemory),
      truncateBits .i32 level = level → truncateBits .i64 bytes = bytes → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let l := Val.scalar ⟨.i32, true, level⟩
      let b := Val.scalar ⟨.i64, false, bytes⟩
      let q : Query := { args := [l, b, .bool unit], callerMem := cm }
      let expected := TerminalOut.returned ⟨.tuple [.enumVal state 1, l, b, .bool unit], cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
