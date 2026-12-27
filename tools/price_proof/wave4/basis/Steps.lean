module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

/- Build the tuple and switch on its fields. A strict left side short-circuits. -/
set_option maxHeartbeats 2000000 in
theorem answered (x y : Nat) (cm : CallerMemory) (hx : x < 2) (hy : y < 2) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 17 { args := [.enumVal state x, .enumVal state y], callerMem := cm }
      (fun o => o = .returned ⟨.bool (Nat.ble x y), cm⟩) := by
  match x, y with
  | 0, 0 => walk hCM
  | 0, 1 => walk hCM
  | 1, 0 => walk hCM
  | 1, 1 => walk hCM
  | i + 2, _ => omega
  | _, j + 2 => omega

end Proof

end
