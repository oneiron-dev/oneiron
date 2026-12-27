module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev stage : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩
abbrev moveTy : EnumTy := match Captured.ty_1 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩
abbrev state : EnumTy := match Captured.ty_2 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

set_option maxHeartbeats 2000000 in
theorem answered (k : Nat) (cm : CallerMemory) (hk : k < 2) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 30 { args := [.tuple [.enumVal stage k]], callerMem := cm } (fun o => o = .returned ⟨result moveTy state k, cm⟩) := by
  match k with
  | 0 => walk hCM
  | 1 => walk hCM
  | j + 2 => omega

end Proof

end
