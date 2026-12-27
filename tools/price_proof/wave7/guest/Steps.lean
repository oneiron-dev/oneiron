module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev dir : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

set_option maxHeartbeats 2000000 in
theorem answered (optIn : Bool) (cm : CallerMemory) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 8 { args := [.bool optIn], callerMem := cm } (fun o => o = .returned ⟨.enumVal dir (policy optIn), cm⟩) := by
  cases optIn <;> walk hCM

end Proof

end
