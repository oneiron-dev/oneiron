module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev stage : EnumTy := match Captured.ty_1 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩
abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

/- Mention, discriminant, switch, write, jump, return. -/
set_option maxHeartbeats 2000000 in
theorem answered (k : Nat) (cm : CallerMemory) (hk : k < 3) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 6 { args := [.enumVal stage k], callerMem := cm } (fun o => o = .returned ⟨.enumVal state (if k = 1 then 3 else k), cm⟩) := by
  match k with
  | 0 => walk hCM
  | 1 => walk hCM
  | 2 => walk hCM
  | j + 3 => omega

end Proof

end
