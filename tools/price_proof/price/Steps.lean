module
prelude
public import Lemmas
public import Expected
public import Captured
public import Rounding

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

abbrev call (d q u v : Nat) (cm : CallerMemory) : Query :=
  { args := [num .i64 d, num .i64 q, num .i64 u, num .i64 v], callerMem := cm }

noncomputable def entry (d q u v : Nat) (cm : CallerMemory) : State :=
  stateV2 (frameV2 0 0 0 (initLocalsLoop Captured.body_0 (call d q u v cm).args 0 Captured.body_0.locals))
    cm (entryMemoryWithCaller cm)

set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem walk_zero_d {d q u v : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : d < intWidthModulus .i64) (_ : q < intWidthModulus .i64) (_ : u < intWidthModulus .i64) (_ : v < intWidthModulus .i64)
    (h0 : evalBinOp .eq (num .i64 d) (num .i64 0) = .ok (.bool true)) :
    Ends ctx.entryProg (entry d q u v cm) (fun out => out = .returned ⟨answerVal errors .zeroInput, cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _5
  exact_step rfl  -- 0.1 storage_live _6
  exact_step rfl  -- 0.2 storage_live _7
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _6 binary
  exact_step rfl  -- 0 switch_int
  exact_step rfl  -- 1.0 storage_dead _7
  exact_step rfl  -- 1 goto
  exact_step rfl  -- 8.0 storage_live _15
  exact_step rfl  -- 8.1 assign _15 aggregate_adt_enum
  exact_step rfl  -- 8.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 8.3 storage_dead _15
  exact_step rfl  -- 8.4 storage_dead _12
  exact_step rfl  -- 8.5 storage_dead _10
  exact_step rfl  -- 8.6 storage_dead _8
  exact_step rfl  -- 8.7 storage_dead _6
  exact_step rfl  -- 8.8 storage_dead _5
  exact_step rfl  -- 8 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 21 ret

set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem walk_zero_q {d q u v : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : d < intWidthModulus .i64) (_ : q < intWidthModulus .i64) (_ : u < intWidthModulus .i64) (_ : v < intWidthModulus .i64)
    (h0 : evalBinOp .eq (num .i64 d) (num .i64 0) = .ok (.bool false))
    (h1 : evalBinOp .eq (num .i64 q) (num .i64 0) = .ok (.bool true)) :
    Ends ctx.entryProg (entry d q u v cm) (fun out => out = .returned ⟨answerVal errors .zeroInput, cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _5
  exact_step rfl  -- 0.1 storage_live _6
  exact_step rfl  -- 0.2 storage_live _7
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _6 binary
  exact_step rfl  -- 0 switch_int
  exact_step rfl  -- 2.0 storage_dead _7
  exact_step rfl  -- 2.1 storage_live _8
  exact_step rfl  -- 2.2 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.3 assign _9 use
  exact_step (assign_step (bin_eval .eq rfl rfl h1) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.4 assign _8 binary
  exact_step rfl  -- 2 switch_int
  exact_step rfl  -- 3.0 storage_dead _9
  exact_step rfl  -- 3 goto
  exact_step rfl  -- 8.0 storage_live _15
  exact_step rfl  -- 8.1 assign _15 aggregate_adt_enum
  exact_step rfl  -- 8.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 8.3 storage_dead _15
  exact_step rfl  -- 8.4 storage_dead _12
  exact_step rfl  -- 8.5 storage_dead _10
  exact_step rfl  -- 8.6 storage_dead _8
  exact_step rfl  -- 8.7 storage_dead _6
  exact_step rfl  -- 8.8 storage_dead _5
  exact_step rfl  -- 8 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 21 ret

set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem walk_zero_u {d q u v : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : d < intWidthModulus .i64) (_ : q < intWidthModulus .i64) (_ : u < intWidthModulus .i64) (_ : v < intWidthModulus .i64)
    (h0 : evalBinOp .eq (num .i64 d) (num .i64 0) = .ok (.bool false))
    (h1 : evalBinOp .eq (num .i64 q) (num .i64 0) = .ok (.bool false))
    (h2 : evalBinOp .eq (num .i64 u) (num .i64 0) = .ok (.bool true)) :
    Ends ctx.entryProg (entry d q u v cm) (fun out => out = .returned ⟨answerVal errors .zeroInput, cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _5
  exact_step rfl  -- 0.1 storage_live _6
  exact_step rfl  -- 0.2 storage_live _7
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _6 binary
  exact_step rfl  -- 0 switch_int
  exact_step rfl  -- 2.0 storage_dead _7
  exact_step rfl  -- 2.1 storage_live _8
  exact_step rfl  -- 2.2 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.3 assign _9 use
  exact_step (assign_step (bin_eval .eq rfl rfl h1) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.4 assign _8 binary
  exact_step rfl  -- 2 switch_int
  exact_step rfl  -- 4.0 storage_dead _9
  exact_step rfl  -- 4.1 storage_live _10
  exact_step rfl  -- 4.2 storage_live _11
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 4.3 assign _11 use
  exact_step (assign_step (bin_eval .eq rfl rfl h2) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 4.4 assign _10 binary
  exact_step rfl  -- 4 switch_int
  exact_step rfl  -- 5.0 storage_dead _11
  exact_step rfl  -- 5 goto
  exact_step rfl  -- 8.0 storage_live _15
  exact_step rfl  -- 8.1 assign _15 aggregate_adt_enum
  exact_step rfl  -- 8.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 8.3 storage_dead _15
  exact_step rfl  -- 8.4 storage_dead _12
  exact_step rfl  -- 8.5 storage_dead _10
  exact_step rfl  -- 8.6 storage_dead _8
  exact_step rfl  -- 8.7 storage_dead _6
  exact_step rfl  -- 8.8 storage_dead _5
  exact_step rfl  -- 8 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 21 ret

set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem walk_zero_v {d q u v : Nat} {cm : CallerMemory} (hCM : validCallerMemory cm = true)
    (_ : d < intWidthModulus .i64) (_ : q < intWidthModulus .i64) (_ : u < intWidthModulus .i64) (_ : v < intWidthModulus .i64)
    (h0 : evalBinOp .eq (num .i64 d) (num .i64 0) = .ok (.bool false))
    (h1 : evalBinOp .eq (num .i64 q) (num .i64 0) = .ok (.bool false))
    (h2 : evalBinOp .eq (num .i64 u) (num .i64 0) = .ok (.bool false))
    (h3 : evalBinOp .eq (num .i64 v) (num .i64 0) = .ok (.bool true)) :
    Ends ctx.entryProg (entry d q u v cm) (fun out => out = .returned ⟨answerVal errors .zeroInput, cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _5
  exact_step rfl  -- 0.1 storage_live _6
  exact_step rfl  -- 0.2 storage_live _7
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _6 binary
  exact_step rfl  -- 0 switch_int
  exact_step rfl  -- 2.0 storage_dead _7
  exact_step rfl  -- 2.1 storage_live _8
  exact_step rfl  -- 2.2 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.3 assign _9 use
  exact_step (assign_step (bin_eval .eq rfl rfl h1) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.4 assign _8 binary
  exact_step rfl  -- 2 switch_int
  exact_step rfl  -- 4.0 storage_dead _9
  exact_step rfl  -- 4.1 storage_live _10
  exact_step rfl  -- 4.2 storage_live _11
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 4.3 assign _11 use
  exact_step (assign_step (bin_eval .eq rfl rfl h2) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 4.4 assign _10 binary
  exact_step rfl  -- 4 switch_int
  exact_step rfl  -- 6.0 storage_dead _11
  exact_step rfl  -- 6.1 storage_live _12
  exact_step rfl  -- 6.2 storage_live _13
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 6.3 assign _13 use
  exact_step (assign_step (bin_eval .eq rfl rfl h3) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 6.4 assign _12 binary
  exact_step rfl  -- 6 switch_int
  exact_step rfl  -- 7.0 storage_dead _13
  exact_step rfl  -- 7 goto
  exact_step rfl  -- 8.0 storage_live _15
  exact_step rfl  -- 8.1 assign _15 aggregate_adt_enum
  exact_step rfl  -- 8.2 assign _0 aggregate_adt_enum
  exact_step rfl  -- 8.3 storage_dead _15
  exact_step rfl  -- 8.4 storage_dead _12
  exact_step rfl  -- 8.5 storage_dead _10
  exact_step rfl  -- 8.6 storage_dead _8
  exact_step rfl  -- 8.7 storage_dead _6
  exact_step rfl  -- 8.8 storage_dead _5
  exact_step rfl  -- 8 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 21 ret

set_option maxHeartbeats 1000000 in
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
    Ends ctx.entryProg (entry d q u v cm) (fun out => out = .returned ⟨answerVal errors .overflow, cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _5
  exact_step rfl  -- 0.1 storage_live _6
  exact_step rfl  -- 0.2 storage_live _7
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _6 binary
  exact_step rfl  -- 0 switch_int
  exact_step rfl  -- 2.0 storage_dead _7
  exact_step rfl  -- 2.1 storage_live _8
  exact_step rfl  -- 2.2 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.3 assign _9 use
  exact_step (assign_step (bin_eval .eq rfl rfl h1) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.4 assign _8 binary
  exact_step rfl  -- 2 switch_int
  exact_step rfl  -- 4.0 storage_dead _9
  exact_step rfl  -- 4.1 storage_live _10
  exact_step rfl  -- 4.2 storage_live _11
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 4.3 assign _11 use
  exact_step (assign_step (bin_eval .eq rfl rfl h2) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 4.4 assign _10 binary
  exact_step rfl  -- 4 switch_int
  exact_step rfl  -- 6.0 storage_dead _11
  exact_step rfl  -- 6.1 storage_live _12
  exact_step rfl  -- 6.2 storage_live _13
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 6.3 assign _13 use
  exact_step (assign_step (bin_eval .eq rfl rfl h3) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 6.4 assign _12 binary
  exact_step rfl  -- 6 switch_int
  exact_step rfl  -- 9.0 storage_dead _13
  exact_step rfl  -- 9.1 assign _5 use
  exact_step rfl  -- 9.2 storage_dead _12
  exact_step rfl  -- 9.3 storage_dead _10
  exact_step rfl  -- 9.4 storage_dead _8
  exact_step rfl  -- 9.5 storage_dead _6
  exact_step rfl  -- 9.6 storage_dead _5
  exact_step rfl  -- 9.7 storage_live _16
  exact_step rfl  -- 9.8 storage_live _17
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 9.9 assign _17 use
  exact_step rfl  -- 9.10 storage_live _18
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 9.11 assign _18 use
  exact_step (core_step (divCeil_call (w := .i64) (by assumption) (by assumption) (by assumption) (by assumption) rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 9 core_call num_div_ceil
  exact_step rfl  -- 10.0 storage_dead _18
  exact_step rfl  -- 10.1 storage_dead _17
  exact_step rfl  -- 10.2 storage_live _22
  exact_step rfl  -- 10.3 storage_live _23
  exact_step rfl  -- 10.4 storage_live _24
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 10.5 assign _24 use
  exact_step (assign_step (cast_eval (by assumption) (by assumption) rfl rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 10.6 assign _23 cast
  exact_step rfl  -- 10.7 storage_dead _24
  exact_step rfl  -- 10.8 storage_live _25
  exact_step rfl  -- 10.9 storage_live _26
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 10.10 assign _26 use
  exact_step (assign_step (cast_eval (by assumption) (by assumption) rfl rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 10.11 assign _25 cast
  exact_step rfl  -- 10.12 storage_dead _26
  exact_step (core_step (mul_call (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 10 core_call num_checked_mul
  exact_step rfl  -- 11.0 storage_dead _25
  exact_step rfl  -- 11.1 storage_dead _23
  exact_step rfl  -- 11.2 place_mention _22
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 11.3 assign _27 discriminant
  exact_step rfl  -- 11 switch_int
  exact_step rfl  -- 12.0 storage_live _21
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 12.1 assign _21 use
  exact_step rfl  -- 12.2 storage_dead _22
  exact_step rfl  -- 12.3 storage_live _28
  exact_step rfl  -- 12.4 storage_live _29
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 12.5 assign _29 use
  exact_step rfl  -- 12.6 storage_live _30
  exact_step rfl  -- 12.7 storage_live _31
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 12.8 assign _31 use
  exact_step (assign_step (cast_eval (by assumption) (by assumption) rfl rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 12.9 assign _30 cast
  exact_step rfl  -- 12.10 storage_dead _31
  exact_step (core_step (divCeil_call (w := .i128) (by assumption) (by assumption) (by assumption) (by assumption) rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 12 core_call num_div_ceil
  exact_step rfl  -- 14.0 storage_dead _30
  exact_step rfl  -- 14.1 storage_dead _29
  exact_step rfl  -- 14.2 storage_live _32
  exact_step rfl  -- 14.3 storage_live _33
  exact_step rfl  -- 14.4 storage_live _34
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 14.5 assign _34 use
  exact_step rfl  -- 14.6 storage_live _35
  exact_step rfl  -- 14.7 assign _35 cast
  exact_step (assign_step (bin_eval .gt rfl rfl h4) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 14.8 assign _33 binary
  exact_step rfl  -- 14 switch_int
  exact_step rfl  -- 15.0 storage_dead _35
  exact_step rfl  -- 15.1 storage_dead _34
  exact_step rfl  -- 15.2 storage_live _37
  exact_step rfl  -- 15.3 assign _37 aggregate_adt_enum
  exact_step rfl  -- 15.4 assign _0 aggregate_adt_enum
  exact_step rfl  -- 15.5 storage_dead _37
  exact_step rfl  -- 15.6 storage_dead _33
  exact_step rfl  -- 15.7 storage_dead _32
  exact_step rfl  -- 15 goto
  exact_step rfl  -- 19.0 storage_dead _28
  exact_step rfl  -- 19.1 storage_dead _21
  exact_step rfl  -- 19 goto
  exact_step rfl  -- 20.0 storage_dead _16
  exact_step rfl  -- 20 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 21 ret

set_option maxHeartbeats 1000000 in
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
    Ends ctx.entryProg (entry d q u v cm) (fun out => out = .returned ⟨answerVal errors (.ok (price d q u v)), cm⟩) := by
  exact_step rfl  -- 0.0 storage_live _5
  exact_step rfl  -- 0.1 storage_live _6
  exact_step rfl  -- 0.2 storage_live _7
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.3 assign _7 use
  exact_step (assign_step (bin_eval .eq rfl rfl h0) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 0.4 assign _6 binary
  exact_step rfl  -- 0 switch_int
  exact_step rfl  -- 2.0 storage_dead _7
  exact_step rfl  -- 2.1 storage_live _8
  exact_step rfl  -- 2.2 storage_live _9
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.3 assign _9 use
  exact_step (assign_step (bin_eval .eq rfl rfl h1) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 2.4 assign _8 binary
  exact_step rfl  -- 2 switch_int
  exact_step rfl  -- 4.0 storage_dead _9
  exact_step rfl  -- 4.1 storage_live _10
  exact_step rfl  -- 4.2 storage_live _11
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 4.3 assign _11 use
  exact_step (assign_step (bin_eval .eq rfl rfl h2) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 4.4 assign _10 binary
  exact_step rfl  -- 4 switch_int
  exact_step rfl  -- 6.0 storage_dead _11
  exact_step rfl  -- 6.1 storage_live _12
  exact_step rfl  -- 6.2 storage_live _13
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 6.3 assign _13 use
  exact_step (assign_step (bin_eval .eq rfl rfl h3) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 6.4 assign _12 binary
  exact_step rfl  -- 6 switch_int
  exact_step rfl  -- 9.0 storage_dead _13
  exact_step rfl  -- 9.1 assign _5 use
  exact_step rfl  -- 9.2 storage_dead _12
  exact_step rfl  -- 9.3 storage_dead _10
  exact_step rfl  -- 9.4 storage_dead _8
  exact_step rfl  -- 9.5 storage_dead _6
  exact_step rfl  -- 9.6 storage_dead _5
  exact_step rfl  -- 9.7 storage_live _16
  exact_step rfl  -- 9.8 storage_live _17
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 9.9 assign _17 use
  exact_step rfl  -- 9.10 storage_live _18
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 9.11 assign _18 use
  exact_step (core_step (divCeil_call (w := .i64) (by assumption) (by assumption) (by assumption) (by assumption) rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 9 core_call num_div_ceil
  exact_step rfl  -- 10.0 storage_dead _18
  exact_step rfl  -- 10.1 storage_dead _17
  exact_step rfl  -- 10.2 storage_live _22
  exact_step rfl  -- 10.3 storage_live _23
  exact_step rfl  -- 10.4 storage_live _24
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 10.5 assign _24 use
  exact_step (assign_step (cast_eval (by assumption) (by assumption) rfl rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 10.6 assign _23 cast
  exact_step rfl  -- 10.7 storage_dead _24
  exact_step rfl  -- 10.8 storage_live _25
  exact_step rfl  -- 10.9 storage_live _26
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 10.10 assign _26 use
  exact_step (assign_step (cast_eval (by assumption) (by assumption) rfl rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 10.11 assign _25 cast
  exact_step rfl  -- 10.12 storage_dead _26
  exact_step (core_step (mul_call (by assumption) (by assumption)) (by exact num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 10 core_call num_checked_mul
  exact_step rfl  -- 11.0 storage_dead _25
  exact_step rfl  -- 11.1 storage_dead _23
  exact_step rfl  -- 11.2 place_mention _22
  exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩) (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 11.3 assign _27 discriminant
  exact_step rfl  -- 11 switch_int
  exact_step rfl  -- 12.0 storage_live _21
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 12.1 assign _21 use
  exact_step rfl  -- 12.2 storage_dead _22
  exact_step rfl  -- 12.3 storage_live _28
  exact_step rfl  -- 12.4 storage_live _29
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 12.5 assign _29 use
  exact_step rfl  -- 12.6 storage_live _30
  exact_step rfl  -- 12.7 storage_live _31
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 12.8 assign _31 use
  exact_step (assign_step (cast_eval (by assumption) (by assumption) rfl rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 12.9 assign _30 cast
  exact_step rfl  -- 12.10 storage_dead _31
  exact_step (core_step (divCeil_call (w := .i128) (by assumption) (by assumption) (by assumption) (by assumption) rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl)  -- 12 core_call num_div_ceil
  exact_step rfl  -- 14.0 storage_dead _30
  exact_step rfl  -- 14.1 storage_dead _29
  exact_step rfl  -- 14.2 storage_live _32
  exact_step rfl  -- 14.3 storage_live _33
  exact_step rfl  -- 14.4 storage_live _34
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 14.5 assign _34 use
  exact_step rfl  -- 14.6 storage_live _35
  exact_step rfl  -- 14.7 assign _35 cast
  exact_step (assign_step (bin_eval .gt rfl rfl h4) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 14.8 assign _33 binary
  exact_step rfl  -- 14 switch_int
  exact_step rfl  -- 16.0 storage_dead _35
  exact_step rfl  -- 16.1 storage_dead _34
  exact_step rfl  -- 16.2 assign _32 use
  exact_step rfl  -- 16.3 storage_dead _33
  exact_step rfl  -- 16.4 storage_dead _32
  exact_step rfl  -- 16.5 storage_live _38
  exact_step rfl  -- 16.6 storage_live _39
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 16.7 assign _39 use
  exact_step (assign_step (cast_eval (by assumption) (by assumption) rfl rfl) (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl)  -- 16.8 assign _38 cast
  exact_step rfl  -- 16.9 storage_dead _39
  exact_step rfl  -- 16.10 storage_live _40
  exact_step rfl  -- 16.11 storage_live _41
  exact_step rfl  -- 16.12 storage_live _42
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 16.13 assign _42 use
  exact_step (assign_step (bin_eval .eq rfl rfl h5) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 16.14 assign _41 binary
  exact_step rfl  -- 16 switch_int
  exact_step rfl  -- 18.0 storage_dead _42
  exact_step rfl  -- 18.1 assign _40 use
  exact_step rfl  -- 18.2 storage_dead _41
  exact_step rfl  -- 18.3 storage_dead _40
  exact_step rfl  -- 18.4 storage_live _45
  exact_step (use_step rfl (num_ok (by assumption)) rfl rfl rfl rfl rfl rfl rfl rfl)  -- 18.5 assign _45 use
  exact_step (assign_step (variant_eval rfl rfl rfl rfl rfl rfl rfl (by exact fields_ok (num_ok (by assumption)) rfl)) (by exact fields_ok (num_ok (by assumption)) rfl) rfl rfl rfl rfl rfl rfl rfl)  -- 18.6 assign _0 aggregate_adt_enum
  exact_step rfl  -- 18.7 storage_dead _45
  exact_step rfl  -- 18.8 storage_dead _38
  exact_step rfl  -- 18.9 storage_dead _28
  exact_step rfl  -- 18.10 storage_dead _21
  exact_step rfl  -- 18.11 storage_dead _16
  exact_step rfl  -- 18 goto
  exact Ends.done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl  -- 21 ret

end Proof

end
