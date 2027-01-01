module
prelude
import Steps
public import Expected

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

theorem admitted_0 : BodyStaticAdmittedV2 Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmittedV2
  decide

theorem admitted_1 : BodyStaticAdmittedV2 Captured.program Captured.body_1 = true := by
  unfold BodyStaticAdmittedV2
  decide

theorem answered {f a c : Nat} {cm : CallerMemory} (hf : f < intWidthModulus .i32)
    (ha : a < intWidthModulus .i64) (hc : c < intWidthModulus .i64) (hCM : validCallerMemory cm = true) :
    ∃ k, execProgV2 (at_ 0 Captured.body_0).entryProg k
      { args := [num .i32 f, num .i64 a, num .i64 c], callerMem := cm }
      (fun out => out = .returned ⟨num .i64 (delay f a c), cm⟩) :=
  ran rfl admitted_0
    ⟨hCM, args_ok (num_ok hf) (args_ok (num_ok ha) (args_ok (num_ok hc) rfl)), rfl, rfl, rfl⟩
    rfl (walk hCM hf ha hc)

theorem retry_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_0 q) :
    WellFormedV2 (at_ 0 Captured.body_0).entryProg q := by
  have ⟨x, y, z, e, hx, hy, hz⟩ := three_args hV.2.1
  have ⟨f, hf, e₁⟩ := num_in hx
  have ⟨a, ha, e₂⟩ := num_in hy
  have ⟨c, hc, e₃⟩ := num_in hz
  have hCM := hV.1
  cases q with
  | mk args cm =>
    subst e₁ e₂ e₃
    dsimp only at e
    subst e
    exact sound (answered hf ha hc hCM)

/-- The captured library body is safe even for callers outside retry_after. -/
theorem unwrap_sound {q : Query} (hV : ValidEntryArgsV2 Captured.body_1 q) :
    WellFormedV2 (at_ 1 Captured.body_1).entryProg q := by
  have ⟨x, y, e, hx, hy⟩ := two_args hV.2.1
  have ⟨b, hb, ey⟩ := num_in hy
  subst ey
  refine sound (ran (post := fun _ => True) rfl admitted_1 hV rfl ?_)
  rw [e]
  cases option_of hx with
  | inl h =>
    subst h
    refine Ends.step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 0⟩)
      (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    refine Ends.step (assign_step (use_eval rfl rfl) (by exact num_ok hb) rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    exact Ends.done (evalStepV2_return_entry_ok hV.1 rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro
  | inr h =>
    have ⟨z, ez, hz⟩ := h
    have ⟨a, ha, ea⟩ := num_in hz
    subst ez ea
    refine Ends.step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 1⟩)
      (by rfl) (by rfl) rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    refine Ends.step (assign_step (use_eval rfl rfl) (by exact num_ok ha) rfl rfl rfl rfl rfl rfl rfl) ?_
    refine Ends.step rfl ?_
    exact Ends.done (evalStepV2_return_entry_ok hV.1 rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) True.intro

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ⟨Captured.body_0, rfl, rfl, ?_⟩⟩
  · intro id body found
    match id with
    | 0 => cases found; exact ⟨rfl, admitted_0, fun q hV _ => retry_sound hV⟩
    | 1 => cases found; exact ⟨rfl, admitted_1, fun q hV _ => unwrap_sound hV⟩
    | n + 2 => cases found
  · intro f a c cm hf ha hc hCM
    exact exactly (answered hf ha hc hCM)

end Proof
