module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.body_0.locals with
  | _ :: .enum e :: _ => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

abbrev err : EnumTy := match Captured.body_0.locals with
  | .adtEnum _ [.struct_ _ [.bool], .struct_ _ [.enum e]] :: _ => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

set_option maxHeartbeats 3000000 in
theorem answered (k : Nat) (allowed : Bool) (cm : CallerMemory) (hk : k < 3) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 13 { args := [.enumVal state k, .bool allowed], callerMem := cm }
      (fun o => o = .returned ⟨outcome err k allowed, cm⟩) := by
  match k with
  | 0 => walk hCM
  | 1 => walk hCM
  | 2 => cases allowed <;> walk hCM
  | j + 3 => omega

end Proof

end
