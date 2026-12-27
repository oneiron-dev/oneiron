module
prelude
public import Decisions

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev doubt : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩
abbrev count : EnumTy := match Captured.ty_2 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

/- Walk every branch of the three-input policy table. -/
set_option maxHeartbeats 8000000 in
set_option maxRecDepth 4000 in
theorem answered (power own : Bool) (k : Nat) (cm : CallerMemory) (hk : k < 3) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 20 { args := [.bool power, .bool own, .enumVal doubt k], callerMem := cm }
      (fun o => o = .returned ⟨.enumVal count (weight power own k), cm⟩) := by
  match k with
  | 0 | 1 | 2 => cases power <;> cases own <;> walk hCM
  | j + 3 => omega

end Proof

end
