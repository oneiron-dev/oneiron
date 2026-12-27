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
theorem answered (k : Nat) (hk : k < 12) :
    execProg program 6 { args := [.enumVal state k] } (fun o => o = .returned ⟨.bool (waiting k), ⟨[]⟩⟩) := by
  match k with
  | 0 => rfl
  | 1 => rfl
  | 2 => rfl
  | 3 => rfl
  | 4 => rfl
  | 5 => rfl
  | 6 => rfl
  | 7 => rfl
  | 8 => rfl
  | 9 => rfl
  | 10 => rfl
  | 11 => rfl
  | j + 12 => omega

end Proof

end
