module
prelude
public import Decisions
public import Lemmas

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev tier : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

/-- Decode the unsigned MIR comparison without enumerating the 256 bytes. -/
private theorem boundary {n : Nat} (hn : n < intWidthModulus .i8) :
    evalBinOp .ge (num .i8 n) (num .i8 3) = .ok (.bool (decide (3 ≤ n))) := by
  unfold evalBinOp num
  dsimp only
  rw [num_int hn, num_int (w := .i8) (n := 3) (by decide), widthBeq]
  change (Except.ok (Val.bool (decide (Int.ofNat n ≥ Int.ofNat 3))) : Except FaultKind Val) = _
  have hb : decide (Int.ofNat n ≥ Int.ofNat 3) = decide (3 ≤ n) := by
    apply Bool.eq_iff_iff.mpr
    rw [decide_eq_true_iff, decide_eq_true_iff]
    exact Int.ofNat_le
  rw [hb]

private theorem args_ok {v : Val} {ty : MirTy} {vs : List Val} {tys : List MirTy} (h : checkValV2 v ty = true)
    (hs : checkArgsMatchV2 vs tys = true) : checkArgsMatchV2 (v :: vs) (ty :: tys) = true :=
  checkArgsMatchV2_cons_iff.mpr ⟨v, vs, rfl, h, hs⟩

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem answered (k n : Nat) (cm : CallerMemory) (hk : k < 2) (hn : n < intWidthModulus .i8)
    (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 10 { args := [.enumVal tier k, num .i8 n], callerMem := cm }
      (fun o => o = .returned ⟨.enumVal tier (effective k n), cm⟩) := by
  have ht : checkValV2 (.enumVal tier k) (.enum tier) = true := by
    match k with
    | 0 | 1 => rfl
    | j + 2 => omega
  refine start ⟨hCM, args_ok ht (args_ok (num_ok hn) rfl), rfl, rfl, rfl⟩ ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step (use_step rfl (num_ok hn) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  have cmp := boundary hn
  unfold effective
  cases Nat.lt_or_ge n 3 with
  | inr h =>
    rw [if_pos h]
    rw [decide_eq_true h] at cmp
    refine execOutcomeStateV2_step (assign_step (bin_eval .ge rfl rfl cmp) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    repeat refine execOutcomeStateV2_step rfl ?_
    exact execOutcomeStateV2_done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
  | inl hlt =>
    have h := Nat.not_le_of_lt hlt
    rw [if_neg h]
    rw [decide_eq_false h] at cmp
    refine execOutcomeStateV2_step (assign_step (bin_eval .ge rfl rfl cmp) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    match k with
    | 0 | 1 =>
      repeat refine execOutcomeStateV2_step rfl ?_
      exact execOutcomeStateV2_done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
    | j + 2 => omega

end Proof

end
