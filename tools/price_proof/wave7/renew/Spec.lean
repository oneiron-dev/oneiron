module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Force a renewal exactly on the first 401. This is not permission to resend. -/
def renew (status : Nat) (forced : Bool) : Bool := Nat.beq status 401 && !forced

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves the scalar profile’s empty caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::renew::renews_after_refusal" ∧
    ∀ (n : Nat) (forced : Bool), n < 65536 →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i16 n, .bool forced] }
      let expected := TerminalOut.returned ⟨.bool (renew n forced), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

/-- No extra preconditions. -/
noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
