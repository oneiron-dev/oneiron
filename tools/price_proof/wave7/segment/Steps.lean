module
prelude
public import ByteSwitch

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Skip all listed labels for any other byte. -/
private theorem reject {n : Nat} (h : n < 256)
    (hno : accepted n = false) :
    evalStep program 0 (mkState 0 1 (slots n)) = .step (mkState 1 0 (slots n)) := by
  have go : evalSwitchBranches .i8 (bits n) 1
      [(bits 0, 2), (bits 10, 2), (bits 13, 2), (bits 44, 2), (bits 59, 2),
       (bits 123, 2), (bits 125, 2), (bits 38, 2), (bits 91, 2), (bits 93, 2)] = .ok 1 := by
    simp [accepted] at hno
    obtain ⟨h0, h10, h13, h38, h44, h59, h91, h93, h123, h125⟩ := hno
    rw [miss h (by decide) h0,
        miss h (by decide) h10,
        miss h (by decide) h13,
        miss h (by decide) h44,
        miss h (by decide) h59,
        miss h (by decide) h123,
        miss h (by decide) h125,
        miss h (by decide) h38,
        miss h (by decide) h91,
        miss h (by decide) h93]
    rfl
  exact dispatch go rfl

set_option maxHeartbeats 1000000 in
theorem answered (n : Nat) (hn : n < 256) :
    execProg program 5 { args := [num .i8 n] } (fun o => o = .returned ⟨.bool (accepted n), ⟨[]⟩⟩) := by
  cases h : accepted n with
  | true =>
    simp [accepted] at h
    rcases h with rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl <;> rfl
  | false =>
    have hv : ValidEntryArgs Captured.body_0 [num .i8 n] :=
      checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, checkVal_int_iff.mpr ⟨_, rfl, trunc hn⟩, rfl⟩
    unfold execProg
    rw [initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted hv]
    refine stepV1_exec_step rfl ?_
    refine stepV1_exec_step (reject hn h) ?_
    rfl

end Proof

end
