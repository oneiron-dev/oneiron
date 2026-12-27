module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

theorem answered (person : Bool) (cm : CallerMemory) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 7 { args := [.bool person], callerMem := cm }
      (fun o => o = .returned ⟨.enumVal state (if person then 0 else 1), cm⟩) := by
  cases person <;> walk hCM

end Proof

end
