module
prelude
public import Wave5Borrow

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

set_option maxHeartbeats 3000000 in
theorem answered {q : Query} (valid : ValidEntryArgsV2 Captured.body_0 q) :
    ∃ aid o k, q.args = [.ptr ⟨some aid, o, .isize⟩] ∧ k < 5 ∧
      loadIndirectV2 (entryMemoryWithCaller q.callerMem) (.enum state) ⟨aid, o.toNat⟩ = .ok (some (.enumVal state k)) ∧
      execProgV2 ctx.entryProg 6 q (fun out => out = .returned ⟨.bool (answer k), q.callerMem⟩) := by
  have ⟨aid, o, k, eq, hk, load⟩ := inputs valid
  refine ⟨aid, o, k, eq, hk, load, ?_⟩
  cases q with | mk args cm =>
  dsimp only at eq load
  subst eq
  have hCM := valid.1
  change k < 5 at hk
  match k with
  | 0 => readTag valid, load, hCM
  | 1 => readTag valid, load, hCM
  | 2 => readTag valid, load, hCM
  | 3 => readTag valid, load, hCM
  | 4 => readTag valid, load, hCM
  | j + 5 => omega

end Proof

end
