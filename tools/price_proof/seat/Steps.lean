module
prelude
public import Scalar

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev standing : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

/-- Mention, discriminant, switch, write, jump, return. Each case reduces against the captured MIR. -/
theorem answered (k : Nat) (hk : k < 6) :
    execProg program 9 { args := [.enumVal standing k] } (fun o => o = .returned ⟨.bool (blocked k), ⟨[]⟩⟩) := by
  match k with
  | 0 => rfl
  | 1 => rfl
  | 2 => rfl
  | 3 => rfl
  | 4 => rfl
  | 5 => rfl
  | j + 6 => omega

end Proof

end
