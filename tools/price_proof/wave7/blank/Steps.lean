module
prelude
public import ByteSwitch

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Skip all listed labels for any other byte. -/
private theorem reject {n : Nat} (h : n < 256)
    (h32 : n ≠ 32) (h9 : n ≠ 9) (h13 : n ≠ 13) (h10 : n ≠ 10) :
    evalStep program 0 (mkState 0 1 (slots n)) = .step (mkState 1 0 (slots n)) := by
  have go : evalSwitchBranches .i8 (bits n) 1
      [(bits 32, 2), (bits 9, 2), (bits 13, 2), (bits 10, 2)] = .ok 1 := by
    rw [miss h (by decide) h32,
        miss h (by decide) h9,
        miss h (by decide) h13,
        miss h (by decide) h10]
    rfl
  exact dispatch go rfl

set_option maxHeartbeats 1000000 in
theorem answered (n : Nat) (hn : n < 256) :
    execProg program 5 { args := [num .i8 n] } (fun o => o = .returned ⟨.bool (accepted n), ⟨[]⟩⟩) := by
  cases Decidable.em (n = 32)
  · rename_i he; subst n; rfl
  rename_i h32
  cases Decidable.em (n = 9)
  · rename_i he; subst n; rfl
  rename_i h9
  cases Decidable.em (n = 13)
  · rename_i he; subst n; rfl
  rename_i h13
  cases Decidable.em (n = 10)
  · rename_i he; subst n; rfl
  rename_i h10
  have hno : accepted n = false := by
    unfold accepted
    exact decide_eq_false (by omega)
  have hv : ValidEntryArgs Captured.body_0 [num .i8 n] :=
    checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, checkVal_int_iff.mpr ⟨_, rfl, trunc hn⟩, rfl⟩
  unfold execProg
  rw [hno, initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted hv]
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (reject hn h32 h9 h13 h10) ?_
  rfl

end Proof

end
