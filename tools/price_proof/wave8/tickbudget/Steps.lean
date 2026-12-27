module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem answered (cm : CallerMemory) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 2 { args := [], callerMem := cm }
      (fun o => o = .returned ⟨.tuple [num .isize 256], cm⟩) := by
  walk hCM

end Proof

end
