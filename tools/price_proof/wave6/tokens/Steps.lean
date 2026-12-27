module
prelude
public import Decisions
public import Rounding

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

set_option maxHeartbeats 3000000 in
theorem answered (n : Nat) (cm : CallerMemory) (hn : n < 2 ^ 64) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 5 { args := [num .isize n], callerMem := cm }
      (fun o => o = .returned ⟨num .isize ((n + 3) / 4), cm⟩) := by
  cases Nat.eq_zero_or_pos n with
  | inl h => subst n; walk hCM
  | inr pos =>
    have h : n < intWidthModulus .isize := hn
    have four : 4 < intWidthModulus .isize := by decide
    have room : ceilDiv n 4 < intWidthModulus .isize := Nat.lt_of_le_of_lt (ceil_le pos (by decide)) h
    refine start ⟨hCM, checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, num_ok h, rfl⟩, rfl, rfl, rfl⟩ ?_
    refine execOutcomeStateV2_step rfl ?_
    refine execOutcomeStateV2_step (use_step rfl (num_ok h) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine execOutcomeStateV2_step (core_step (divCeil_call h four pos (by decide) rfl)
      (num_ok room) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine execOutcomeStateV2_step rfl ?_
    exact execOutcomeStateV2_done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
