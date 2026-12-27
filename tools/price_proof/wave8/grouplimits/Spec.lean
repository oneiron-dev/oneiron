module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- The initial group limits are 64 entries and 1 MiB. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::<grouplimits::GroupCommitLimits as core::default::Default>::default" ∧
    ∀ (cm : CallerMemory), validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [], callerMem := cm }
      let expected := TerminalOut.returned ⟨.tuple [num .isize 64, num .i64 1048576], cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
