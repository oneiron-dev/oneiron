module
prelude
public import Decisions
public import Init.Data.BitVec.Lemmas

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

private abbrev bits (n : Nat) := BitVec.ofNat 128 n

private theorem small {n : Nat} (hn : n < 256) : (bits n).toNat = n :=
  Nat.mod_eq_of_lt (Nat.lt_trans hn (by decide : 256 < 2 ^ 128))

private theorem trunc {n : Nat} (hn : n < 256) : truncateBits .i8 (bits n) = bits n :=
  truncateBits_of_toNat_lt (by rw [small hn]; exact hn)

/-- Pass over a case that differs from the input. Both fit, so truncation cannot make them equal. -/
private theorem miss {n c dest : Nat} {tail : List (BitVec 128 × BasicBlockId)}
    (hn : n < 256) (hc : c < 256) (ne : n ≠ c) :
    evalSwitchBranches .i8 (bits n) 1 ((bits c, dest) :: tail) = evalSwitchBranches .i8 (bits n) 1 tail := by
  have diff : bits n ≠ bits c := fun e => ne (by rw [← small hn, ← small hc, e])
  rw [evalSwitchBranches]
  rw [trunc hn, trunc hc, bne_self_eq_false, beq_eq_false_iff_ne.mpr diff]
  rfl

abbrev version : EnumTy := match Captured.ty_1 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

noncomputable abbrev atByte (n : Nat) (cm : CallerMemory) (b i : Nat) :=
  stateV2 (frameV2 0 b i (initLocalsLoop Captured.body_0 [num .i8 n] 0 Captured.body_0.locals))
    cm (entryMemoryWithCaller cm)

/-- All 254 other bytes take the default block, without enumerating them. -/
private theorem unknown {n : Nat} (cm : CallerMemory) (hn : n < 256) (h1 : n ≠ 1) (h2 : n ≠ 2) :
    evalStepV2 ctx.entryProg (atByte n cm 0 1) = .step (atByte n cm 1 0) := by
  have jump : evalSwitchBranches .i8 (bits n) 1 [(bits 1, 3), (bits 2, 2)] = .ok 1 := by
    rw [miss hn (by decide) h1, miss hn (by decide) h2]
    rfl
  change (match evalSwitchBranches .i8 (bits n) 1 [(bits 1, 3), (bits 2, 2)] with
    | .error k => StepResult.fault k
    | .ok dest => .step (atByte n cm dest 0)) = _
  rw [jump]

set_option maxHeartbeats 2000000 in
theorem answered (n : Nat) (cm : CallerMemory) (hn : n < 256) (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 8 { args := [num .i8 n], callerMem := cm }
      (fun o => o = .returned ⟨decoded version n, cm⟩) := by
  cases Decidable.em (n = 1) with
  | inl h => subst n; walk hCM
  | inr h1 =>
    cases Decidable.em (n = 2) with
    | inl h => subst n; walk hCM
    | inr h2 =>
      rw [decoded, ite_eq_right h1, ite_eq_right h2]
      have ok : checkValV2 (num .i8 n) (.int .i8 false) = true :=
        checkValV2_int_iff.mpr ⟨_, rfl, trunc hn⟩
      refine start ⟨hCM, checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, ok, rfl⟩, rfl, rfl, rfl⟩ ?_
      refine execOutcomeStateV2_step rfl ?_
      refine execOutcomeStateV2_step (unknown cm hn h1 h2) ?_
      repeat refine execOutcomeStateV2_step rfl ?_
      exact execOutcomeStateV2_done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

end Proof

end
