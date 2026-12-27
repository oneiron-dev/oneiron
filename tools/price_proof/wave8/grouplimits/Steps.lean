module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem answered (cm : CallerMemory) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 5 { args := [], callerMem := cm }
      (fun o => o = .returned ⟨.tuple [num .isize 64, num .i64 1048576], cm⟩) := by
  walk hCM

end Proof

end
