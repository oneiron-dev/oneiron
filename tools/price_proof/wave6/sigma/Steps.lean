module
prelude
public import Compare

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

set_option maxHeartbeats 3000000 in
theorem answered (n : Nat) (hn : n < 2 ^ 64) :
    execProg program 10 { args := [num .i64 n] } (fun o => o = .returned ⟨num .i64 (answer n), ⟨[]⟩⟩) := by
  have h : n < intWidthModulus .i64 := hn
  have hv : ValidEntryArgs Captured.body_0 [num .i64 n] :=
    checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, fits_num h, rfl⟩
  cases Nat.eq_zero_or_pos n with
  | inl e => subst n; rfl
  | inr pos =>
    have test : evalBinOp .eq (num .i64 n) (num .i64 0) = .ok (.bool false) := by
      have hn0 : Nat.beq n 0 = false := by
        cases he : Nat.beq n 0 with
        | true => have := Nat.eq_of_beq_eq_true he; omega
        | false => rfl
      rw [num_eq h (by decide), hn0]
    unfold execProg
    rw [answer, ite_eq_right (Nat.ne_of_gt pos),
        initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted hv]
    refine stepV1_exec_step rfl ?_
    refine stepV1_exec_step rfl ?_
    loadNum h
    refine stepV1_exec_step (binary (ty := .bool) test rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    refine stepV1_exec_step rfl ?_
    refine stepV1_exec_step rfl ?_
    loadNum h
    rfl

end Proof

end
