module
prelude
public import Scalar

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

private abbrev bits (n : Nat) := BitVec.ofNat 128 n

private theorem small {n : Nat} (hn : n < 256) : (bits n).toNat = n :=
  Nat.mod_eq_of_lt (Nat.lt_trans hn (by decide : 256 < 2 ^ 128))

private theorem trunc {n : Nat} (hn : n < 256) : truncateBits .i8 (bits n) = bits n :=
  truncateBits_of_toNat_lt (by rw [small hn]; exact hn)

/-- Pass over a case that differs from the input. Both fit, so truncation cannot make them equal. -/
private theorem miss {n c : Nat} {tail : List (BitVec 128 × BasicBlockId)}
    (hn : n < 256) (hc : c < 256) (ne : n ≠ c) :
    evalSwitchBranches .i8 (bits n) 1 ((bits c, 2) :: tail) = evalSwitchBranches .i8 (bits n) 1 tail := by
  have diff : bits n ≠ bits c := fun e => ne (by rw [← small hn, ← small hc, e])
  rw [evalSwitchBranches]
  rw [trunc hn, trunc hc, bne_self_eq_false, beq_eq_false_iff_ne.mpr diff]
  rfl

noncomputable abbrev slots (n : Nat) := initLocalsLoop Captured.body_0 [num .i8 n] 0 Captured.body_0.locals

/-- Every reserved byte reaches the rejecting block. The switch and destination are checked by reduction. -/
private theorem reject {n : Nat} (lo : 4 ≤ n) (hi : n < 255) :
    evalStep program 0 (mkState 0 1 (slots n)) = .step (mkState 1 0 (slots n)) := by
  have h : n < 256 := by omega
  have go : evalSwitchBranches .i8 (bits n) 1
      [(bits 0, 2), (bits 1, 2), (bits 2, 2), (bits 3, 2), (bits 255, 2)] = .ok 1 := by
    rw [miss h (c := 0) (by decide) (by omega), miss h (c := 1) (by decide) (by omega),
        miss h (c := 2) (by decide) (by omega), miss h (c := 3) (by decide) (by omega),
        miss h (c := 255) (by decide) (by omega)]
    rfl
  change attachCallers [] (match evalSwitchBranches .i8 (bits n) 1
      [(bits 0, 2), (bits 1, 2), (bits 2, 2), (bits 3, 2), (bits 255, 2)] with
    | .error k => .fault k
    | .ok dest => .step (mkState dest 0 (slots n))) = _
  rw [go]
  rfl

/-- Mention, switch, write, jump, return. -/
theorem answered (n : Nat) (hn : n < 256) :
    execProg program 5 { args := [num .i8 n] } (fun o => o = .returned ⟨.bool (accepted n), ⟨[]⟩⟩) := by
  match n with
  | 0 => rfl
  | 1 => rfl
  | 2 => rfl
  | 3 => rfl
  | m + 4 =>
    cases Nat.lt_or_ge (m + 4) 255 with
    | inr last =>
      rw [show m + 4 = 255 from by omega]
      rfl
    | inl hi =>
      have hno : accepted (m + 4) = false := by
        unfold accepted
        have ne : Nat.beq (m + 4) 255 = false := by
          cases h : Nat.beq (m + 4) 255 with
          | false => rfl
          | true => have := Nat.eq_of_beq_eq_true h; omega
        rw [ne]; rfl
      have hv : ValidEntryArgs Captured.body_0 [num .i8 (m + 4)] :=
        checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, checkVal_int_iff.mpr ⟨_, rfl, trunc hn⟩, rfl⟩
      unfold execProg
      rw [hno, initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted hv]
      refine stepV1_exec_step rfl ?_
      refine stepV1_exec_step (reject (by omega) hi) ?_
      rfl

end Proof

end
