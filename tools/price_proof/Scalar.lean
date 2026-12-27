module
prelude
public import Anneal.MirWp
public import Init.Data.BitVec.Lemmas
public import Init.Omega
public import Captured
public import Spec

@[expose] public section

/-! Plain scalar matches: Profile v1 has no caller allocations. -/
namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp

noncomputable abbrev program := entryProgForBody Captured.program 0

theorem admitted : BodyStaticAdmitted Captured.program Captured.body_0 = true := by
  unfold BodyStaticAdmitted; decide

theorem single {args : List Val} {ty : MirTy} (h : checkArgsMatch args [ty] = true) :
    ∃ v, args = [v] ∧ checkVal v ty = true := by
  have ⟨v, vs, e, hv, hvs⟩ := checkArgsMatch_cons_iff.mp h
  exact ⟨v, by rw [e, checkArgsMatch_nil_iff.mp hvs], hv⟩

/-- Executing to a specific result proves existence, uniqueness and termination, not just partial correctness. -/
theorem exactly {args : List Val} {out : TerminalOut} {fuel : Nat}
    (h : execProg program fuel { args := args } (fun o => o = out)) :
    SatisfiesPost program { args := args } (fun o => o = out) ∧ ¬ Diverges program { args := args } ∧
      Behavior program { args := args } out := by
  have ⟨_, beh, ends, post⟩ := spec_and_behavior_of_wp_eq (wpProg_of_execProg h)
  exact ⟨post _ rfl, ends, beh⟩

end Proof

end
