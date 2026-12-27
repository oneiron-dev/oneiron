module
prelude
public import Scalar

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

/-- Mention, discriminant, switch, write, jump, return. Each case reduces against the captured MIR. -/
theorem answered (k : Nat) (hk : k < 2) :
    execProg program 6 { args := [.enumVal state k] } (fun o => o = .returned ⟨num .i8 (wireByte k), ⟨[]⟩⟩) := by
  match k with
  | 0 => rfl
  | 1 => rfl
  | j + 2 => omega

end Proof

end
