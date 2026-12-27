module
prelude
public import Scalar

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

theorem answered (k : Nat) (hk : k < 7) :
    execProg program 9 { args := [.enumVal state k] }
      (fun o => o = .returned ⟨.bool (namedCause k), ⟨[]⟩⟩) := by
  match k with
  | 0 => rfl
  | 1 => rfl
  | 2 => rfl
  | 3 => rfl
  | 4 => rfl
  | 5 => rfl
  | 6 => rfl
  | j + 7 => omega

end Proof

end
