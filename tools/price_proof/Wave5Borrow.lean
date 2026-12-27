module
prelude
public import Decisions
public import Anneal.MirWp.V2Memory.Refs
public import Init.Data.List.Lemmas

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/- A shared reference to a one-byte, fieldless enum. The proofs use the real
   caller's allocation and offset, not a freshly constructed sample heap. -/
abbrev state : EnumTy := match Captured.ty_0 with
  | .enum e => e
  | _ => ⟨0, .isize, true, .zeroSized, []⟩

private theorem foundBound {bits : BitVec 128} {base k : Nat} {ds : List Nat}
    (h : findDiscrVariantAux base bits ds = some k) : k < base + ds.length := by
  induction ds generalizing base with
  | nil => cases h
  | cons d ds ih =>
    unfold findDiscrVariantAux at h
    cases eq : (BitVec.ofNat 128 d == bits) with
    | true => rw [eq] at h; cases h; rw [List.length_cons]; omega
    | false =>
      rw [eq] at h
      have hk := ih h
      rw [List.length_cons]
      omega

private theorem ifNot {α : Type u} {b : Bool} {t f : α} (h : b = false) :
    (if b = true then t else f) = f := by rw [h]; rfl

/-- The decoder must have found a discriminant in the captured table. -/
theorem decoded {bs : List AllocByte} {v : Val}
    (h : decodeValV2 profileV2TargetEndian (.enum state) bs = .ok (some v)) :
    ∃ k, k < state.discriminants.length ∧ v = .enumVal state k := by
  change (if !Nat.beq bs.length 1 then Except.error FaultKind.unsupported
    else if Nat.beq 1 0 then (match evalConstLit (.enum state) .zeroSized with
      | .ok v => Except.ok (some v) | .error k => Except.error k)
    else match initBytes? bs with
      | none => Except.ok none
      | some r => match evalConstLit (.enum state) (.scalar (BitVec.ofNat 128 (decodeUInt .little r))) with
        | .ok v => Except.ok (some v)
        | .error k => Except.error k) = Except.ok (some v) at h
  cases hL : Nat.beq bs.length 1 with
  | false => rw [hL] at h; cases h
  | true =>
    rw [hL, ifNot (by rfl), ifNot (by rfl)] at h
    cases hI : initBytes? bs with
    | none => rw [hI] at h; cases h
    | some r =>
      rw [hI] at h
      dsimp only at h
      generalize BitVec.ofNat 128 (decodeUInt .little r) = x at h
      change (match (if !enumAdmitted state || truncateBits .i8 x != x then Except.error FaultKind.unsupported
        else match findDiscrVariant? (tagBitsToDiscrBits .i8 false .isize x) state.discriminants with
          | some k => Except.ok (Val.enumVal state k)
          | none => Except.error FaultKind.undefined) with
        | .ok v => Except.ok (some v)
        | .error k => Except.error k) = Except.ok (some v) at h
      cases ok : (!enumAdmitted state || truncateBits .i8 x != x) with
      | true => rw [ok] at h; cases h
      | false =>
        rw [ifNot ok] at h
        cases eq : findDiscrVariant? (tagBitsToDiscrBits .i8 false .isize x) state.discriminants with
        | none => rw [eq] at h; cases h
        | some k =>
          rw [eq] at h
          cases h
          have bound := foundBound (base := 0) (bits := tagBitsToDiscrBits .i8 false .isize x)
            (ds := state.discriminants) eq
          rw [Nat.zero_add] at bound
          exact ⟨k, bound, rfl⟩

theorem behind_of {m : MemoryState} {p : PtrVal} (hW : p.width = .isize)
    (h : refValidInMem m .shared (.enum state) (.ptr p) = .ok ()) :
    ∃ aid o n, p = ⟨some aid, o, .isize⟩ ∧ n < state.discriminants.length ∧
      loadIndirectV2 m (.enum state) ⟨aid, o.toNat⟩ = .ok (some (.enumVal state n)) := by
  cases p with | mk pa o w =>
  dsimp only at hW
  subst hW
  unfold refValidInMem at h
  dsimp only at h
  rw [ifNot (by rfl), show layoutOfTyV2 (.enum state) = some ⟨1, 0⟩ from rfl] at h
  dsimp only at h
  cases pa with
  | none =>
    dsimp only at h
    rw [show (Nat.beq o.toNat 0 || Nat.blt 0 1) = true from by cases Nat.beq o.toNat 0 <;> rfl] at h
    cases h
  | some aid =>
    dsimp only at h
    cases hF : findAllocation aid m.allocations with
    | none => rw [hF] at h; cases h
    | some a =>
      rw [hF] at h
      dsimp only at h
      cases hC : (!a.live || !isInBounds a o.toNat 1 || !isAligned a o.toNat 0) with
      | true => rw [hC] at h; cases h
      | false =>
        rw [hC, ifNot (by rfl), ifNot (by rfl), ifNot (by rfl)] at h
        have hLive : a.live = true := by cases hX : a.live with | true => rfl | false => rw [hX] at hC; cases hC
        have hIn : isInBounds a o.toNat 1 = true := by
          cases hX : isInBounds a o.toNat 1 with | true => rfl | false => rw [hLive, hX] at hC; cases hC
        have hAl : isAligned a o.toNat 0 = true := by
          cases hX : isAligned a o.toNat 0 with | true => rfl | false => rw [hLive, hIn, hX] at hC; cases hC
        cases hD : decodeValV2 profileV2TargetEndian (.enum state) ((a.bytes.drop o.toNat).take 1) with
        | error k => rw [hD] at h; cases h
        | ok ov => cases ov with
          | none => rw [hD] at h; cases h
          | some v =>
            have ⟨n, hn, hv⟩ := decoded hD
            refine ⟨aid, o, n, rfl, hn, ?_⟩
            unfold loadIndirectV2
            rw [show layoutOfTyV2 (.enum state) = some ⟨1, 0⟩ from rfl]
            dsimp only
            rw [readBytes_ok_of_alloc hF hLive hIn hAl]
            dsimp only
            rw [hD, hv]

theorem inputs {q : Query} (valid : ValidEntryArgsV2 Captured.body_0 q) :
    ∃ aid o k, q.args = [.ptr ⟨some aid, o, .isize⟩] ∧ k < state.discriminants.length ∧
      loadIndirectV2 (entryMemoryWithCaller q.callerMem) (.enum state) ⟨aid, o.toNat⟩ = .ok (some (.enumVal state k)) := by
  have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp valid.2.1
  have er := checkArgsMatchV2_nil_iff.mp hs
  have ⟨p, eq, hW⟩ := (checkValV2_ref_sized_iff (reqMut := .shared) (pt := .enum state)).mp hv
  have hR := valid.2.2.1
  rw [e, er, eq] at hR
  change ((match refValidInMem (entryMemoryWithCaller q.callerMem) .shared (.enum state) (.ptr p) with
    | .ok () => true | .error _ => false) && true) = true at hR
  cases hP : refValidInMem (entryMemoryWithCaller q.callerMem) .shared (.enum state) (.ptr p) with
  | error k => rw [hP] at hR; cases hR
  | ok _ =>
    have ⟨aid, o, k, ep, hk, load⟩ := behind_of hW hP
    exact ⟨aid, o, k, by rw [e, er, eq, ep], hk, load⟩

/-- The MIR reads the discriminant through the borrow, leaving memory unchanged. -/
theorem discr {bl : List MirTy} {l : List LocalSlot} {m : MemoryState} {vt : List VTableDesc}
    {aid : AllocId} {o : UInt64} {k : Nat} {d : Val}
    (load : loadIndirectV2 m (.enum state) ⟨aid, o.toNat⟩ = .ok (some (.enumVal state k)))
    (hBl : Trusted.MirSemantics.getElem? bl 1 = some (.ref .shared (.enum state)))
    (hL : Trusted.MirSemantics.getElem? l 1 = some (.immediate (some (.ptr ⟨some aid, o, .isize⟩))))
    (tag : evalDiscriminantOfVal state (some (.enumVal state k)) l m = .ok (d, l, m)) :
    evalRvalueV2 bl l m (.int .isize true) (.discriminant ⟨1, [.deref]⟩) vt = .ok (d, l, m) := by
  have read : readPlaceV2 bl l m false ⟨1, [.deref]⟩ =
      .ok (.enum state, some (.enumVal state k), l, m) := by
    unfold readPlaceV2
    dsimp only
    rw [hBl, hL]
    dsimp only [List.isEmpty]
    rw [ifNot (by rfl), ifNot (by rfl), ifNot (by rfl), show layoutOfTyV2 (.enum state) = some ⟨1, 0⟩ from rfl]
    dsimp only
    rw [load]
  unfold evalRvalueV2
  dsimp only [List.isEmpty]
  rw [if_pos (by rfl), read]
  exact tag

macro "readTag " valid:term ", " load:term ", " hCM:term : tactic => `(tactic| (
    refine start $valid ?_
    refine execOutcomeStateV2_step rfl ?_
    refine execOutcomeStateV2_step (evalStepV2_assign_local rfl rfl rfl rfl
      (discr $load rfl rfl rfl) (writePlaceDestV2_immediate_ok rfl rfl rfl) rfl) ?_
    repeat refine execOutcomeStateV2_step rfl ?_
    exact execOutcomeStateV2_done (evalStepV2_return_entry_ok $hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl))

end Proof

end
