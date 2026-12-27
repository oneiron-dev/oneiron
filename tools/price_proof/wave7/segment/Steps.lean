module
prelude
public import ByteSwitch

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Skip all listed labels for any other byte. -/
private theorem reject {n : Nat} (h : n < 256)
    (h0 : n ≠ 0) (h10 : n ≠ 10) (h13 : n ≠ 13) (h44 : n ≠ 44) (h59 : n ≠ 59) (h123 : n ≠ 123) (h125 : n ≠ 125) :
    evalStep program 0 (mkState 0 1 (slots n)) = .step (mkState 1 0 (slots n)) := by
  have go : evalSwitchBranches .i8 (bits n) 1
      [(bits 0, 2), (bits 10, 2), (bits 13, 2), (bits 44, 2), (bits 59, 2), (bits 123, 2), (bits 125, 2)] = .ok 1 := by
    rw [miss h (by decide) h0,
        miss h (by decide) h10,
        miss h (by decide) h13,
        miss h (by decide) h44,
        miss h (by decide) h59,
        miss h (by decide) h123,
        miss h (by decide) h125]
    rfl
  exact dispatch go rfl

set_option maxHeartbeats 1000000 in
theorem answered (n : Nat) (hn : n < 256) :
    execProg program 5 { args := [num .i8 n] } (fun o => o = .returned ⟨.bool (accepted n), ⟨[]⟩⟩) := by
  cases Decidable.em (n = 0)
  · rename_i he; subst n; rfl
  rename_i h0
  cases Decidable.em (n = 10)
  · rename_i he; subst n; rfl
  rename_i h10
  cases Decidable.em (n = 13)
  · rename_i he; subst n; rfl
  rename_i h13
  cases Decidable.em (n = 44)
  · rename_i he; subst n; rfl
  rename_i h44
  cases Decidable.em (n = 59)
  · rename_i he; subst n; rfl
  rename_i h59
  cases Decidable.em (n = 123)
  · rename_i he; subst n; rfl
  rename_i h123
  cases Decidable.em (n = 125)
  · rename_i he; subst n; rfl
  rename_i h125
  have hno : accepted n = false := by
    unfold accepted
    exact decide_eq_false (by omega)
  have hv : ValidEntryArgs Captured.body_0 [num .i8 n] :=
    checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, checkVal_int_iff.mpr ⟨_, rfl, trunc hn⟩, rfl⟩
  unfold execProg
  rw [hno, initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted hv]
  refine stepV1_exec_step rfl ?_
  refine stepV1_exec_step (reject hn h0 h10 h13 h44 h59 h123 h125) ?_
  rfl

end Proof

end
