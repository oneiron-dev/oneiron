module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

abbrev policy : EnumTy := match Captured.ty_1 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

set_option maxHeartbeats 6000000 in
theorem answered (x y : Nat) (cm : CallerMemory) (hx : x < 3) (hy : y < 3) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 20 { args := [.enumVal state x, .enumVal policy y], callerMem := cm }
      (fun o => o = .returned ⟨.bool (eligible x y), cm⟩) := by
  match x, y with
  | 0, 0 => walk hCM
  | 0, 1 => walk hCM
  | 0, 2 => walk hCM
  | 1, 0 => walk hCM
  | 1, 1 => walk hCM
  | 1, 2 => walk hCM
  | 2, 0 => walk hCM
  | 2, 1 => walk hCM
  | 2, 2 => walk hCM
  | i + 3, _ => omega
  | _, j + 3 => omega

end Proof

end
