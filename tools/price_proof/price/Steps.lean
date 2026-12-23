module
prelude
public import Rounding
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

/-- Why a `u128` is no `u64`: the one field of the core library's `TryFromIntError`, as captured. -/
abbrev reasonTy : MirTy := match Captured.ty_19 with
  | .struct_ _ [reason] => reason
  | _ => .unit

/-- The start of a run of the function. -/
noncomputable abbrev entry (args : List Val) (cm : CallerMemory) : State :=
  stateV2 (frameV2 0 0 0 (initLocalsLoop Captured.body_0 args 0 Captured.body_0.locals)) cm (entryMemoryWithCaller cm)

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_zero_d {d q u v : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : d < intWidthModulus .i64) (_ : q < intWidthModulus .i64) (_ : u < intWidthModulus .i64) (_ : v < intWidthModulus .i64)
    (h0 : evalBinOp .eq (num .i64 d) (num .i64 0) = .ok (.bool true)) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 d, num .i64 q, num .i64 u, num .i64 v] cm) (fun out => out = .returned ⟨answerVal errors .zeroInput, cm⟩) := by
  exact_step rfl  -- 0.0.0 storage_live _5
  exact_step rfl  -- 0.0.1 storage_live _6
  exact_step rfl  -- 0.0.2 storage_live _7
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.4 assign _6 binary
  exact_step rfl  -- 0.0 switch_int
  exact_step rfl  -- 0.1.0 storage_dead _7
  exact_step rfl  -- 0.1 goto
  exact_step rfl  -- 0.8.0 storage_live _15
  exact_step rfl  -- 0.8.1 assign _15 aggregate_adt_enum
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.8.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 0.8.3 storage_dead _15
  exact_step rfl  -- 0.8.4 storage_dead _12
  exact_step rfl  -- 0.8.5 storage_dead _10
  exact_step rfl  -- 0.8.6 storage_dead _8
  exact_step rfl  -- 0.8.7 storage_dead _6
  exact_step rfl  -- 0.8.8 storage_dead _5
  exact_step rfl  -- 0.8 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.32 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_zero_q {d q u v : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : d < intWidthModulus .i64) (_ : q < intWidthModulus .i64) (_ : u < intWidthModulus .i64) (_ : v < intWidthModulus .i64)
    (h0 : evalBinOp .eq (num .i64 d) (num .i64 0) = .ok (.bool false))
    (h1 : evalBinOp .eq (num .i64 q) (num .i64 0) = .ok (.bool true)) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 d, num .i64 q, num .i64 u, num .i64 v] cm) (fun out => out = .returned ⟨answerVal errors .zeroInput, cm⟩) := by
  exact_step rfl  -- 0.0.0 storage_live _5
  exact_step rfl  -- 0.0.1 storage_live _6
  exact_step rfl  -- 0.0.2 storage_live _7
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.4 assign _6 binary
  exact_step rfl  -- 0.0 switch_int
  exact_step rfl  -- 0.2.0 storage_dead _7
  exact_step rfl  -- 0.2.1 storage_live _8
  exact_step rfl  -- 0.2.2 storage_live _9
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.2.3 assign _9 use
  exact_step (assign_step (bin_eval .eq rfl rfl h1) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2.4 assign _8 binary
  exact_step rfl  -- 0.2 switch_int
  exact_step rfl  -- 0.3.0 storage_dead _9
  exact_step rfl  -- 0.3 goto
  exact_step rfl  -- 0.8.0 storage_live _15
  exact_step rfl  -- 0.8.1 assign _15 aggregate_adt_enum
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.8.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 0.8.3 storage_dead _15
  exact_step rfl  -- 0.8.4 storage_dead _12
  exact_step rfl  -- 0.8.5 storage_dead _10
  exact_step rfl  -- 0.8.6 storage_dead _8
  exact_step rfl  -- 0.8.7 storage_dead _6
  exact_step rfl  -- 0.8.8 storage_dead _5
  exact_step rfl  -- 0.8 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.32 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_zero_u {d q u v : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : d < intWidthModulus .i64) (_ : q < intWidthModulus .i64) (_ : u < intWidthModulus .i64) (_ : v < intWidthModulus .i64)
    (h0 : evalBinOp .eq (num .i64 d) (num .i64 0) = .ok (.bool false))
    (h1 : evalBinOp .eq (num .i64 q) (num .i64 0) = .ok (.bool false))
    (h2 : evalBinOp .eq (num .i64 u) (num .i64 0) = .ok (.bool true)) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 d, num .i64 q, num .i64 u, num .i64 v] cm) (fun out => out = .returned ⟨answerVal errors .zeroInput, cm⟩) := by
  exact_step rfl  -- 0.0.0 storage_live _5
  exact_step rfl  -- 0.0.1 storage_live _6
  exact_step rfl  -- 0.0.2 storage_live _7
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.4 assign _6 binary
  exact_step rfl  -- 0.0 switch_int
  exact_step rfl  -- 0.2.0 storage_dead _7
  exact_step rfl  -- 0.2.1 storage_live _8
  exact_step rfl  -- 0.2.2 storage_live _9
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.2.3 assign _9 use
  exact_step (assign_step (bin_eval .eq rfl rfl h1) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2.4 assign _8 binary
  exact_step rfl  -- 0.2 switch_int
  exact_step rfl  -- 0.4.0 storage_dead _9
  exact_step rfl  -- 0.4.1 storage_live _10
  exact_step rfl  -- 0.4.2 storage_live _11
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.3 assign _11 use
  exact_step (assign_step (bin_eval .eq rfl rfl h2) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.4 assign _10 binary
  exact_step rfl  -- 0.4 switch_int
  exact_step rfl  -- 0.5.0 storage_dead _11
  exact_step rfl  -- 0.5 goto
  exact_step rfl  -- 0.8.0 storage_live _15
  exact_step rfl  -- 0.8.1 assign _15 aggregate_adt_enum
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.8.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 0.8.3 storage_dead _15
  exact_step rfl  -- 0.8.4 storage_dead _12
  exact_step rfl  -- 0.8.5 storage_dead _10
  exact_step rfl  -- 0.8.6 storage_dead _8
  exact_step rfl  -- 0.8.7 storage_dead _6
  exact_step rfl  -- 0.8.8 storage_dead _5
  exact_step rfl  -- 0.8 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.32 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_zero_v {d q u v : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : d < intWidthModulus .i64) (_ : q < intWidthModulus .i64) (_ : u < intWidthModulus .i64) (_ : v < intWidthModulus .i64)
    (h0 : evalBinOp .eq (num .i64 d) (num .i64 0) = .ok (.bool false))
    (h1 : evalBinOp .eq (num .i64 q) (num .i64 0) = .ok (.bool false))
    (h2 : evalBinOp .eq (num .i64 u) (num .i64 0) = .ok (.bool false))
    (h3 : evalBinOp .eq (num .i64 v) (num .i64 0) = .ok (.bool true)) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 d, num .i64 q, num .i64 u, num .i64 v] cm) (fun out => out = .returned ⟨answerVal errors .zeroInput, cm⟩) := by
  exact_step rfl  -- 0.0.0 storage_live _5
  exact_step rfl  -- 0.0.1 storage_live _6
  exact_step rfl  -- 0.0.2 storage_live _7
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.4 assign _6 binary
  exact_step rfl  -- 0.0 switch_int
  exact_step rfl  -- 0.2.0 storage_dead _7
  exact_step rfl  -- 0.2.1 storage_live _8
  exact_step rfl  -- 0.2.2 storage_live _9
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.2.3 assign _9 use
  exact_step (assign_step (bin_eval .eq rfl rfl h1) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2.4 assign _8 binary
  exact_step rfl  -- 0.2 switch_int
  exact_step rfl  -- 0.4.0 storage_dead _9
  exact_step rfl  -- 0.4.1 storage_live _10
  exact_step rfl  -- 0.4.2 storage_live _11
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.3 assign _11 use
  exact_step (assign_step (bin_eval .eq rfl rfl h2) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.4 assign _10 binary
  exact_step rfl  -- 0.4 switch_int
  exact_step rfl  -- 0.6.0 storage_dead _11
  exact_step rfl  -- 0.6.1 storage_live _12
  exact_step rfl  -- 0.6.2 storage_live _13
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.3 assign _13 use
  exact_step (assign_step (bin_eval .eq rfl rfl h3) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.4 assign _12 binary
  exact_step rfl  -- 0.6 switch_int
  exact_step rfl  -- 0.7.0 storage_dead _13
  exact_step rfl  -- 0.7 goto
  exact_step rfl  -- 0.8.0 storage_live _15
  exact_step rfl  -- 0.8.1 assign _15 aggregate_adt_enum
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.8.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 0.8.3 storage_dead _15
  exact_step rfl  -- 0.8.4 storage_dead _12
  exact_step rfl  -- 0.8.5 storage_dead _10
  exact_step rfl  -- 0.8.6 storage_dead _8
  exact_step rfl  -- 0.8.7 storage_dead _6
  exact_step rfl  -- 0.8.8 storage_dead _5
  exact_step rfl  -- 0.8 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.32 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_overflow {d q u v : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : d < intWidthModulus .i64) (_ : q < intWidthModulus .i64) (_ : u < intWidthModulus .i64) (_ : v < intWidthModulus .i64)
    (_ : v < intWidthModulus .i128) (_ : u < intWidthModulus .i128)
    (_ : 0 < d) (_ : 0 < q) (_ : 0 < v) (_ : 0 < ceilDiv d q * u)
    (_ : ceilDiv d q < intWidthModulus .i64) (_ : ceilDiv d q < intWidthModulus .i128)
    (_ : ceilDiv d q * u < intWidthModulus .i128) (_ : price d q u v < intWidthModulus .i128)
    (h0 : evalBinOp .eq (num .i64 d) (num .i64 0) = .ok (.bool false))
    (h1 : evalBinOp .eq (num .i64 q) (num .i64 0) = .ok (.bool false))
    (h2 : evalBinOp .eq (num .i64 u) (num .i64 0) = .ok (.bool false))
    (h3 : evalBinOp .eq (num .i64 v) (num .i64 0) = .ok (.bool false))
    (h4 : evalBinOp .gt (num .i128 (price d q u v)) (num .i128 18446744073709551615) = .ok (.bool true)) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 d, num .i64 q, num .i64 u, num .i64 v] cm) (fun out => out = .returned ⟨answerVal errors .overflow, cm⟩) := by
  exact_step rfl  -- 0.0.0 storage_live _5
  exact_step rfl  -- 0.0.1 storage_live _6
  exact_step rfl  -- 0.0.2 storage_live _7
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.4 assign _6 binary
  exact_step rfl  -- 0.0 switch_int
  exact_step rfl  -- 0.2.0 storage_dead _7
  exact_step rfl  -- 0.2.1 storage_live _8
  exact_step rfl  -- 0.2.2 storage_live _9
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.2.3 assign _9 use
  exact_step (assign_step (bin_eval .eq rfl rfl h1) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2.4 assign _8 binary
  exact_step rfl  -- 0.2 switch_int
  exact_step rfl  -- 0.4.0 storage_dead _9
  exact_step rfl  -- 0.4.1 storage_live _10
  exact_step rfl  -- 0.4.2 storage_live _11
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.3 assign _11 use
  exact_step (assign_step (bin_eval .eq rfl rfl h2) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.4 assign _10 binary
  exact_step rfl  -- 0.4 switch_int
  exact_step rfl  -- 0.6.0 storage_dead _11
  exact_step rfl  -- 0.6.1 storage_live _12
  exact_step rfl  -- 0.6.2 storage_live _13
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.3 assign _13 use
  exact_step (assign_step (bin_eval .eq rfl rfl h3) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.4 assign _12 binary
  exact_step rfl  -- 0.6 switch_int
  exact_step rfl  -- 0.9.0 storage_dead _13
  exact_step rfl  -- 0.9.1 assign _5 use
  exact_step rfl  -- 0.9.2 storage_dead _12
  exact_step rfl  -- 0.9.3 storage_dead _10
  exact_step rfl  -- 0.9.4 storage_dead _8
  exact_step rfl  -- 0.9.5 storage_dead _6
  exact_step rfl  -- 0.9.6 storage_dead _5
  exact_step rfl  -- 0.9.7 storage_live _16
  exact_step rfl  -- 0.9.8 storage_live _17
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.9.9 assign _17 use
  exact_step rfl  -- 0.9.10 storage_live _18
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.9.11 assign _18 use
  exact_step (core_step (divCeil_call (w := .i64) (by assumption) (by assumption) (by assumption) (by assumption) rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.9 core_call num_div_ceil
  exact_step rfl  -- 0.10.0 storage_dead _18
  exact_step rfl  -- 0.10.1 storage_dead _17
  exact_step rfl  -- 0.10.2 storage_live _19
  exact_step rfl  -- 0.10.3 storage_live _20
  exact_step rfl  -- 0.10.4 storage_live _21
  exact_step rfl  -- 0.10.5 storage_live _22
  exact_step rfl  -- 0.10.6 storage_live _23
  exact_step rfl  -- 0.10.7 storage_live _24
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.10.8 assign _24 use
  exact_step (core_step (widen_call (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.10 core_call int_from_widen
  exact_step rfl  -- 0.11.0 storage_dead _24
  exact_step rfl  -- 0.11.1 storage_live _25
  exact_step rfl  -- 0.11.2 storage_live _26
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.11.3 assign _26 use
  exact_step (core_step (widen_call (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.11 core_call int_from_widen
  exact_step rfl  -- 0.12.0 storage_dead _26
  exact_step (core_step (mul_call (by assumption) (by assumption)) (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.12 core_call num_checked_mul
  exact_step rfl  -- 0.13.0 storage_dead _25
  exact_step rfl  -- 0.13.1 storage_dead _23
  exact_step rfl  -- 0.13.2 storage_live _27
  exact_step rfl  -- 0.13.3 assign _27 aggregate_adt_enum
  exact_step (call_step (by exact args_ok (some_ok (num_ok (by assumption))) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.13 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.3.0 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.1 assign _4 use
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 1.3.3 storage_dead _4
  exact_step rfl  -- 1.3 goto
  exact_step (ret_step rfl (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.4 ret
  exact_step rfl  -- 0.14.0 storage_dead _27
  exact_step rfl  -- 0.14.1 storage_dead _22
  exact_step (core_step (rfl) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.14 core_call try_branch_result
  exact_step rfl  -- 0.15.0 storage_dead _21
  exact_step rfl  -- 0.15.1 place_mention _20
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.15.2 assign _28 discriminant
  exact_step rfl  -- 0.15 switch_int
  exact_step rfl  -- 0.17.0 storage_live _32
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.17.1 assign _32 use
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.17.2 assign _19 use
  exact_step rfl  -- 0.17.3 storage_dead _32
  exact_step rfl  -- 0.17.4 storage_dead _20
  exact_step rfl  -- 0.17.5 storage_live _33
  exact_step rfl  -- 0.17.6 storage_live _34
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.17.7 assign _34 use
  exact_step rfl  -- 0.17.8 storage_live _35
  exact_step rfl  -- 0.17.9 storage_live _36
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.17.10 assign _36 use
  exact_step (core_step (widen_call (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.17 core_call int_from_widen
  exact_step rfl  -- 0.20.0 storage_dead _36
  exact_step (core_step (divCeil_call (w := .i128) (by assumption) (by assumption) (by assumption) (by assumption) rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.20 core_call num_div_ceil
  exact_step rfl  -- 0.21.0 storage_dead _35
  exact_step rfl  -- 0.21.1 storage_dead _34
  exact_step rfl  -- 0.21.2 storage_live _37
  exact_step rfl  -- 0.21.3 storage_live _38
  exact_step rfl  -- 0.21.4 storage_live _39
  exact_step rfl  -- 0.21.5 storage_live _40
  exact_step rfl  -- 0.21.6 storage_live _41
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.21.7 assign _41 use
  exact_step (call_step (by exact args_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.21 call
  exact_step rfl  -- 2.0.0 storage_live _2
  exact_step (assign_in (bin_eval .gt rfl rfl h4) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _2 binary
  exact_step rfl  -- 2.0 switch_int
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1.0 assign _0 aggregate_adt_enum
  exact_step rfl  -- 2.1 goto
  exact_step rfl  -- 2.3.0 storage_dead _2
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.3 ret
  exact_step rfl  -- 0.22.0 storage_dead _41
  exact_step rfl  -- 0.22.1 storage_live _42
  exact_step rfl  -- 0.22.2 assign _42 aggregate_struct
  exact_step (call_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.22 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.0.0 assign _3 discriminant
  exact_step rfl  -- 3.0 switch_int
  exact_step rfl  -- 3.2.0 storage_live _5
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.1 assign _5 use
  exact_step rfl  -- 3.2.2 storage_live _6
  exact_step rfl  -- 3.2.3 storage_live _7
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.4 assign _7 use
  exact_step rfl  -- 3.2.5 storage_live _8
  exact_step (assign_in (struct_eval rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.6 assign _8 aggregate_struct
  exact_step (assign_in (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.7 assign _9 use
  exact_step (call_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 3.2 call
  exact_step rfl  -- 4.0.0 assign _0 aggregate_adt_enum
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 4.0 ret
  exact_step rfl  -- 3.4.0 storage_dead _8
  exact_step rfl  -- 3.4.1 storage_dead _7
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.4.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.4.3 storage_dead _6
  exact_step rfl  -- 3.4.4 storage_dead _5
  exact_step rfl  -- 3.4 goto
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.5 ret
  exact_step rfl  -- 0.23.0 storage_dead _42
  exact_step rfl  -- 0.23.1 storage_dead _40
  exact_step (core_step (rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.23 core_call try_branch_result
  exact_step rfl  -- 0.24.0 storage_dead _39
  exact_step rfl  -- 0.24.1 place_mention _38
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.24.2 assign _43 discriminant
  exact_step rfl  -- 0.24 switch_int
  exact_step rfl  -- 0.26.0 storage_live _44
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.26.1 assign _44 use
  exact_step rfl  -- 0.26.2 storage_live _46
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.26.3 assign _46 use
  exact_step (core_step (rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.26 core_call from_residual_result
  exact_step rfl  -- 0.27.0 storage_dead _46
  exact_step rfl  -- 0.27.1 storage_dead _44
  exact_step rfl  -- 0.27.2 storage_dead _38
  exact_step rfl  -- 0.27 goto
  exact_step rfl  -- 0.30.0 storage_dead _37
  exact_step rfl  -- 0.30.1 storage_dead _33
  exact_step rfl  -- 0.30 goto
  exact_step rfl  -- 0.31.0 storage_dead _19
  exact_step rfl  -- 0.31.1 storage_dead _16
  exact_step rfl  -- 0.31 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.32 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem walk_ok {d q u v : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : d < intWidthModulus .i64) (_ : q < intWidthModulus .i64) (_ : u < intWidthModulus .i64) (_ : v < intWidthModulus .i64)
    (_ : v < intWidthModulus .i128) (_ : u < intWidthModulus .i128)
    (_ : 0 < d) (_ : 0 < q) (_ : 0 < v) (_ : 0 < ceilDiv d q * u)
    (_ : ceilDiv d q < intWidthModulus .i64) (_ : ceilDiv d q < intWidthModulus .i128)
    (_ : ceilDiv d q * u < intWidthModulus .i128) (_ : price d q u v < intWidthModulus .i128) (_ : price d q u v < intWidthModulus .i64)
    (h0 : evalBinOp .eq (num .i64 d) (num .i64 0) = .ok (.bool false))
    (h1 : evalBinOp .eq (num .i64 q) (num .i64 0) = .ok (.bool false))
    (h2 : evalBinOp .eq (num .i64 u) (num .i64 0) = .ok (.bool false))
    (h3 : evalBinOp .eq (num .i64 v) (num .i64 0) = .ok (.bool false))
    (h4 : evalBinOp .gt (num .i128 (price d q u v)) (num .i128 18446744073709551615) = .ok (.bool false))
    (h5 : evalBinOp .eq (num .i64 (price d q u v)) (num .i64 0) = .ok (.bool false)) :
    Ends (at_ 0 Captured.body_0).entryProg (entry [num .i64 d, num .i64 q, num .i64 u, num .i64 v] cm) (fun out => out = .returned ⟨answerVal errors (.ok (price d q u v)), cm⟩) := by
  exact_step rfl  -- 0.0.0 storage_live _5
  exact_step rfl  -- 0.0.1 storage_live _6
  exact_step rfl  -- 0.0.2 storage_live _7
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.0.4 assign _6 binary
  exact_step rfl  -- 0.0 switch_int
  exact_step rfl  -- 0.2.0 storage_dead _7
  exact_step rfl  -- 0.2.1 storage_live _8
  exact_step rfl  -- 0.2.2 storage_live _9
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.2.3 assign _9 use
  exact_step (assign_step (bin_eval .eq rfl rfl h1) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.2.4 assign _8 binary
  exact_step rfl  -- 0.2 switch_int
  exact_step rfl  -- 0.4.0 storage_dead _9
  exact_step rfl  -- 0.4.1 storage_live _10
  exact_step rfl  -- 0.4.2 storage_live _11
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.3 assign _11 use
  exact_step (assign_step (bin_eval .eq rfl rfl h2) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4.4 assign _10 binary
  exact_step rfl  -- 0.4 switch_int
  exact_step rfl  -- 0.6.0 storage_dead _11
  exact_step rfl  -- 0.6.1 storage_live _12
  exact_step rfl  -- 0.6.2 storage_live _13
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.3 assign _13 use
  exact_step (assign_step (bin_eval .eq rfl rfl h3) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.6.4 assign _12 binary
  exact_step rfl  -- 0.6 switch_int
  exact_step rfl  -- 0.9.0 storage_dead _13
  exact_step rfl  -- 0.9.1 assign _5 use
  exact_step rfl  -- 0.9.2 storage_dead _12
  exact_step rfl  -- 0.9.3 storage_dead _10
  exact_step rfl  -- 0.9.4 storage_dead _8
  exact_step rfl  -- 0.9.5 storage_dead _6
  exact_step rfl  -- 0.9.6 storage_dead _5
  exact_step rfl  -- 0.9.7 storage_live _16
  exact_step rfl  -- 0.9.8 storage_live _17
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.9.9 assign _17 use
  exact_step rfl  -- 0.9.10 storage_live _18
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.9.11 assign _18 use
  exact_step (core_step (divCeil_call (w := .i64) (by assumption) (by assumption) (by assumption) (by assumption) rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.9 core_call num_div_ceil
  exact_step rfl  -- 0.10.0 storage_dead _18
  exact_step rfl  -- 0.10.1 storage_dead _17
  exact_step rfl  -- 0.10.2 storage_live _19
  exact_step rfl  -- 0.10.3 storage_live _20
  exact_step rfl  -- 0.10.4 storage_live _21
  exact_step rfl  -- 0.10.5 storage_live _22
  exact_step rfl  -- 0.10.6 storage_live _23
  exact_step rfl  -- 0.10.7 storage_live _24
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.10.8 assign _24 use
  exact_step (core_step (widen_call (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.10 core_call int_from_widen
  exact_step rfl  -- 0.11.0 storage_dead _24
  exact_step rfl  -- 0.11.1 storage_live _25
  exact_step rfl  -- 0.11.2 storage_live _26
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.11.3 assign _26 use
  exact_step (core_step (widen_call (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.11 core_call int_from_widen
  exact_step rfl  -- 0.12.0 storage_dead _26
  exact_step (core_step (mul_call (by assumption) (by assumption)) (by exact some_ok (num_ok (by assumption))) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.12 core_call num_checked_mul
  exact_step rfl  -- 0.13.0 storage_dead _25
  exact_step rfl  -- 0.13.1 storage_dead _23
  exact_step rfl  -- 0.13.2 storage_live _27
  exact_step rfl  -- 0.13.3 assign _27 aggregate_adt_enum
  exact_step (call_step (by exact args_ok (some_ok (num_ok (by assumption))) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.13 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.3.0 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.1 assign _4 use
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 1.3.3 storage_dead _4
  exact_step rfl  -- 1.3 goto
  exact_step (ret_step rfl (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 1.4 ret
  exact_step rfl  -- 0.14.0 storage_dead _27
  exact_step rfl  -- 0.14.1 storage_dead _22
  exact_step (core_step (rfl) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.14 core_call try_branch_result
  exact_step rfl  -- 0.15.0 storage_dead _21
  exact_step rfl  -- 0.15.1 place_mention _20
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.15.2 assign _28 discriminant
  exact_step rfl  -- 0.15 switch_int
  exact_step rfl  -- 0.17.0 storage_live _32
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.17.1 assign _32 use
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.17.2 assign _19 use
  exact_step rfl  -- 0.17.3 storage_dead _32
  exact_step rfl  -- 0.17.4 storage_dead _20
  exact_step rfl  -- 0.17.5 storage_live _33
  exact_step rfl  -- 0.17.6 storage_live _34
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.17.7 assign _34 use
  exact_step rfl  -- 0.17.8 storage_live _35
  exact_step rfl  -- 0.17.9 storage_live _36
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.17.10 assign _36 use
  exact_step (core_step (widen_call (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.17 core_call int_from_widen
  exact_step rfl  -- 0.20.0 storage_dead _36
  exact_step (core_step (divCeil_call (w := .i128) (by assumption) (by assumption) (by assumption) (by assumption) rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.20 core_call num_div_ceil
  exact_step rfl  -- 0.21.0 storage_dead _35
  exact_step rfl  -- 0.21.1 storage_dead _34
  exact_step rfl  -- 0.21.2 storage_live _37
  exact_step rfl  -- 0.21.3 storage_live _38
  exact_step rfl  -- 0.21.4 storage_live _39
  exact_step rfl  -- 0.21.5 storage_live _40
  exact_step rfl  -- 0.21.6 storage_live _41
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.21.7 assign _41 use
  exact_step (call_step (by exact args_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.21 call
  exact_step rfl  -- 2.0.0 storage_live _2
  exact_step (assign_in (bin_eval .gt rfl rfl h4) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _2 binary
  exact_step rfl  -- 2.0 switch_int
  exact_step rfl  -- 2.2.0 storage_live _3
  exact_step (assign_in (cast_eval (by assumption) (by assumption) rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.2.1 assign _3 cast
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 2.2.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 2.2.3 storage_dead _3
  exact_step rfl  -- 2.2 goto
  exact_step rfl  -- 2.3.0 storage_dead _2
  exact_step (ret_step rfl (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.3 ret
  exact_step rfl  -- 0.22.0 storage_dead _41
  exact_step rfl  -- 0.22.1 storage_live _42
  exact_step rfl  -- 0.22.2 assign _42 aggregate_struct
  exact_step (call_step (by exact args_ok (fields_ok (num_ok (by assumption)) rfl) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 0.22 call
  exact_step (assign_in (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.0.0 assign _3 discriminant
  exact_step rfl  -- 3.0 switch_int
  exact_step rfl  -- 3.3.0 storage_live _4
  exact_step (assign_in (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 3.3.1 assign _4 use
  exact_step (assign_in (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.3.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.3.3 storage_dead _4
  exact_step rfl  -- 3.3 goto
  exact_step (ret_step rfl (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.5 ret
  exact_step rfl  -- 0.23.0 storage_dead _42
  exact_step rfl  -- 0.23.1 storage_dead _40
  exact_step (core_step (rfl) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.23 core_call try_branch_result
  exact_step rfl  -- 0.24.0 storage_dead _39
  exact_step rfl  -- 0.24.1 place_mention _38
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.24.2 assign _43 discriminant
  exact_step rfl  -- 0.24 switch_int
  exact_step rfl  -- 0.25.0 storage_live _47
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.25.1 assign _47 use
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.25.2 assign _37 use
  exact_step rfl  -- 0.25.3 storage_dead _47
  exact_step rfl  -- 0.25.4 storage_dead _38
  exact_step rfl  -- 0.25.5 storage_live _48
  exact_step rfl  -- 0.25.6 storage_live _49
  exact_step rfl  -- 0.25.7 storage_live _50
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.25.8 assign _50 use
  exact_step (assign_step (bin_eval .eq rfl rfl h5) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.25.9 assign _49 binary
  exact_step rfl  -- 0.25 switch_int
  exact_step rfl  -- 0.29.0 storage_dead _50
  exact_step rfl  -- 0.29.1 assign _48 use
  exact_step rfl  -- 0.29.2 storage_dead _49
  exact_step rfl  -- 0.29.3 storage_dead _48
  exact_step rfl  -- 0.29.4 storage_live _53
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 0.29.5 assign _53 use
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 0.29.6 assign _0 aggregate_adt_enum
  exact_step rfl  -- 0.29.7 storage_dead _53
  exact_step rfl  -- 0.29.8 storage_dead _37
  exact_step rfl  -- 0.29.9 storage_dead _33
  exact_step rfl  -- 0.29.10 storage_dead _19
  exact_step rfl  -- 0.29.11 storage_dead _16
  exact_step rfl  -- 0.29 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 0.32 ret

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
theorem ok_or_some {i k n cm} (hCM : validCallerMemory cm = true) (_ : checkValV2 (.enumVal i k) errorTy = true) (_ : n < intWidthModulus .i128) :
    Ends (at_ 1 Captured.body_1).entryProg (stateV2 (frameV2 1 0 0 (initLocalsLoop Captured.body_1 [.optionVal (some (num .i128 n)), .enumVal i k] 0 Captured.body_1.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.0.0 assign _3 discriminant
  exact_step rfl  -- 1.0 switch_int
  exact_step rfl  -- 1.3.0 storage_live _4
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.1 assign _4 use
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 1.3.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 1.3.3 storage_dead _4
  exact_step rfl  -- 1.3 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 1.4 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem try_from_over {n cm} (hCM : validCallerMemory cm = true) (_ : n < intWidthModulus .i128) 
    (h0 : evalBinOp .gt (num .i128 n) (num .i128 18446744073709551615) = .ok (.bool true)) :
    Ends (at_ 2 Captured.body_2).entryProg (stateV2 (frameV2 2 0 0 (initLocalsLoop Captured.body_2 [num .i128 n] 0 Captured.body_2.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step rfl  -- 2.0.0 storage_live _2
  exact_step (assign_step (bin_eval .gt rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _2 binary
  exact_step rfl  -- 2.0 switch_int
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.1.0 assign _0 aggregate_adt_enum
  exact_step rfl  -- 2.1 goto
  exact_step rfl  -- 2.3.0 storage_dead _2
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 2.3 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem try_from_fits {n cm} (hCM : validCallerMemory cm = true) (_ : n < intWidthModulus .i128) (_ : n < intWidthModulus .i64)
    (h0 : evalBinOp .gt (num .i128 n) (num .i128 18446744073709551615) = .ok (.bool false)) :
    Ends (at_ 2 Captured.body_2).entryProg (stateV2 (frameV2 2 0 0 (initLocalsLoop Captured.body_2 [num .i128 n] 0 Captured.body_2.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step rfl  -- 2.0.0 storage_live _2
  exact_step (assign_step (bin_eval .gt rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.0.1 assign _2 binary
  exact_step rfl  -- 2.0 switch_int
  exact_step rfl  -- 2.2.0 storage_live _3
  exact_step (assign_step (cast_eval (by assumption) (by assumption) rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 2.2.1 assign _3 cast
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 2.2.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 2.2.3 storage_dead _3
  exact_step rfl  -- 2.2 goto
  exact_step rfl  -- 2.3.0 storage_dead _2
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 2.3 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem map_err_ok {n cm} (hCM : validCallerMemory cm = true) (_ : n < intWidthModulus .i64) :
    Ends (at_ 3 Captured.body_3).entryProg (stateV2 (frameV2 3 0 0 (initLocalsLoop Captured.body_3 [.adtVal 0 (.tuple [num .i64 n]), .tuple []] 0 Captured.body_3.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.0.0 assign _3 discriminant
  exact_step rfl  -- 3.0 switch_int
  exact_step rfl  -- 3.3.0 storage_live _4
  exact_step (assign_step (use_eval rfl rfl) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 3.3.1 assign _4 use
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.3.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.3.3 storage_dead _4
  exact_step rfl  -- 3.3 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 3.5 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem map_err_err {i k cm} (hCM : validCallerMemory cm = true) (_ : checkValV2 (.enumVal i k) reasonTy = true) :
    Ends (at_ 3 Captured.body_3).entryProg (stateV2 (frameV2 3 0 0 (initLocalsLoop Captured.body_3 [.adtVal 1 (.tuple [.tuple [.enumVal i k]]), .tuple []] 0 Captured.body_3.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.0.0 assign _3 discriminant
  exact_step rfl  -- 3.0 switch_int
  exact_step rfl  -- 3.2.0 storage_live _5
  exact_step (assign_step (use_eval rfl rfl) (by exact fields_ok (by assumption) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.1 assign _5 use
  exact_step rfl  -- 3.2.2 storage_live _6
  exact_step rfl  -- 3.2.3 storage_live _7
  exact_step (assign_step (use_eval rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.4 assign _7 use
  exact_step rfl  -- 3.2.5 storage_live _8
  exact_step (assign_step (struct_eval rfl rfl rfl rfl (by exact fields_ok (fields_ok (by assumption) rfl) rfl)) (by exact fields_ok (fields_ok (by assumption) rfl) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.6 assign _8 aggregate_struct
  exact_step (assign_step (use_eval rfl rfl) (by exact fields_ok (by assumption) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 3.2.7 assign _9 use
  exact_step (call_step (by exact args_ok rfl (args_ok (fields_ok (by assumption) rfl) rfl)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl (fun h => by cases h) rfl rfl rfl rfl rfl)  -- 3.2 call
  exact_step rfl  -- 4.0.0 assign _0 aggregate_adt_enum
  exact_step (ret_step rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 4.0 ret
  exact_step rfl  -- 3.4.0 storage_dead _8
  exact_step rfl  -- 3.4.1 storage_dead _7
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 3.4.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 3.4.3 storage_dead _6
  exact_step rfl  -- 3.4.4 storage_dead _5
  exact_step rfl  -- 3.4 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 3.5 ret

set_option maxHeartbeats 4000000 in
set_option maxRecDepth 4000 in
theorem closure_any {i k cm} (hCM : validCallerMemory cm = true) (_ : checkValV2 (.enumVal i k) reasonTy = true) :
    Ends (at_ 4 Captured.body_4).entryProg (stateV2 (frameV2 4 0 0 (initLocalsLoop Captured.body_4 [.tuple [], .tuple [.enumVal i k]] 0 Captured.body_4.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
  exact_step rfl  -- 4.0.0 assign _0 aggregate_adt_enum
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro  -- 4.0 ret

end Proof

end
