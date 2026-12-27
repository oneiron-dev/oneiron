module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev basisTy : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

/- Branch on membership, write the basis and return. -/
set_option maxHeartbeats 2000000 in
theorem answered (member : Bool) (cm : CallerMemory) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 8 { args := [.bool member], callerMem := cm } (fun o => o = .returned ⟨.enumVal basisTy (basis member), cm⟩) := by
  cases member <;> walk hCM

end Proof

end
