module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- ChangeSignature preserves both the signer (Owner = 0, UnderGrant = 1)
and the entire format byte. It does not validate the format. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body state,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::w5_signpair::ChangeSigner::signed_in" ∧ state.discriminants = [0, 1] ∧
    ∀ (x y : Nat) (cm : CallerMemory), x < 2 → y < 256 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state x, num .i8 y], callerMem := cm }
      let expected := TerminalOut.returned ⟨.tuple [.enumVal state x, num .i8 y], cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
