module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev stage : EnumTy := match Captured.ty_4 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

abbrev wait : EnumTy := match Captured.ty_1 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

set_option maxHeartbeats 5000000 in
theorem answered (k : Nat) (cm : CallerMemory) (hk : k < 16) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 9 { args := [.enumVal stage k], callerMem := cm }
      (fun o => o = .returned ⟨answer wait k, cm⟩) := by
  match k with
  | 0 => walk hCM
  | 1 => walk hCM
  | 2 => walk hCM
  | 3 => walk hCM
  | 4 => walk hCM
  | 5 => walk hCM
  | 6 => walk hCM
  | 7 => walk hCM
  | 8 => walk hCM
  | 9 => walk hCM
  | 10 => walk hCM
  | 11 => walk hCM
  | 12 => walk hCM
  | 13 => walk hCM
  | 14 => walk hCM
  | 15 => walk hCM
  | j + 16 => omega

end Proof

end
