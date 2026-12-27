module
prelude
public import Ranges

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

set_option maxHeartbeats 3000000 in
theorem answered (n : Nat) (hn : n < 2 ^ 64) :
    execProg program 20 { args := [num .i64 n] } (fun o => o = .returned ⟨num .isize (answer n), ⟨[]⟩⟩) := by
  have h : n < intWidthModulus .i64 := hn
  have hv : ValidEntryArgs Captured.body_0 [num .i64 n] :=
    checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, fits_num h, rfl⟩
  unfold execProg
  rw [initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted hv]
  refine stepV1_exec_step rfl ?_
  compareStep (show 0 < intWidthModulus .i64 by decide) h true
  cases Decidable.em (n ≤ 127) with
  | inl hi =>
    compareStep h (show 127 < intWidthModulus .i64 by decide) true
    rw [answer, ite_eq_left hi]
    rfl
  | inr h0 =>
    compareStep h (show 127 < intWidthModulus .i64 by decide) false
    compareStep (show 128 < intWidthModulus .i64 by decide) h true
    cases Decidable.em (n ≤ 255) with
    | inl hi =>
      compareStep h (show 255 < intWidthModulus .i64 by decide) true
      rw [answer, ite_eq_right h0, ite_eq_left hi]
      rfl
    | inr h1 =>
      compareStep h (show 255 < intWidthModulus .i64 by decide) false
      compareStep (show 256 < intWidthModulus .i64 by decide) h true
      cases Decidable.em (n ≤ 65535) with
      | inl hi =>
        compareStep h (show 65535 < intWidthModulus .i64 by decide) true
        rw [answer, ite_eq_right h0, ite_eq_right h1, ite_eq_left hi]
        rfl
      | inr h2 =>
        compareStep h (show 65535 < intWidthModulus .i64 by decide) false
        compareStep (show 65536 < intWidthModulus .i64 by decide) h true
        cases Decidable.em (n ≤ 4294967295) with
        | inl hi =>
          compareStep h (show 4294967295 < intWidthModulus .i64 by decide) true
          rw [answer, ite_eq_right h0, ite_eq_right h1, ite_eq_right h2, ite_eq_left hi]
          rfl
        | inr h3 =>
          compareStep h (show 4294967295 < intWidthModulus .i64 by decide) false
          rw [answer, ite_eq_right h0, ite_eq_right h1, ite_eq_right h2, ite_eq_right h3]
          rfl

end Proof

end
