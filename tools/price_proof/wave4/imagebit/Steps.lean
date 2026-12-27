module
prelude
public import Ranges
public import Init.Data.Nat.Bitwise.Lemmas

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem marked (n : Nat) (h : n < 2 ^ 64) : answer n < 2 ^ 64 :=
  Nat.or_lt_two_pow (by decide : 2 ^ 62 < 2 ^ 64) h

/-- No information is lost in Anneal's truncations: both operands and their union fit. -/
theorem mark (n : Nat) (h : n < intWidthModulus .i64) :
    evalBinOp .bitOr (num .i64 (2 ^ 62)) (num .i64 n) = .ok (num .i64 (answer n)) := by
  have flag : 2 ^ 62 < intWidthModulus .i64 := by decide
  change Except.ok (Val.scalar ⟨.i64, false, truncateBits .i64 (bvOr
    (truncateBits .i64 (BitVec.ofNat 128 (2 ^ 62))) (truncateBits .i64 (BitVec.ofNat 128 n)))⟩) = _
  unfold bvOr
  rw [num_bits flag, num_bits h, trunc_ofNat (w := .i64) (n := Nat.lor (2 ^ 62) n) (marked n h)]
  rfl

set_option maxHeartbeats 3000000 in
theorem answered (n : Nat) (hn : n < 2 ^ 64) :
    execProg program 5 { args := [num .i64 n] } (fun o => o = .returned ⟨num .i64 (answer n), ⟨[]⟩⟩) := by
  have h : n < intWidthModulus .i64 := hn
  have hv : ValidEntryArgs Captured.body_0 [num .i64 n] :=
    checkArgsMatch_cons_iff.mpr ⟨_, _, rfl, fits_num h, rfl⟩
  unfold execProg
  rw [initState_entryProgForBody (p := Captured.program) (defId := 0) rfl admitted hv]
  refine stepV1_exec_step rfl ?_
  have copy : evalStep program 0 (mkState 0 1
      [.immediate none, .immediate (some (num .i64 n)), .immediate none]) =
      .step (mkState 0 2 [.immediate none, .immediate (some (num .i64 n)), .immediate (some (num .i64 n))]) := by
    change (match writePlace [.immediate none, .immediate (some (num .i64 n)), .immediate none]
        entryMemory 2 (.int .i64 false) (num .i64 n) with
      | .error k => StepResult.fault k
      | .ok (l, m) => .step (mkState 0 2 l 0 m)) = _
    unfold writePlace
    rw [fits_num h]
    rfl
  refine stepV1_exec_step copy ?_
  refine stepV1_exec_step (binary (mark n h) (fits_num (w := .i64) (marked n h))
    rfl rfl rfl rfl rfl rfl rfl) ?_
  rfl

end Proof

end
