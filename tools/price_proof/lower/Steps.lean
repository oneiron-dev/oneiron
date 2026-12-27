module
prelude
public import Scalar

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

/- The compiler casts the two tags to bytes and compares them. Reduce all 16 pairs. -/
set_option maxHeartbeats 4000000 in
theorem answered (x y : Nat) (hx : x < 4) (hy : y < 4) :
    execProg program 21 { args := [.enumVal state x, .enumVal state y] }
      (fun o => o = .returned ⟨.enumVal state (Nat.max x y), ⟨[]⟩⟩) := by
  match x, y with
  | 0, 0 => rfl
  | 0, 1 => rfl
  | 0, 2 => rfl
  | 0, 3 => rfl
  | 1, 0 => rfl
  | 1, 1 => rfl
  | 1, 2 => rfl
  | 1, 3 => rfl
  | 2, 0 => rfl
  | 2, 1 => rfl
  | 2, 2 => rfl
  | 2, 3 => rfl
  | 3, 0 => rfl
  | 3, 1 => rfl
  | 3, 2 => rfl
  | 3, 3 => rfl
  | i + 4, _ => omega
  | _, j + 4 => omega

end Proof

end
