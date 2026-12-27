module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

set_option maxHeartbeats 4000000 in
theorem answered (threaded : Bool) (cm : CallerMemory) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 7 { args := [.bool threaded], callerMem := cm }
      (fun o => o = .returned ⟨.enumVal state (recordTag threaded), cm⟩) := by
  cases threaded <;> walk hCM

end Proof

end
