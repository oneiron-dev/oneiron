module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev dir : EnumTy := match Captured.ty_1 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

/- Build the pair, branch on each flag, write the variant, drop the pair and return. -/
set_option maxHeartbeats 2000000 in
theorem answered (forward reverse : Bool) (cm : CallerMemory) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 15 { args := [.bool forward, .bool reverse], callerMem := cm } (fun o => o = .returned ⟨.enumVal dir (direction forward reverse), cm⟩) := by
  cases forward <;> cases reverse <;> walk hCM

end Proof

end
