module
prelude
public import Calls
public import Expected
public import Captured

@[expose] public section

/-! WRITTEN BY write_steps.py from the compiled function; do not edit. One line of Lean for each statement the compiler made
(the note at its end: the body, the block, the place in it, the statement). Lean checks every line; what is claimed stands in
Spec.lean. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

macro "exact_step " t:term : tactic => `(tactic| refine Ends.step $t ?_)

/-- The captured body `d`. -/
abbrev at_ (d : DefId) (body : Body) : BodyCtx := ⟨Captured.program, d, body⟩

/-- The errors, as captured. -/
abbrev errorTy : MirTy := Captured.ty_0
def errors : EnumTy := match errorTy with
  | .enum ety => ety
  | _ => { id := 0, discrWidth := .isize, discrSigned := true, tagRepr := .zeroSized, discriminants := [] }

/-- The start of a run of the function. -/
noncomputable abbrev entry (args : List Val) (cm : CallerMemory) : State :=
  stateV2 (frameV2 0 0 0 (initLocalsLoop Captured.body_0 args 0 Captured.body_0.locals)) cm (entryMemoryWithCaller cm)

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_overflow {c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : ¬ s + l < 2 ^ 64) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 c, num .i64 s, num .i64 l] cm) (fun out => out = .returned ⟨answerVal errors .overflow, cm⟩) := by
  exact_step rfl  -- 0.0.0 storage_live _4
  exact_step rfl  -- 0.0.1 storage_live _5
  exact_step rfl  -- 0.0.2 storage_live _6
  exact_step rfl  -- 0.0.3 storage_live _7
  exact_step rfl  -- 0.0.4 storage_live _8
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.5 assign _8 use
  exact_step rfl  -- 0.0.6 storage_live _9
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.7 assign _9 use
  exact_step (core_step (add_call_none (by assumption) (by assumption) (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0 core_call num_checked_add
  exact_step rfl  -- 0.1.0 storage_dead _9
  exact_step rfl  -- 0.1.1 storage_dead _8
  exact_step rfl  -- 0.1.2 storage_live _10
  exact_step rfl  -- 0.1.3 assign _10 aggregate_adt_enum
  exact_step (call_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.1 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.2.0 storage_live _5
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.2.1 assign _5 use
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.2.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 1.2.3 storage_dead _5
  exact_step rfl  -- 1.2 goto
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.4 ret
  exact_step rfl  -- 0.2.0 storage_dead _10
  exact_step rfl  -- 0.2.1 storage_dead _7
  exact_step (core_step (rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2 core_call try_branch_result
  exact_step rfl  -- 0.3.0 storage_dead _6
  exact_step rfl  -- 0.3.1 place_mention _5
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.3.2 assign _11 discriminant
  exact_step rfl  -- 0.3 switch_int
  exact_step rfl  -- 0.6.0 storage_live _12
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.1 assign _12 use
  exact_step rfl  -- 0.6.2 storage_live _14
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.3 assign _14 use
  exact_step (core_step (rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.6 core_call from_residual_result
  exact_step rfl  -- 0.7.0 storage_dead _14
  exact_step rfl  -- 0.7.1 storage_dead _12
  exact_step rfl  -- 0.7.2 storage_dead _5
  exact_step rfl  -- 0.7.3 storage_dead _4
  exact_step rfl  -- 0.7 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.9 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_ok {c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : s + l < intWidthModulus .i64) (_ : c - (s + l) < intWidthModulus .i64) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 c, num .i64 s, num .i64 l] cm) (fun out => out = .returned ⟨answerVal errors (.ok (c - (s + l))), cm⟩) := by
  exact_step rfl  -- 0.0.0 storage_live _4
  exact_step rfl  -- 0.0.1 storage_live _5
  exact_step rfl  -- 0.0.2 storage_live _6
  exact_step rfl  -- 0.0.3 storage_live _7
  exact_step rfl  -- 0.0.4 storage_live _8
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.5 assign _8 use
  exact_step rfl  -- 0.0.6 storage_live _9
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.7 assign _9 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0 core_call num_checked_add
  exact_step rfl  -- 0.1.0 storage_dead _9
  exact_step rfl  -- 0.1.1 storage_dead _8
  exact_step rfl  -- 0.1.2 storage_live _10
  exact_step rfl  -- 0.1.3 assign _10 aggregate_adt_enum
  exact_step (call_step (by exact args_ok (some_ok (num_ok (by assumption))) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.1 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.3.0 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.1 assign _4 use
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 1.3.3 storage_dead _4
  exact_step rfl  -- 1.3 goto
  exact_step (ret_step rfl (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.4 ret
  exact_step rfl  -- 0.2.0 storage_dead _10
  exact_step rfl  -- 0.2.1 storage_dead _7
  exact_step (core_step (rfl) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2 core_call try_branch_result
  exact_step rfl  -- 0.3.0 storage_dead _6
  exact_step rfl  -- 0.3.1 place_mention _5
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.3.2 assign _11 discriminant
  exact_step rfl  -- 0.3 switch_int
  exact_step rfl  -- 0.5.0 storage_live _15
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.5.1 assign _15 use
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.5.2 assign _4 use
  exact_step rfl  -- 0.5.3 storage_dead _15
  exact_step rfl  -- 0.5.4 storage_dead _5
  exact_step rfl  -- 0.5.5 storage_live _16
  exact_step rfl  -- 0.5.6 storage_live _17
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.5.7 assign _17 use
  exact_step rfl  -- 0.5.8 storage_live _18
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.5.9 assign _18 use
  exact_step (core_step (sub_call (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.5 core_call num_saturating_sub
  exact_step rfl  -- 0.8.0 storage_dead _18
  exact_step rfl  -- 0.8.1 storage_dead _17
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.8.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 0.8.3 storage_dead _16
  exact_step rfl  -- 0.8.4 storage_dead _4
  exact_step rfl  -- 0.8 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.9 ret

/-! ## What the function calls, on every argument each can be given -/

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem ok_or_none {i k cm} (hCM : validCallerMemory cm = true) (_ : checkValV2 (.enumVal i k) errorTy = true) :
    Ends (at_ 1 Captured.body_1).entryProg (stateV2 (frameV2 1 0 0 (initLocalsLoop Captured.body_1 [.optionVal none, .enumVal i k] 0 Captured.body_1.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.2.0 storage_live _5
  exact_step (assign_step (use_eval rfl rfl) (by exact by assumption) rfl rfl rfl rfl rfl rfl rfl)  -- 1.2.1 assign _5 use
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (by assumption) rfl)) (by exact fields_ok (by assumption) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.2.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 1.2.3 storage_dead _5
  exact_step rfl  -- 1.2 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 1.4 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem ok_or_some {i k n cm} (hCM : validCallerMemory cm = true) (_ : checkValV2 (.enumVal i k) errorTy = true) (_ : n < intWidthModulus .i64) :
    Ends (at_ 1 Captured.body_1).entryProg (stateV2 (frameV2 1 0 0 (initLocalsLoop Captured.body_1 [.optionVal (some (num .i64 n)), .enumVal i k] 0 Captured.body_1.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.3.0 storage_live _4
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.1 assign _4 use
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 1.3.3 storage_dead _4
  exact_step rfl  -- 1.3 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 1.4 ret

end Proof

end
