module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/- Inspect is read only on the visibility branch. -/
set_option maxHeartbeats 2000000 in
theorem answered (visibility inspect : Bool) (cm : CallerMemory) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 7 { args := [.tuple [.bool visibility, .bool inspect]], callerMem := cm }
      (fun o => o = .returned ⟨.bool (visibility && inspect), cm⟩) := by
  cases visibility <;> cases inspect <;> walk hCM

end Proof

end
