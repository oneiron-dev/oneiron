module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- A zero sigma means one day. Positive settings are kept exactly. -/
def answer (n : Nat) : Nat :=
  if n = 0 then 86400 else n

noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::sigma::resolve_sigma_secs" ∧
    ∀ (n : Nat), n < 2 ^ 64 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i64 n] }
      let expected := TerminalOut.returned ⟨num .i64 (answer n), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
