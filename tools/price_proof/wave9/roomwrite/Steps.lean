module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev stage : EnumTy := match Captured.ty_1 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

set_option maxHeartbeats 4000000 in
theorem answered (k : Nat) (nested member : Bool) (cm : CallerMemory) (hk : k < 3) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 12 { args := [.enumVal stage k, .bool nested, .bool member], callerMem := cm }
      (fun o => o = .returned ⟨.enumVal state (writeTag k nested member), cm⟩) := by
  match k with
  | 0 => cases nested <;> cases member <;> walk hCM
  | 1 => cases nested <;> cases member <;> walk hCM
  | 2 => cases nested <;> cases member <;> walk hCM
  | j + 3 => omega

end Proof

end
