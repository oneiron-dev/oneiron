module
prelude
public import Memory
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
abbrev errorTy : MirTy := Captured.ty_1
def errors : EnumTy := match errorTy with
  | .enum ety => ety
  | _ => { id := 0, discrWidth := .isize, discrSigned := true, tagRepr := .zeroSized, discriminants := [] }

/-- The first allocation of a run. -/
noncomputable abbrev fresh (cm : CallerMemory) : AllocId := (entryMemoryWithCaller cm).nextAllocId

/-- The start of a run of the function. -/
noncomputable abbrev entry (args : List Val) (cm : CallerMemory) : State :=
  stateV2 (frameV2 0 0 0 (initLocalsLoop Captured.body_0 args 0 Captured.body_0.locals)) cm ⟨fresh cm, cm.allocations, []⟩

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_overflow_first {b c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : b < intWidthModulus .i64) (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : ¬ s + l < 2 ^ 64) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 b, num .i64 c, num .i64 s, num .i64 l] cm) (fun out => out = .returned ⟨answerVal errors .overflow, cm⟩) := by
  have hOld : Older cm.allocations (fresh cm) := fun a ha => entry_allocId_lt cm a ha
  have hB : Behind ⟨fresh cm + 1, cm.allocations ++ [cell (fresh cm) (encoded b)], []⟩ (fresh cm) 0 b :=
    behind_cell (by assumption) (find_last (x := cell (fresh cm) (encoded b)) hOld)
  exact_step rfl  -- 0.0.0 storage_live _5
  exact_step rfl  -- 0.0.1 storage_live _6
  exact_step rfl  -- 0.0.2 storage_live _7
  exact_step rfl  -- 0.0.3 storage_live _8
  exact_step rfl  -- 0.0.4 storage_live _9
  exact_step rfl  -- 0.0.5 storage_live _10
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.6 assign _10 use
  exact_step rfl  -- 0.0.7 storage_live _11
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.8 assign _11 use
  exact_step (core_step (add_call_none (by assumption) (by assumption) (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0 core_call num_checked_add
  exact_step rfl  -- 0.1.0 storage_dead _11
  exact_step rfl  -- 0.1.1 storage_dead _10
  exact_step rfl  -- 0.1.2 storage_live _12
  exact_step rfl  -- 0.1.3 storage_live _13
  exact_step (assign_mem_in (ref_eval (by assumption) hOld rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.1.4 assign _13 ref
  exact_step (assign_step (struct_eval rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.1.5 assign _12 aggregate_struct
  exact_step rfl  -- 0.1.6 storage_dead _13
  exact_step (call_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl (by exact refs_two (s := .option u64) (t := Captured.ty_0) rfl (env_refs hB)) rfl rfl rfl)  -- 0.1 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.2.0 assign _0 aggregate_option
  exact_step rfl  -- 1.2 goto
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.5 ret
  exact_step rfl  -- 0.2.0 storage_dead _12
  exact_step rfl  -- 0.2.1 storage_dead _9
  exact_step rfl  -- 0.2.2 storage_live _14
  exact_step rfl  -- 0.2.3 assign _14 aggregate_adt_enum
  exact_step (call_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.2 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.0.0 assign _3 discriminant
  exact_step rfl  -- 3.0 switch_int
  exact_step rfl  -- 3.2.0 storage_live _5
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.1 assign _5 use
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.2.3 storage_dead _5
  exact_step rfl  -- 3.2 goto
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.4 ret
  exact_step rfl  -- 0.3.0 storage_dead _14
  exact_step rfl  -- 0.3.1 storage_dead _8
  exact_step (core_step (rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.3 core_call try_branch_result
  exact_step rfl  -- 0.4.0 storage_dead _7
  exact_step rfl  -- 0.4.1 place_mention _6
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.2 assign _15 discriminant
  exact_step rfl  -- 0.4 switch_int
  exact_step rfl  -- 0.7.0 storage_live _16
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.7.1 assign _16 use
  exact_step rfl  -- 0.7.2 storage_live _18
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.7.3 assign _18 use
  exact_step (core_step (rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.7 core_call from_residual_result
  exact_step rfl  -- 0.8.0 storage_dead _18
  exact_step rfl  -- 0.8.1 storage_dead _16
  exact_step rfl  -- 0.8.2 storage_dead _6
  exact_step rfl  -- 0.8.3 storage_dead _5
  exact_step rfl  -- 0.8 goto
  exact Ends.done (return_step (return_one hCM (.inl (List.Mem.head _))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.9 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_overflow_second {b c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : b < intWidthModulus .i64) (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : s + l < intWidthModulus .i64) (_ : ¬ s + l + b < 2 ^ 64) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 b, num .i64 c, num .i64 s, num .i64 l] cm) (fun out => out = .returned ⟨answerVal errors .overflow, cm⟩) := by
  have hOld : Older cm.allocations (fresh cm) := fun a ha => entry_allocId_lt cm a ha
  have hB : Behind ⟨fresh cm + 1, cm.allocations ++ [cell (fresh cm) (encoded b)], []⟩ (fresh cm) 0 b :=
    behind_cell (by assumption) (find_last (x := cell (fresh cm) (encoded b)) hOld)
  exact_step rfl  -- 0.0.0 storage_live _5
  exact_step rfl  -- 0.0.1 storage_live _6
  exact_step rfl  -- 0.0.2 storage_live _7
  exact_step rfl  -- 0.0.3 storage_live _8
  exact_step rfl  -- 0.0.4 storage_live _9
  exact_step rfl  -- 0.0.5 storage_live _10
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.6 assign _10 use
  exact_step rfl  -- 0.0.7 storage_live _11
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.8 assign _11 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0 core_call num_checked_add
  exact_step rfl  -- 0.1.0 storage_dead _11
  exact_step rfl  -- 0.1.1 storage_dead _10
  exact_step rfl  -- 0.1.2 storage_live _12
  exact_step rfl  -- 0.1.3 storage_live _13
  exact_step (assign_mem_in (ref_eval (by assumption) hOld rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.1.4 assign _13 ref
  exact_step (assign_step (struct_eval rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.1.5 assign _12 aggregate_struct
  exact_step rfl  -- 0.1.6 storage_dead _13
  exact_step (call_step (by exact args_ok (some_ok (num_ok (by assumption))) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl (by exact refs_two (s := .option u64) (t := Captured.ty_0) rfl (env_refs hB)) rfl rfl rfl)  -- 0.1 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.3.0 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.1 assign _4 use
  exact_step rfl  -- 1.3.2 storage_live _5
  exact_step (assign_in (env_retag hB rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.3 assign _5 use_retag
  exact_step rfl  -- 1.3.4 storage_live _6
  exact_step (assign_in (struct_eval rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.5 assign _6 aggregate_struct
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.6 assign _7 use
  exact_step (call_step (by exact args_ok rfl (args_ok (num_ok (by assumption)) rfl)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl (by exact refs_two (s := Captured.ty_0) (t := u64) (env_refs hB) rfl) rfl rfl rfl)  -- 1.3 call
  exact_step rfl  -- 2.0.0 storage_live _3
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _3 use
  exact_step rfl  -- 2.0.2 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.3 assign _5 use
  exact_step (assign_in (deref_eval hB rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.4 assign _4 use
  exact_step (core_in (add_call_none (by assumption) (by assumption) (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0 core_call num_checked_add
  exact_step rfl  -- 2.1.0 storage_dead _4
  exact_step rfl  -- 2.1.1 storage_dead _3
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1 ret
  exact_step rfl  -- 1.4.0 storage_dead _6
  exact_step rfl  -- 1.4.1 storage_dead _5
  exact_step rfl  -- 1.4.2 storage_dead _4
  exact_step rfl  -- 1.4 goto
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.5 ret
  exact_step rfl  -- 0.2.0 storage_dead _12
  exact_step rfl  -- 0.2.1 storage_dead _9
  exact_step rfl  -- 0.2.2 storage_live _14
  exact_step rfl  -- 0.2.3 assign _14 aggregate_adt_enum
  exact_step (call_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.2 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.0.0 assign _3 discriminant
  exact_step rfl  -- 3.0 switch_int
  exact_step rfl  -- 3.2.0 storage_live _5
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.1 assign _5 use
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.2.3 storage_dead _5
  exact_step rfl  -- 3.2 goto
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.4 ret
  exact_step rfl  -- 0.3.0 storage_dead _14
  exact_step rfl  -- 0.3.1 storage_dead _8
  exact_step (core_step (rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.3 core_call try_branch_result
  exact_step rfl  -- 0.4.0 storage_dead _7
  exact_step rfl  -- 0.4.1 place_mention _6
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.2 assign _15 discriminant
  exact_step rfl  -- 0.4 switch_int
  exact_step rfl  -- 0.7.0 storage_live _16
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.7.1 assign _16 use
  exact_step rfl  -- 0.7.2 storage_live _18
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.7.3 assign _18 use
  exact_step (core_step (rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.7 core_call from_residual_result
  exact_step rfl  -- 0.8.0 storage_dead _18
  exact_step rfl  -- 0.8.1 storage_dead _16
  exact_step rfl  -- 0.8.2 storage_dead _6
  exact_step rfl  -- 0.8.3 storage_dead _5
  exact_step rfl  -- 0.8 goto
  exact Ends.done (return_step (return_one hCM (.inl (List.Mem.head _))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.9 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_true {b c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : b < intWidthModulus .i64) (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : s + l < intWidthModulus .i64) (_ : s + l + b < intWidthModulus .i64)
    (h0 : evalBinOp .le (num .i64 (s + l + b)) (num .i64 c) = .ok (.bool true)) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 b, num .i64 c, num .i64 s, num .i64 l] cm) (fun out => out = .returned ⟨answerVal errors (.ok true), cm⟩) := by
  have hOld : Older cm.allocations (fresh cm) := fun a ha => entry_allocId_lt cm a ha
  have hB : Behind ⟨fresh cm + 1, cm.allocations ++ [cell (fresh cm) (encoded b)], []⟩ (fresh cm) 0 b :=
    behind_cell (by assumption) (find_last (x := cell (fresh cm) (encoded b)) hOld)
  exact_step rfl  -- 0.0.0 storage_live _5
  exact_step rfl  -- 0.0.1 storage_live _6
  exact_step rfl  -- 0.0.2 storage_live _7
  exact_step rfl  -- 0.0.3 storage_live _8
  exact_step rfl  -- 0.0.4 storage_live _9
  exact_step rfl  -- 0.0.5 storage_live _10
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.6 assign _10 use
  exact_step rfl  -- 0.0.7 storage_live _11
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.8 assign _11 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0 core_call num_checked_add
  exact_step rfl  -- 0.1.0 storage_dead _11
  exact_step rfl  -- 0.1.1 storage_dead _10
  exact_step rfl  -- 0.1.2 storage_live _12
  exact_step rfl  -- 0.1.3 storage_live _13
  exact_step (assign_mem_in (ref_eval (by assumption) hOld rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.1.4 assign _13 ref
  exact_step (assign_step (struct_eval rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.1.5 assign _12 aggregate_struct
  exact_step rfl  -- 0.1.6 storage_dead _13
  exact_step (call_step (by exact args_ok (some_ok (num_ok (by assumption))) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl (by exact refs_two (s := .option u64) (t := Captured.ty_0) rfl (env_refs hB)) rfl rfl rfl)  -- 0.1 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.3.0 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.1 assign _4 use
  exact_step rfl  -- 1.3.2 storage_live _5
  exact_step (assign_in (env_retag hB rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.3 assign _5 use_retag
  exact_step rfl  -- 1.3.4 storage_live _6
  exact_step (assign_in (struct_eval rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.5 assign _6 aggregate_struct
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.6 assign _7 use
  exact_step (call_step (by exact args_ok rfl (args_ok (num_ok (by assumption)) rfl)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl (by exact refs_two (s := Captured.ty_0) (t := u64) (env_refs hB) rfl) rfl rfl rfl)  -- 1.3 call
  exact_step rfl  -- 2.0.0 storage_live _3
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _3 use
  exact_step rfl  -- 2.0.2 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.3 assign _5 use
  exact_step (assign_in (deref_eval hB rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.4 assign _4 use
  exact_step (core_in (add_call (by assumption) (by assumption) (by assumption)) (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0 core_call num_checked_add
  exact_step rfl  -- 2.1.0 storage_dead _4
  exact_step rfl  -- 2.1.1 storage_dead _3
  exact_step (ret_step rfl (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1 ret
  exact_step rfl  -- 1.4.0 storage_dead _6
  exact_step rfl  -- 1.4.1 storage_dead _5
  exact_step rfl  -- 1.4.2 storage_dead _4
  exact_step rfl  -- 1.4 goto
  exact_step (ret_step rfl (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.5 ret
  exact_step rfl  -- 0.2.0 storage_dead _12
  exact_step rfl  -- 0.2.1 storage_dead _9
  exact_step rfl  -- 0.2.2 storage_live _14
  exact_step rfl  -- 0.2.3 assign _14 aggregate_adt_enum
  exact_step (call_step (by exact args_ok (some_ok (num_ok (by assumption))) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.2 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.0.0 assign _3 discriminant
  exact_step rfl  -- 3.0 switch_int
  exact_step rfl  -- 3.3.0 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 3.3.1 assign _4 use
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.3.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.3.3 storage_dead _4
  exact_step rfl  -- 3.3 goto
  exact_step (ret_step rfl (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.4 ret
  exact_step rfl  -- 0.3.0 storage_dead _14
  exact_step rfl  -- 0.3.1 storage_dead _8
  exact_step (core_step (rfl) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.3 core_call try_branch_result
  exact_step rfl  -- 0.4.0 storage_dead _7
  exact_step rfl  -- 0.4.1 place_mention _6
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.2 assign _15 discriminant
  exact_step rfl  -- 0.4 switch_int
  exact_step rfl  -- 0.6.0 storage_live _19
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.1 assign _19 use
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.2 assign _5 use
  exact_step rfl  -- 0.6.3 storage_dead _19
  exact_step rfl  -- 0.6.4 storage_dead _6
  exact_step rfl  -- 0.6.5 storage_live _20
  exact_step rfl  -- 0.6.6 storage_live _21
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.7 assign _21 use
  exact_step rfl  -- 0.6.8 storage_live _22
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.9 assign _22 use
  exact_step (assign_step (bin_eval .le rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.10 assign _20 binary
  exact_step rfl  -- 0.6.11 storage_dead _22
  exact_step rfl  -- 0.6.12 storage_dead _21
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.13 assign _0 aggregate_adt_enum
  exact_step rfl  -- 0.6.14 storage_dead _20
  exact_step rfl  -- 0.6.15 storage_dead _5
  exact_step rfl  -- 0.6 goto
  exact Ends.done (return_step (return_one hCM (.inl (List.Mem.head _))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.9 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_false {b c s l : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : b < intWidthModulus .i64) (_ : c < intWidthModulus .i64) (_ : s < intWidthModulus .i64) (_ : l < intWidthModulus .i64)
    (_ : s + l < intWidthModulus .i64) (_ : s + l + b < intWidthModulus .i64)
    (h0 : evalBinOp .le (num .i64 (s + l + b)) (num .i64 c) = .ok (.bool false)) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 b, num .i64 c, num .i64 s, num .i64 l] cm) (fun out => out = .returned ⟨answerVal errors (.ok false), cm⟩) := by
  have hOld : Older cm.allocations (fresh cm) := fun a ha => entry_allocId_lt cm a ha
  have hB : Behind ⟨fresh cm + 1, cm.allocations ++ [cell (fresh cm) (encoded b)], []⟩ (fresh cm) 0 b :=
    behind_cell (by assumption) (find_last (x := cell (fresh cm) (encoded b)) hOld)
  exact_step rfl  -- 0.0.0 storage_live _5
  exact_step rfl  -- 0.0.1 storage_live _6
  exact_step rfl  -- 0.0.2 storage_live _7
  exact_step rfl  -- 0.0.3 storage_live _8
  exact_step rfl  -- 0.0.4 storage_live _9
  exact_step rfl  -- 0.0.5 storage_live _10
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.6 assign _10 use
  exact_step rfl  -- 0.0.7 storage_live _11
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.8 assign _11 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0 core_call num_checked_add
  exact_step rfl  -- 0.1.0 storage_dead _11
  exact_step rfl  -- 0.1.1 storage_dead _10
  exact_step rfl  -- 0.1.2 storage_live _12
  exact_step rfl  -- 0.1.3 storage_live _13
  exact_step (assign_mem_in (ref_eval (by assumption) hOld rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.1.4 assign _13 ref
  exact_step (assign_step (struct_eval rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.1.5 assign _12 aggregate_struct
  exact_step rfl  -- 0.1.6 storage_dead _13
  exact_step (call_step (by exact args_ok (some_ok (num_ok (by assumption))) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl (by exact refs_two (s := .option u64) (t := Captured.ty_0) rfl (env_refs hB)) rfl rfl rfl)  -- 0.1 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.3.0 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.1 assign _4 use
  exact_step rfl  -- 1.3.2 storage_live _5
  exact_step (assign_in (env_retag hB rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.3 assign _5 use_retag
  exact_step rfl  -- 1.3.4 storage_live _6
  exact_step (assign_in (struct_eval rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.5 assign _6 aggregate_struct
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.6 assign _7 use
  exact_step (call_step (by exact args_ok rfl (args_ok (num_ok (by assumption)) rfl)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl (by exact refs_two (s := Captured.ty_0) (t := u64) (env_refs hB) rfl) rfl rfl rfl)  -- 1.3 call
  exact_step rfl  -- 2.0.0 storage_live _3
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _3 use
  exact_step rfl  -- 2.0.2 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.3 assign _5 use
  exact_step (assign_in (deref_eval hB rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.4 assign _4 use
  exact_step (core_in (add_call (by assumption) (by assumption) (by assumption)) (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0 core_call num_checked_add
  exact_step rfl  -- 2.1.0 storage_dead _4
  exact_step rfl  -- 2.1.1 storage_dead _3
  exact_step (ret_step rfl (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1 ret
  exact_step rfl  -- 1.4.0 storage_dead _6
  exact_step rfl  -- 1.4.1 storage_dead _5
  exact_step rfl  -- 1.4.2 storage_dead _4
  exact_step rfl  -- 1.4 goto
  exact_step (ret_step rfl (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.5 ret
  exact_step rfl  -- 0.2.0 storage_dead _12
  exact_step rfl  -- 0.2.1 storage_dead _9
  exact_step rfl  -- 0.2.2 storage_live _14
  exact_step rfl  -- 0.2.3 assign _14 aggregate_adt_enum
  exact_step (call_step (by exact args_ok (some_ok (num_ok (by assumption))) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.2 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.0.0 assign _3 discriminant
  exact_step rfl  -- 3.0 switch_int
  exact_step rfl  -- 3.3.0 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 3.3.1 assign _4 use
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.3.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.3.3 storage_dead _4
  exact_step rfl  -- 3.3 goto
  exact_step (ret_step rfl (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.4 ret
  exact_step rfl  -- 0.3.0 storage_dead _14
  exact_step rfl  -- 0.3.1 storage_dead _8
  exact_step (core_step (rfl) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.3 core_call try_branch_result
  exact_step rfl  -- 0.4.0 storage_dead _7
  exact_step rfl  -- 0.4.1 place_mention _6
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.2 assign _15 discriminant
  exact_step rfl  -- 0.4 switch_int
  exact_step rfl  -- 0.6.0 storage_live _19
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.1 assign _19 use
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.2 assign _5 use
  exact_step rfl  -- 0.6.3 storage_dead _19
  exact_step rfl  -- 0.6.4 storage_dead _6
  exact_step rfl  -- 0.6.5 storage_live _20
  exact_step rfl  -- 0.6.6 storage_live _21
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.7 assign _21 use
  exact_step rfl  -- 0.6.8 storage_live _22
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.9 assign _22 use
  exact_step (assign_step (bin_eval .le rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.10 assign _20 binary
  exact_step rfl  -- 0.6.11 storage_dead _22
  exact_step rfl  -- 0.6.12 storage_dead _21
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.13 assign _0 aggregate_adt_enum
  exact_step rfl  -- 0.6.14 storage_dead _20
  exact_step rfl  -- 0.6.15 storage_dead _5
  exact_step rfl  -- 0.6 goto
  exact Ends.done (return_step (return_one hCM (.inl (List.Mem.head _))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.9 ret

/-! ## What the function calls, on every argument each can be given -/

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem and_then_none {aid o n cm} (hCM : validCallerMemory cm = true) (_ : Behind (entryMemoryWithCaller cm) aid o n) :
    Ends (at_ 1 Captured.body_1).entryProg (stateV2 (frameV2 1 0 0 (initLocalsLoop Captured.body_1 [.optionVal none, .tuple [.ptr ⟨some aid, o, .isize⟩]] 0 Captured.body_1.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.2.0 assign _0 aggregate_option
  exact_step rfl  -- 1.2 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 1.5 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem and_then_over {aid o n x cm} (hCM : validCallerMemory cm = true) (hB : Behind (entryMemoryWithCaller cm) aid o n) (_ : n < intWidthModulus .i64) (_ : x < intWidthModulus .i64) (_ : ¬ x + n < 2 ^ 64) :
    Ends (at_ 1 Captured.body_1).entryProg (stateV2 (frameV2 1 0 0 (initLocalsLoop Captured.body_1 [.optionVal (some (num .i64 x)), .tuple [.ptr ⟨some aid, o, .isize⟩]] 0 Captured.body_1.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.3.0 storage_live _4
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.1 assign _4 use
  exact_step rfl  -- 1.3.2 storage_live _5
  exact_step (assign_step (env_retag hB rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.3 assign _5 use_retag
  exact_step rfl  -- 1.3.4 storage_live _6
  exact_step (assign_step (struct_eval rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.5 assign _6 aggregate_struct
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.6 assign _7 use
  exact_step (call_step (by exact args_ok rfl (args_ok (num_ok (by assumption)) rfl)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl (by exact refs_two (s := Captured.ty_0) (t := u64) (env_refs hB) rfl) rfl rfl rfl)  -- 1.3 call
  exact_step rfl  -- 2.0.0 storage_live _3
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _3 use
  exact_step rfl  -- 2.0.2 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.3 assign _5 use
  exact_step (assign_in (deref_eval hB rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.4 assign _4 use
  exact_step (core_in (add_call_none (by assumption) (by assumption) (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0 core_call num_checked_add
  exact_step rfl  -- 2.1.0 storage_dead _4
  exact_step rfl  -- 2.1.1 storage_dead _3
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1 ret
  exact_step rfl  -- 1.4.0 storage_dead _6
  exact_step rfl  -- 1.4.1 storage_dead _5
  exact_step rfl  -- 1.4.2 storage_dead _4
  exact_step rfl  -- 1.4 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 1.5 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem and_then_fits {aid o n x cm} (hCM : validCallerMemory cm = true) (hB : Behind (entryMemoryWithCaller cm) aid o n) (_ : n < intWidthModulus .i64) (_ : x < intWidthModulus .i64) (_ : x + n < intWidthModulus .i64) :
    Ends (at_ 1 Captured.body_1).entryProg (stateV2 (frameV2 1 0 0 (initLocalsLoop Captured.body_1 [.optionVal (some (num .i64 x)), .tuple [.ptr ⟨some aid, o, .isize⟩]] 0 Captured.body_1.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.3.0 storage_live _4
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.1 assign _4 use
  exact_step rfl  -- 1.3.2 storage_live _5
  exact_step (assign_step (env_retag hB rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.3 assign _5 use_retag
  exact_step rfl  -- 1.3.4 storage_live _6
  exact_step (assign_step (struct_eval rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.5 assign _6 aggregate_struct
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.6 assign _7 use
  exact_step (call_step (by exact args_ok rfl (args_ok (num_ok (by assumption)) rfl)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl (by exact refs_two (s := Captured.ty_0) (t := u64) (env_refs hB) rfl) rfl rfl rfl)  -- 1.3 call
  exact_step rfl  -- 2.0.0 storage_live _3
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _3 use
  exact_step rfl  -- 2.0.2 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.3 assign _5 use
  exact_step (assign_in (deref_eval hB rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.4 assign _4 use
  exact_step (core_in (add_call (by assumption) (by assumption) (by assumption)) (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0 core_call num_checked_add
  exact_step rfl  -- 2.1.0 storage_dead _4
  exact_step rfl  -- 2.1.1 storage_dead _3
  exact_step (ret_step rfl (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1 ret
  exact_step rfl  -- 1.4.0 storage_dead _6
  exact_step rfl  -- 1.4.1 storage_dead _5
  exact_step rfl  -- 1.4.2 storage_dead _4
  exact_step rfl  -- 1.4 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 1.5 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem closure_over {aid o n x cm} (hCM : validCallerMemory cm = true) (hB : Behind (entryMemoryWithCaller cm) aid o n) (_ : n < intWidthModulus .i64) (_ : x < intWidthModulus .i64) (_ : ¬ x + n < 2 ^ 64) :
    Ends (at_ 2 Captured.body_2).entryProg (stateV2 (frameV2 2 0 0 (initLocalsLoop Captured.body_2 [.tuple [.ptr ⟨some aid, o, .isize⟩], num .i64 x] 0 Captured.body_2.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step rfl  -- 2.0.0 storage_live _3
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _3 use
  exact_step rfl  -- 2.0.2 storage_live _4
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.3 assign _5 use
  exact_step (assign_step (deref_eval hB rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.4 assign _4 use
  exact_step (core_step (add_call_none (by assumption) (by assumption) (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0 core_call num_checked_add
  exact_step rfl  -- 2.1.0 storage_dead _4
  exact_step rfl  -- 2.1.1 storage_dead _3
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 2.1 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem closure_fits {aid o n x cm} (hCM : validCallerMemory cm = true) (hB : Behind (entryMemoryWithCaller cm) aid o n) (_ : n < intWidthModulus .i64) (_ : x < intWidthModulus .i64) (_ : x + n < intWidthModulus .i64) :
    Ends (at_ 2 Captured.body_2).entryProg (stateV2 (frameV2 2 0 0 (initLocalsLoop Captured.body_2 [.tuple [.ptr ⟨some aid, o, .isize⟩], num .i64 x] 0 Captured.body_2.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step rfl  -- 2.0.0 storage_live _3
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _3 use
  exact_step rfl  -- 2.0.2 storage_live _4
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.3 assign _5 use
  exact_step (assign_step (deref_eval hB rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.4 assign _4 use
  exact_step (core_step (add_call (by assumption) (by assumption) (by assumption)) (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0 core_call num_checked_add
  exact_step rfl  -- 2.1.0 storage_dead _4
  exact_step rfl  -- 2.1.1 storage_dead _3
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 2.1 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem ok_or_none {i k cm} (hCM : validCallerMemory cm = true) (_ : checkValV2 (.enumVal i k) errorTy = true) :
    Ends (at_ 3 Captured.body_3).entryProg (stateV2 (frameV2 3 0 0 (initLocalsLoop Captured.body_3 [.optionVal none, .enumVal i k] 0 Captured.body_3.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.0.0 assign _3 discriminant
  exact_step rfl  -- 3.0 switch_int
  exact_step rfl  -- 3.2.0 storage_live _5
  exact_step (assign_step (use_eval rfl rfl) (by exact by assumption) rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.1 assign _5 use
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (by assumption) rfl)) (by exact fields_ok (by assumption) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.2.3 storage_dead _5
  exact_step rfl  -- 3.2 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 3.4 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem ok_or_some {i k n cm} (hCM : validCallerMemory cm = true) (_ : checkValV2 (.enumVal i k) errorTy = true) (_ : n < intWidthModulus .i64) :
    Ends (at_ 3 Captured.body_3).entryProg (stateV2 (frameV2 3 0 0 (initLocalsLoop Captured.body_3 [.optionVal (some (num .i64 n)), .enumVal i k] 0 Captured.body_3.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.0.0 assign _3 discriminant
  exact_step rfl  -- 3.0 switch_int
  exact_step rfl  -- 3.3.0 storage_live _4
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 3.3.1 assign _4 use
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.3.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.3.3 storage_dead _4
  exact_step rfl  -- 3.3 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 3.4 ret

end Proof

end
