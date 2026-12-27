module
prelude
public import Counter

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

set_option maxHeartbeats 3000000 in
theorem answered {q : Query} (valid : ValidEntryArgsV2 Captured.body_0 q) :
    ∃ aid o k, q.args = [.ptr ⟨some aid, o, .isize⟩] ∧
      loadIndirectV2 (entryMemoryWithCaller q.callerMem) counterTy ⟨aid, o.toNat⟩ = .ok (some (.scalar (counter k))) ∧
      execProgV2 ctx.entryProg 5 q (fun out => out = .returned ⟨.bool (decodeScalar (counter k) == 0), q.callerMem⟩) := by
  have ⟨aid, o, k, eq, load⟩ := inputs valid
  refine ⟨aid, o, k, eq, load, ?_⟩
  cases q with | mk args cm =>
  dsimp only at eq load
  subst eq
  have hCM := valid.1
  have ok : checkValV2 (.scalar (counter k)) counterTy = true :=
    checkVal_scalar_truncateBits width false k
  refine start valid ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step (evalStepV2_assign_local rfl rfl rfl rfl
    (readCounter load rfl rfl) (writePlaceDestV2_immediate_ok ok rfl rfl) rfl) ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step rfl ?_
  exact execOutcomeStateV2_done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
