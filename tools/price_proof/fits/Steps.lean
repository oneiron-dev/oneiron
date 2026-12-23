module
prelude
public import Lemmas
public import Expected
public import Captured

@[expose] public section

/-! WRITTEN BY write_steps.py from the compiled function; do not edit. One line of Lean for each statement the compiler made
(the note at its end: the block, the place in it, the statement). Lean checks every line; what is claimed stands in Spec.lean. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

macro "exact_step " t:term : tactic => `(tactic| refine Ends.step $t ?_)

def ctx : BodyCtx := ⟨Captured.program, 0, Captured.body_0⟩

/-- `CeilingError`, as captured. -/
def errors : EnumTy := match Captured.ty_0 with
  | .enum ety => ety
  | _ => { id := 0, discrWidth := .isize, discrSigned := true, tagRepr := .zeroSized, discriminants := [] }

abbrev call (b c s l : Nat) (cm : CallerMemory) : Query :=
  { args := [num .i64 b, num .i64 c, num .i64 s, num .i64 l], callerMem := cm }

noncomputable def entry (b c s l : Nat) (cm : CallerMemory) : State :=
  stateV2 (frameV2 0 0 0 (initLocalsLoop Captured.body_0 (call b c s l cm).args 0 Captured.body_0.locals))
    cm (entryMemoryWithCaller cm)

set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem walk_overflow_first {b c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : b < intWidthModulus .i64) (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : ¬ s + l < 2 ^ 64) :
    Ends ctx.entryProg (entry b c s l cm) (fun out => out = .returned ⟨answerVal errors .overflow, cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _8
  exact_step rfl  -- 0.1 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2 assign _9 use
  exact_step rfl  -- 0.3 storage_live _10
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _10 use
  exact_step (core_step (add_call_none (by assumption) (by assumption) (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0 core_call num_checked_add
  exact_step rfl  -- 1.0 storage_dead _10
  exact_step rfl  -- 1.1 storage_dead _9
  exact_step rfl  -- 1.2 place_mention _8
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3 assign _11 discriminant
  exact_step rfl  -- 1 switch_int
  exact_step rfl  -- 3.0 storage_dead _8
  exact_step rfl  -- 3.1 storage_live _6
  exact_step rfl  -- 3.2 assign _6 aggregate_adt_enum
  exact_step rfl  -- 3.3 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.4 storage_dead _6
  exact_step rfl  -- 3 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 7 ret

set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem walk_overflow_second {b c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : b < intWidthModulus .i64) (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : s + l < intWidthModulus .i64) (_ : ¬ s + l + b < 2 ^ 64) :
    Ends ctx.entryProg (entry b c s l cm) (fun out => out = .returned ⟨answerVal errors .overflow, cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _8
  exact_step rfl  -- 0.1 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2 assign _9 use
  exact_step rfl  -- 0.3 storage_live _10
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _10 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0 core_call num_checked_add
  exact_step rfl  -- 1.0 storage_dead _10
  exact_step rfl  -- 1.1 storage_dead _9
  exact_step rfl  -- 1.2 place_mention _8
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3 assign _11 discriminant
  exact_step rfl  -- 1 switch_int
  exact_step rfl  -- 2.0 storage_live _7
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1 assign _7 use
  exact_step rfl  -- 2.2 storage_dead _8
  exact_step rfl  -- 2.3 storage_live _15
  exact_step rfl  -- 2.4 storage_live _16
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.5 assign _16 use
  exact_step rfl  -- 2.6 storage_live _17
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.7 assign _17 use
  exact_step (core_step (add_call_none (by assumption) (by assumption) (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2 core_call num_checked_add
  exact_step rfl  -- 4.0 storage_dead _17
  exact_step rfl  -- 4.1 storage_dead _16
  exact_step rfl  -- 4.2 place_mention _15
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 4.3 assign _18 discriminant
  exact_step rfl  -- 4 switch_int
  exact_step rfl  -- 6.0 storage_dead _15
  exact_step rfl  -- 6.1 storage_live _13
  exact_step rfl  -- 6.2 assign _13 aggregate_adt_enum
  exact_step rfl  -- 6.3 assign _0 aggregate_adt_enum
  exact_step rfl  -- 6.4 storage_dead _13
  exact_step rfl  -- 6.5 storage_dead _7
  exact_step rfl  -- 6 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 7 ret

set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem walk_true {b c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : b < intWidthModulus .i64) (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : s + l < intWidthModulus .i64) (_ : s + l + b < intWidthModulus .i64)
    (h0 : evalBinOp .le (num .i64 (s + l + b)) (num .i64 c) = .ok (.bool true)) :
    Ends ctx.entryProg (entry b c s l cm) (fun out => out = .returned ⟨answerVal errors (.ok true), cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _8
  exact_step rfl  -- 0.1 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2 assign _9 use
  exact_step rfl  -- 0.3 storage_live _10
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _10 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0 core_call num_checked_add
  exact_step rfl  -- 1.0 storage_dead _10
  exact_step rfl  -- 1.1 storage_dead _9
  exact_step rfl  -- 1.2 place_mention _8
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3 assign _11 discriminant
  exact_step rfl  -- 1 switch_int
  exact_step rfl  -- 2.0 storage_live _7
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1 assign _7 use
  exact_step rfl  -- 2.2 storage_dead _8
  exact_step rfl  -- 2.3 storage_live _15
  exact_step rfl  -- 2.4 storage_live _16
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.5 assign _16 use
  exact_step rfl  -- 2.6 storage_live _17
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.7 assign _17 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2 core_call num_checked_add
  exact_step rfl  -- 4.0 storage_dead _17
  exact_step rfl  -- 4.1 storage_dead _16
  exact_step rfl  -- 4.2 place_mention _15
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 4.3 assign _18 discriminant
  exact_step rfl  -- 4 switch_int
  exact_step rfl  -- 5.0 storage_live _14
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 5.1 assign _14 use
  exact_step rfl  -- 5.2 storage_dead _15
  exact_step rfl  -- 5.3 storage_live _19
  exact_step rfl  -- 5.4 storage_live _20
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 5.5 assign _20 use
  exact_step rfl  -- 5.6 storage_live _21
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 5.7 assign _21 use
  exact_step (assign_step (bin_eval .le rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 5.8 assign _19 binary
  exact_step rfl  -- 5.9 storage_dead _21
  exact_step rfl  -- 5.10 storage_dead _20
  exact_step rfl  -- 5.11 assign _0 aggregate_adt_enum
  exact_step rfl  -- 5.12 storage_dead _19
  exact_step rfl  -- 5.13 storage_dead _14
  exact_step rfl  -- 5.14 storage_dead _7
  exact_step rfl  -- 5 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 7 ret

set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem walk_false {b c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : b < intWidthModulus .i64) (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : s + l < intWidthModulus .i64) (_ : s + l + b < intWidthModulus .i64)
    (h0 : evalBinOp .le (num .i64 (s + l + b)) (num .i64 c) = .ok (.bool false)) :
    Ends ctx.entryProg (entry b c s l cm) (fun out => out = .returned ⟨answerVal errors (.ok false), cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _8
  exact_step rfl  -- 0.1 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2 assign _9 use
  exact_step rfl  -- 0.3 storage_live _10
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _10 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0 core_call num_checked_add
  exact_step rfl  -- 1.0 storage_dead _10
  exact_step rfl  -- 1.1 storage_dead _9
  exact_step rfl  -- 1.2 place_mention _8
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3 assign _11 discriminant
  exact_step rfl  -- 1 switch_int
  exact_step rfl  -- 2.0 storage_live _7
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1 assign _7 use
  exact_step rfl  -- 2.2 storage_dead _8
  exact_step rfl  -- 2.3 storage_live _15
  exact_step rfl  -- 2.4 storage_live _16
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.5 assign _16 use
  exact_step rfl  -- 2.6 storage_live _17
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.7 assign _17 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2 core_call num_checked_add
  exact_step rfl  -- 4.0 storage_dead _17
  exact_step rfl  -- 4.1 storage_dead _16
  exact_step rfl  -- 4.2 place_mention _15
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 4.3 assign _18 discriminant
  exact_step rfl  -- 4 switch_int
  exact_step rfl  -- 5.0 storage_live _14
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 5.1 assign _14 use
  exact_step rfl  -- 5.2 storage_dead _15
  exact_step rfl  -- 5.3 storage_live _19
  exact_step rfl  -- 5.4 storage_live _20
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 5.5 assign _20 use
  exact_step rfl  -- 5.6 storage_live _21
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 5.7 assign _21 use
  exact_step (assign_step (bin_eval .le rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 5.8 assign _19 binary
  exact_step rfl  -- 5.9 storage_dead _21
  exact_step rfl  -- 5.10 storage_dead _20
  exact_step rfl  -- 5.11 assign _0 aggregate_adt_enum
  exact_step rfl  -- 5.12 storage_dead _19
  exact_step rfl  -- 5.13 storage_dead _14
  exact_step rfl  -- 5.14 storage_dead _7
  exact_step rfl  -- 5 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 7 ret

end Proof

end
