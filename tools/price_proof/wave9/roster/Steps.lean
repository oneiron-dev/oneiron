module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.ty_1 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

set_option maxHeartbeats 4000000 in
theorem answered (read handles : Bool) (cm : CallerMemory) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 15 { args := [.bool read, .bool handles], callerMem := cm }
      (fun o => o = .returned ⟨.enumVal state (rosterTag read handles), cm⟩) := by
  cases read <;> cases handles <;> walk hCM

end Proof

end
