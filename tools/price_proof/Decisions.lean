module
prelude
public import Anneal.MirWp.V2StepShield
public import Anneal.MirWp.V2ReturnMem
public import Anneal.MirWp.CallSafety
public import Init.Omega
public import Captured
public import Spec

@[expose] public section

/-! Matches captured in Profile v2: the aggregate may be local, but the caller memory is arbitrary. -/
namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp

abbrev ctx : BodyCtx := ⟨Captured.program, 0, Captured.body_0⟩

theorem admitted : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2; decide

theorem exactly {q : Query} {out : TerminalOut} {fuel : Nat}
    (h : execProgV2 ctx.entryProg fuel q (fun o => o = out)) :
    SatisfiesPostV2 ctx.entryProg q (fun o => o = out) ∧ ¬ DivergesV2 ctx.entryProg q ∧ BehaviorV2 ctx.entryProg q out := by
  have ⟨_, beh, ends, post⟩ := spec_and_behaviorV2_of_exec_eq h
  exact ⟨post _ rfl, ends, beh⟩

/-- Start at the actual entry frame, carrying the caller's memory through the match. -/
theorem start {q : Query} {fuel : Nat} {post : TerminalOut → Prop}
    (valid : ValidEntryArgsV2 Captured.body_0 q)
    (walk : execStateV2 ctx.entryProg fuel (stateV2
      (frameV2 0 0 0 (initLocalsLoop Captured.body_0 q.args 0 Captured.body_0.locals))
      q.callerMem (entryMemoryWithCaller q.callerMem)) post) : execProgV2 ctx.entryProg fuel q post := by
  unfold execProgV2
  rw [ctx.initStateV2_ok_frameV2 rfl admitted valid rfl]
  exact walk

macro "walk " h:term : tactic => `(tactic| (
    refine start ⟨$h, rfl, rfl, rfl, rfl⟩ ?_
    repeat refine execOutcomeStateV2_step rfl ?_
    exact execOutcomeStateV2_done (evalStepV2_return_entry_ok $h rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl))

end Proof

end
