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

abbrev call (c s l : Nat) (cm : CallerMemory) : Query :=
  { args := [num .i64 c, num .i64 s, num .i64 l], callerMem := cm }

noncomputable def entry (c s l : Nat) (cm : CallerMemory) : State :=
  stateV2 (frameV2 0 0 0 (initLocalsLoop Captured.body_0 (call c s l cm).args 0 Captured.body_0.locals))
    cm (entryMemoryWithCaller cm)

set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem walk_overflow {c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : ¬ s + l < 2 ^ 64) :
    Ends ctx.entryProg (entry c s l cm) (fun out => out = .returned ⟨answerVal errors .overflow, cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _7
  exact_step rfl  -- 0.1 storage_live _8
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2 assign _8 use
  exact_step rfl  -- 0.3 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _9 use
  exact_step (core_step (add_call_none (by assumption) (by assumption) (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0 core_call num_checked_add
  exact_step rfl  -- 1.0 storage_dead _9
  exact_step rfl  -- 1.1 storage_dead _8
  exact_step rfl  -- 1.2 place_mention _7
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3 assign _10 discriminant
  exact_step rfl  -- 1 switch_int
  exact_step rfl  -- 3.0 storage_dead _7
  exact_step rfl  -- 3.1 storage_live _5
  exact_step rfl  -- 3.2 assign _5 aggregate_adt_enum
  exact_step rfl  -- 3.3 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.4 storage_dead _5
  exact_step rfl  -- 3 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 5 ret

set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem walk_ok {c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : s + l < intWidthModulus .i64) (_ : c - (s + l) < intWidthModulus .i64) :
    Ends ctx.entryProg (entry c s l cm) (fun out => out = .returned ⟨answerVal errors (.ok (c - (s + l))), cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _7
  exact_step rfl  -- 0.1 storage_live _8
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2 assign _8 use
  exact_step rfl  -- 0.3 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _9 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0 core_call num_checked_add
  exact_step rfl  -- 1.0 storage_dead _9
  exact_step rfl  -- 1.1 storage_dead _8
  exact_step rfl  -- 1.2 place_mention _7
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3 assign _10 discriminant
  exact_step rfl  -- 1 switch_int
  exact_step rfl  -- 2.0 storage_live _6
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1 assign _6 use
  exact_step rfl  -- 2.2 storage_dead _7
  exact_step rfl  -- 2.3 storage_live _11
  exact_step rfl  -- 2.4 storage_live _12
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.5 assign _12 use
  exact_step rfl  -- 2.6 storage_live _13
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.7 assign _13 use
  exact_step (core_step (sub_call (by assumption) (by assumption)) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2 core_call num_saturating_sub
  exact_step rfl  -- 4.0 storage_dead _13
  exact_step rfl  -- 4.1 storage_dead _12
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 4.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 4.3 storage_dead _11
  exact_step rfl  -- 4.4 storage_dead _6
  exact_step rfl  -- 4 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 5 ret

end Proof

end
