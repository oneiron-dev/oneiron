module
prelude
public import Decisions
public import Lemmas

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev state : EnumTy := match Captured.ty_1 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

macro "takeField " h:term:max : tactic => `(tactic| (
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step (use_step rfl (num_ok (w := .isize) $h) rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  refine execOutcomeStateV2_step rfl ?_
  exact execOutcomeStateV2_done (evalStepV2_return_entry_ok (by assumption) rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl))

set_option maxHeartbeats 4000000 in
theorem answered (k a b c d e : Nat) (cm : CallerMemory) (hk : k < 5)
    (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) (hc : c < 2 ^ 64) (hd : d < 2 ^ 64) (he : e < 2 ^ 64)
    (hCM : validCallerMemory cm = true) :
    execProgV2 ctx.entryProg 6 { args := [counts a b c d e, .enumVal state k], callerMem := cm }
      (fun o => o = .returned ⟨num .isize (amount k a b c d e), cm⟩) := by
  have h : checkValV2 (counts a b c d e) Captured.ty_0 = true :=
    checkValV2_struct_iff.mpr ⟨_, rfl, fields_ok (num_ok ha) (fields_ok (num_ok hb)
      (fields_ok (num_ok hc) (fields_ok (num_ok hd) (fields_ok (num_ok he) rfl))))⟩
  have tag : checkValV2 (.enumVal state k) (.enum state) = true := by
    change checkVal (.enumVal state k) (.enum state) = true
    exact checkVal_enum_iff.mpr ⟨rfl, ⟨k, hk⟩, rfl⟩
  refine start ⟨hCM, checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, h,
    checkArgsMatchV2_cons_iff.mpr ⟨_, _, rfl, tag, rfl⟩⟩, rfl, rfl, rfl⟩ ?_
  match k with
  | 0 => takeField ha
  | 1 => takeField hb
  | 2 => takeField hc
  | 3 => takeField hd
  | 4 => takeField he
  | j + 5 => omega

end Proof

end
