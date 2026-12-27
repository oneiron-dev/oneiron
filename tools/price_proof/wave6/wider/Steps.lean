module
prelude
public import Decisions
public import Lemmas

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev changeTy := Captured.ty_0
noncomputable abbrev dec := decodeValV2 profileV2TargetEndian
noncomputable abbrev fields (ts : List MirTy) (bs : List AllocByte) (os : List Nat) :=
  decodeStructFieldsV2 profileV2TargetEndian bs os ts

private theorem size_bound {id : AllocId} {a : Allocation} {seen : List AllocId} {xs : List Allocation}
    (h : allocIdsValid seen xs = true) (hf : findAllocation id xs = some a) : a.bytes.length < 2 ^ 63 := by
  induction xs generalizing seen with
  | nil => cases hf
  | cons x xs ih =>
    change ((!Nat.beq x.allocId 0 && natNotElem x.allocId seen && Nat.blt x.bytes.length isizeMaxBytes &&
      Nat.ble x.alignLog2 29) && allocIdsValid (x.allocId :: seen) xs) = true at h
    have ⟨head, tail⟩ := Bool.and_eq_true_iff.mp h
    change (if Nat.beq x.allocId id then some x else findAllocation id xs) = some a at hf
    cases ht : Nat.beq x.allocId id with
    | true =>
      rw [ht] at hf
      cases hf
      exact Nat.blt_eq.mp (Bool.and_eq_true_iff.mp (Bool.and_eq_true_iff.mp head).1).2
    | false => rw [ht] at hf; exact ih tail hf

private theorem bit {bs : List AllocByte} {v : Val} (h : dec .bool bs = .ok (some v)) :
    ∃ b, v = .bool b := by
  change (if !Nat.beq bs.length 1 then Except.error FaultKind.unsupported else
    match initBytes? bs with
    | none => Except.ok none
    | some raw => match evalConstLit .bool (.scalar (BitVec.ofNat 128 (decodeUInt .little raw))) with
      | .ok v => Except.ok (some v) | .error k => Except.error k) = Except.ok (some v) at h
  cases he : Nat.beq bs.length 1 with
  | false => rw [he] at h; cases h
  | true =>
    rw [he, ite_false' (by rfl)] at h
    cases hi : initBytes? bs with
    | none => rw [hi] at h; cases h
    | some raw =>
      rw [hi] at h
      dsimp only at h
      cases hv : evalConstLit .bool (.scalar (BitVec.ofNat 128 (decodeUInt .little raw))) with
      | error k => rw [hv] at h; cases h
      | ok w =>
        rw [hv] at h
        cases h
        unfold evalConstLit at hv
        dsimp only at hv
        split at hv
        · cases hv
        · split at hv
          · cases hv; exact ⟨false, rfl⟩
          · split at hv
            · cases hv; exact ⟨true, rfl⟩
            · cases hv

private theorem headBit {bs : List AllocByte} {off : Nat} {os : List Nat} {ts : List MirTy} {vs : List Val}
    (h : fields (.bool :: ts) bs (off :: os) = .ok (some vs)) :
    ∃ b tail, dec .bool ((bs.drop off).take 1) = .ok (some (.bool b)) ∧ fields ts bs os = .ok (some tail) := by
  change (match dec .bool ((bs.drop off).take 1), fields ts bs os with
    | .error k, _ => Except.error k
    | _, .error k => Except.error k
    | .ok none, _ => Except.ok none
    | _, .ok none => Except.ok none
    | .ok (some v), .ok (some rest) => Except.ok (some (v :: rest))) = Except.ok (some vs) at h
  cases ha : dec .bool ((bs.drop off).take 1) with
  | error k => rw [ha] at h; cases h
  | ok a =>
    cases hb : fields ts bs os with
    | error k => rw [ha, hb] at h; cases a <;> cases h
    | ok t =>
      rw [ha, hb] at h
      cases a with
      | none => cases t <;> cases h
      | some v =>
        cases t with
        | none => cases h
        | some tail =>
          have ⟨b, e⟩ := bit ha
          subst e; exact ⟨b, tail, rfl, rfl⟩

private theorem unpack {bs : List AllocByte} {v : Val} (h : dec changeTy bs = .ok (some v)) :
    ∃ b m, dec .bool (bs.take 1) = .ok (some (.bool b)) ∧ dec .bool ((bs.drop 2).take 1) = .ok (some (.bool m)) := by
  change (if !Nat.beq bs.length 3 then Except.error FaultKind.unsupported else
    match fields [.bool, .bool, .bool] bs [0, 1, 2] with
    | .error k => Except.error k | .ok none => Except.ok none
    | .ok (some vs) => Except.ok (some (Val.tuple vs))) = Except.ok (some v) at h
  cases he : Nat.beq bs.length 3 with
  | false => rw [he] at h; cases h
  | true =>
    rw [he, ite_false' (by rfl)] at h
    cases hs : fields [.bool, .bool, .bool] bs [0, 1, 2] with
    | error k => rw [hs] at h; cases h
    | ok vs => cases vs with
      | none => rw [hs] at h; cases h
      | some _ =>
        have ⟨b, _, hb, h1⟩ := headBit hs
        have ⟨_, _, _, h2⟩ := headBit h1
        have ⟨m, _, hm, _⟩ := headBit h2
        exact ⟨b, m, hb, hm⟩

/-- A valid Change fits the allocation. Both fields to be inspected are
addressable booleans, not merely initialized arbitrary bytes. -/
structure View (mem : MemoryState) (id : AllocId) (o : UInt64) (bound models : Bool) : Prop where
  storage : ∃ a, findAllocation id mem.allocations = some a ∧ a.live = true ∧
    isInBounds a o.toNat 3 = true ∧ o.toNat + 2 < 2 ^ 64
  first : loadIndirectV2 mem .bool ⟨id, o.toNat⟩ = .ok (some (.bool bound))
  last : loadIndirectV2 mem .bool ⟨id, o.toNat + 2⟩ = .ok (some (.bool models))

private theorem aligned (a : Allocation) (i : Nat) : isAligned a i 0 = true := by
  unfold isAligned
  rw [Nat.ble_eq.mpr (Nat.zero_le _), show Nat.mod i (Nat.pow 2 0) = 0 from Nat.mod_one i]
  rfl

private theorem byteAt {a : Allocation} {mem : MemoryState} {id : AllocId} {i : Nat}
    (hf : findAllocation id mem.allocations = some a) (live : a.live = true) (hi : i + 1 ≤ a.bytes.length) :
    loadIndirectV2 mem .bool ⟨id, i⟩ = dec .bool ((a.bytes.drop i).take 1) := by
  unfold loadIndirectV2
  rw [show layoutOfTyV2 .bool = some ⟨1, 0⟩ from rfl]
  dsimp only
  rw [readBytes_ok_of_alloc hf live (Nat.ble_eq.mpr hi) (aligned a i)]

private theorem viewOf {cm : CallerMemory} (valid : validCallerMemory cm = true) {p : PtrVal}
    (hw : p.width = .isize) (h : refValidInMem (entryMemoryWithCaller cm) .shared changeTy (.ptr p) = .ok ()) :
    ∃ id o b m, p = ⟨some id, o, .isize⟩ ∧ View (entryMemoryWithCaller cm) id o b m := by
  cases p with | mk pa o w =>
  dsimp only at hw
  subst hw
  unfold refValidInMem at h
  dsimp only at h
  rw [ite_false' (by rfl), show layoutOfTyV2 changeTy = some ⟨3, 0⟩ from rfl] at h
  dsimp only at h
  cases pa with
  | none =>
    dsimp only at h
    rw [show (Nat.beq o.toNat 0 || Nat.blt 0 3) = true from by cases Nat.beq o.toNat 0 <;> rfl] at h
    cases h
  | some id =>
    dsimp only at h
    cases hf : findAllocation id (entryMemoryWithCaller cm).allocations with
    | none => rw [hf] at h; cases h
    | some a =>
      rw [hf] at h
      dsimp only at h
      cases hc : (!a.live || !isInBounds a o.toNat 3 || !isAligned a o.toNat 0) with
      | true => rw [hc] at h; cases h
      | false =>
        rw [hc, ite_false' (by rfl), ite_false' (by rfl), ite_false' (by rfl)] at h
        have hl : a.live = true := by cases e : a.live with | true => rfl | false => rw [e] at hc; cases hc
        have hi : isInBounds a o.toNat 3 = true := by
          cases e : isInBounds a o.toNat 3 with | true => rfl | false => rw [hl, e] at hc; cases hc
        have lim : o.toNat + 3 ≤ a.bytes.length := Nat.ble_eq.mp hi
        have bound := size_bound (xs := cm.allocations) (seen := []) valid hf
        cases hd : decodeValV2 profileV2TargetEndian changeTy ((a.bytes.drop o.toNat).take 3) with
        | error k => rw [hd] at h; cases h
        | ok r => cases r with
          | none => rw [hd] at h; cases h
          | some _ =>
            have ⟨b, m, hb, hm⟩ := unpack hd
            rw [List.take_take] at hb
            rw [List.drop_take, List.drop_drop, List.take_take] at hm
            refine ⟨id, o, b, m, rfl, ⟨a, hf, hl, hi, by omega⟩, ?_, ?_⟩
            · rw [byteAt hf hl (by omega)]; exact hb
            · rw [byteAt hf hl (by omega)]; exact hm

/-- Discharge the projected loads at the captured offsets 0 and 2. -/
private theorem readFlag {mem : MemoryState} {id : AllocId} {o : UInt64} {bound models : Bool}
    {bl : List MirTy} {l : List LocalSlot} (v : View mem id o bound models) (last : Bool)
    (ty : Trusted.MirSemantics.getElem? bl 1 = some (.ref .shared changeTy))
    (slot : Trusted.MirSemantics.getElem? l 1 = some (.immediate (some (.ptr ⟨some id, o, .isize⟩)))) :
    evalOperandToSlotV2 bl l mem (.copy ⟨1, [.deref, .field (if last then 2 else 0) .bool]⟩) =
      .ok (.bool, some (.bool (if last then models else bound)), l, mem) := by
  have ⟨a, hf, hl, hi, limit⟩ := v.storage
  dsimp only [evalOperandToSlotV2]
  unfold readPlaceV2
  dsimp only
  rw [ty, slot]
  dsimp only [List.isEmpty]
  have ptr (i : Nat) (off : i ≤ 2) : Nat.blt (o.toNat + i) (Nat.pow 2 64) = true := Nat.blt_eq.mpr (by change o.toNat + i < 2 ^ 64; omega)
  cases last <;> change (match findAllocation id mem.allocations with
    | none => Except.error FaultKind.undefined
    | some x => if (!isAligned x o.toNat 0 || true && (!x.live || !isInBounds x o.toNat 3) ||
        !true && Nat.blt 0 1 && !x.live || !Nat.blt (o.toNat + _) (Nat.pow 2 64)) then Except.error FaultKind.undefined
      else match loadIndirectV2 mem .bool ⟨id, o.toNat + _⟩ with
        | .error k => Except.error k | .ok val => Except.ok (MirTy.bool, val, l, mem)) = _
  · rw [hf]; dsimp only; rw [aligned, hl, hi, ptr (0 + 0) (by decide)]
    change (match loadIndirectV2 mem .bool ⟨id, o.toNat⟩ with
      | .error k => Except.error k | .ok val => Except.ok (MirTy.bool, val, l, mem)) = _
    rw [v.first]; rfl
  · rw [hf]; dsimp only; rw [aligned, hl, hi, ptr (2 + 0) (by decide)]
    change (match loadIndirectV2 mem .bool ⟨id, o.toNat + 2⟩ with
      | .error k => Except.error k | .ok val => Except.ok (MirTy.bool, val, l, mem)) = _
    rw [v.last]; rfl

set_option maxHeartbeats 3000000 in
private theorem answered {id : AllocId} {o : UInt64} {bound models : Bool} {cm : CallerMemory}
    (valid : ValidEntryArgsV2 Captured.body_0 { args := [.ptr ⟨some id, o, .isize⟩], callerMem := cm })
    (v : View (entryMemoryWithCaller cm) id o bound models) :
    execProgV2 ctx.entryProg 7 { args := [.ptr ⟨some id, o, .isize⟩], callerMem := cm }
      (fun out => out = .returned ⟨.bool (bound || models), cm⟩) := by
  have hCM : validCallerMemory cm = true := valid.1
  refine start valid ?_
  refine execOutcomeStateV2_step rfl ?_
  refine execOutcomeStateV2_step (use_step (readFlag v false rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
  cases bound with
  | false =>
    refine execOutcomeStateV2_step rfl ?_
    refine execOutcomeStateV2_step (use_step (readFlag v true rfl rfl) rfl rfl rfl rfl rfl rfl rfl rfl rfl) ?_
    repeat refine execOutcomeStateV2_step rfl ?_
    exact execOutcomeStateV2_done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl
  | true =>
    repeat refine execOutcomeStateV2_step rfl ?_
    exact execOutcomeStateV2_done (evalStepV2_return_entry_ok hCM rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl rfl) rfl

theorem allInputs (q : Query) (hv : ValidEntryArgsV2 Captured.body_0 q) :
    ∃ (id : AllocId) (off : UInt64) (bound models : Bool),
      q.args = [.ptr ⟨some id, off, .isize⟩] ∧
      loadIndirectV2 (entryMemoryWithCaller q.callerMem) .bool ⟨id, off.toNat⟩ = .ok (some (.bool bound)) ∧
      loadIndirectV2 (entryMemoryWithCaller q.callerMem) .bool ⟨id, off.toNat + 2⟩ = .ok (some (.bool models)) ∧
      let expected := TerminalOut.returned ⟨.bool (bound || models), q.callerMem⟩
      SatisfiesPostV2 ctx.entryProg q (fun out => out = expected) ∧ ¬ DivergesV2 ctx.entryProg q ∧ BehaviorV2 ctx.entryProg q expected := by
  have ⟨x, xs, e, hx, hxs⟩ := checkArgsMatchV2_cons_iff.mp hv.2.1
  have er := checkArgsMatchV2_nil_iff.mp hxs
  have ⟨p, ep, hw⟩ := (checkValV2_ref_sized_iff (reqMut := .shared) (pt := changeTy)).mp hx
  cases q with | mk args cm =>
  dsimp only at e
  subst e er ep
  have h := hv.2.2.1
  change ((match refValidInMem (entryMemoryWithCaller cm) .shared changeTy (.ptr p) with
    | .ok () => true | .error _ => false) && true) = true at h
  cases hp : refValidInMem (entryMemoryWithCaller cm) .shared changeTy (.ptr p) with
  | error k => rw [hp] at h; cases h
  | ok _ =>
    have ⟨id, off, b, m, eq, v⟩ := viewOf hv.1 hw hp
    subst eq
    exact ⟨id, off, b, m, rfl, v.first, v.last, exactly (answered hv v)⟩

end Proof

end
