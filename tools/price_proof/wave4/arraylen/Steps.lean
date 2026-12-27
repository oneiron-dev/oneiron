module
prelude
public import Ranges

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

set_option maxHeartbeats 3000000 in
theorem answered (n : Nat) (hn : n < 2 ^ 64) :
    execProg program 12 { args := [num .isize n] } (fun o => o = .returned ⟨num .isize (answer n), ⟨[]⟩⟩) := by
  have h : n < intWidthModulus .isize := hn
  have hv : ValidEntryArgs Captured.body_0 [num .isize n] :=
    checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, fits_num h, rfl⟩
  unfold execProg
  rw [initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted hv]
  refine stepV1_exec_step rfl ?_
  compareStep (show 0 < intWidthModulus .isize by decide) h true
  cases Decidable.em (n ≤ 15) with
  | inl hi =>
    compareStep h (show 15 < intWidthModulus .isize by decide) true
    rw [answer, ite_eq_left hi]
    rfl
  | inr h0 =>
    compareStep h (show 15 < intWidthModulus .isize by decide) false
    compareStep (show 16 < intWidthModulus .isize by decide) h true
    cases Decidable.em (n ≤ 65535) with
    | inl hi =>
      compareStep h (show 65535 < intWidthModulus .isize by decide) true
      rw [answer, ite_eq_right h0, ite_eq_left hi]
      rfl
    | inr h1 =>
      compareStep h (show 65535 < intWidthModulus .isize by decide) false
      rw [answer, ite_eq_right h0, ite_eq_right h1]
      rfl

end Proof

end
