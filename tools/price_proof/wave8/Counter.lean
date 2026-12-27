module
prelude
public import Decisions
public import Anneal.MirWp.Reflection
public import Anneal.MirWp.V2Memory.Refs
public import Init.Data.List.Lemmas

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/- Both zero tests take a shared reference. Prove that its actual caller
allocation decodes, including at nonzero offsets. The widths and layouts
are fixed independently by each contract. -/
private theorem ifNot {α : Type u} {b : Bool} {t f : α} (h : b = false) :
    (if b = true then t else f) = f := by rw [h]; rfl

theorem decoded {bs : List AllocByte} {v : Val}
    (h : decodeValV2 profileV2TargetEndian counterTy bs = .ok (some v)) :
    ∃ x, v = .scalar (counter x) := by
  change (if !Nat.beq bs.length byteCount then Except.error FaultKind.unsupported
    else if Nat.beq byteCount 0 then (match evalConstLit counterTy .zeroSized with
      | .ok v => Except.ok (some v) | .error k => Except.error k)
    else match initBytes? bs with
      | none => Except.ok none
      | some r => match evalConstLit counterTy (.scalar (BitVec.ofNat 128 (decodeUInt .little r))) with
        | .ok v => Except.ok (some v)
        | .error k => Except.error k) = Except.ok (some v) at h
  cases hL : Nat.beq bs.length byteCount with
  | false => rw [hL] at h; cases h
  | true =>
    rw [hL, ifNot (by rfl), ifNot (by rfl)] at h
    cases hI : initBytes? bs with
    | none => rw [hI] at h; cases h
    | some r =>
      rw [hI] at h
      dsimp only at h
      generalize BitVec.ofNat 128 (decodeUInt .little r) = x at h
      change (match (if truncateBits width x != x then Except.error FaultKind.unsupported
          else Except.ok (Val.scalar (counter x))) with
        | .ok v => Except.ok (some v)
        | .error k => Except.error k) = Except.ok (some v) at h
      cases ht : (truncateBits width x != x) with
      | true => rw [ht] at h; cases h
      | false => rw [ifNot ht] at h; cases h; exact ⟨x, rfl⟩

theorem behind_of {m : MemoryState} {p : PtrVal} (hW : p.width = .isize)
    (h : refValidInMem m .shared counterTy (.ptr p) = .ok ()) :
    ∃ aid o n, p = ⟨some aid, o, .isize⟩ ∧
      loadIndirectV2 m counterTy ⟨aid, o.toNat⟩ = .ok (some (.scalar (counter n))) := by
  cases p with | mk pa o w =>
  dsimp only at hW
  subst hW
  unfold refValidInMem at h
  dsimp only at h
  rw [ifNot (by rfl), show layoutOfTyV2 counterTy = some ⟨byteCount, offsetAlign⟩ from rfl] at h
  dsimp only at h
  cases pa with
  | none =>
    dsimp only at h
    rw [show (Nat.beq o.toNat 0 || Nat.blt 0 byteCount) = true from by cases Nat.beq o.toNat 0 <;> rfl] at h
    cases h
  | some aid =>
    dsimp only at h
    cases hF : findAllocation aid m.allocations with
    | none => rw [hF] at h; cases h
    | some a =>
      rw [hF] at h
      dsimp only at h
      cases hC : (!a.live || !isInBounds a o.toNat byteCount || !isAligned a o.toNat offsetAlign) with
      | true => rw [hC] at h; cases h
      | false =>
        rw [hC, ifNot (by rfl), ifNot (by rfl), ifNot (by rfl)] at h
        have hLive : a.live = true := by cases hX : a.live with | true => rfl | false => rw [hX] at hC; cases hC
        have hIn : isInBounds a o.toNat byteCount = true := by
          cases hX : isInBounds a o.toNat byteCount with | true => rfl | false => rw [hLive, hX] at hC; cases hC
        have hAl : isAligned a o.toNat offsetAlign = true := by
          cases hX : isAligned a o.toNat offsetAlign with | true => rfl | false => rw [hLive, hIn, hX] at hC; cases hC
        cases hD : decodeValV2 profileV2TargetEndian counterTy ((a.bytes.drop o.toNat).take byteCount) with
        | error k => rw [hD] at h; cases h
        | ok ov => cases ov with
          | none => rw [hD] at h; cases h
          | some v =>
            have ⟨n, hv⟩ := decoded hD
            refine ⟨aid, o, n, rfl, ?_⟩
            unfold loadIndirectV2
            rw [show layoutOfTyV2 counterTy = some ⟨byteCount, offsetAlign⟩ from rfl]
            dsimp only
            rw [readBytes_ok_of_alloc hF hLive hIn hAl]
            dsimp only
            rw [hD, hv]

theorem inputs {q : Query} (valid : ValidEntryArgsV2 Captured.body_0 q) :
    ∃ aid o k, q.args = [.ptr ⟨some aid, o, .isize⟩] ∧
      loadIndirectV2 (entryMemoryWithCaller q.callerMem) counterTy ⟨aid, o.toNat⟩ = .ok (some (.scalar (counter k))) := by
  have ⟨v, vs, e, hv, hs⟩ := checkArgsMatchV2_cons_iff.mp valid.2.1
  have er := checkArgsMatchV2_nil_iff.mp hs
  have ⟨p, eq, hW⟩ := (checkValV2_ref_sized_iff (reqMut := .shared) (pt := counterTy)).mp hv
  have hR := valid.2.2.1
  rw [e, er, eq] at hR
  change ((match refValidInMem (entryMemoryWithCaller q.callerMem) .shared counterTy (.ptr p) with
    | .ok () => true | .error _ => false) && true) = true at hR
  cases hP : refValidInMem (entryMemoryWithCaller q.callerMem) .shared counterTy (.ptr p) with
  | error k => rw [hP] at hR; cases hR
  | ok _ =>
    have ⟨aid, o, k, ep, load⟩ := behind_of hW hP
    exact ⟨aid, o, k, by rw [e, er, eq, ep], load⟩

theorem readCounter {bl : List MirTy} {l : List LocalSlot} {m : MemoryState} {vt : List VTableDesc}
    {aid : AllocId} {o : UInt64} {x : BitVec 128}
    (load : loadIndirectV2 m counterTy ⟨aid, o.toNat⟩ = .ok (some (.scalar (counter x))))
    (hBl : Trusted.MirSemantics.getElem? bl 1 = some (.ref .shared counterTy))
    (hL : Trusted.MirSemantics.getElem? l 1 = some (.immediate (some (.ptr ⟨some aid, o, .isize⟩)))) :
    evalRvalueV2 bl l m counterTy (.use (.copy ⟨1, [.deref]⟩)) vt = .ok (.scalar (counter x), l, m) := by
  have read : readPlaceV2 bl l m false ⟨1, [.deref]⟩ =
      .ok (counterTy, some (.scalar (counter x)), l, m) := by
    unfold readPlaceV2
    dsimp only
    rw [hBl, hL]
    dsimp only [List.isEmpty]
    rw [ifNot (by rfl), ifNot (by rfl), ifNot (by rfl),
        show layoutOfTyV2 counterTy = some ⟨byteCount, offsetAlign⟩ from rfl]
    dsimp only
    rw [load]
  unfold evalRvalueV2
  dsimp only [evalOperandToSlotV2]
  rw [read]
  rfl

end Proof

end
