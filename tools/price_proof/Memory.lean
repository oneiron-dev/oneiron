module
prelude
public import Calls
public import Anneal.MirSymExec.V2.MemLawsCodec

@[expose] public section

/-! Numbers that live in memory: a local that `&` moves to the stack, an `Option<u64>` there, and a number of the caller's behind
a reference. Written by hand; no line depends on how a function is compiled. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev refTy : MirTy := .ref .shared u64

/-- What a step needs to know of a reference: it is valid, and the number `n` stands behind it. -/
structure Behind (m : MemoryState) (aid : AllocId) (o : UInt64) (n : Nat) : Prop where
  fits : n < intWidthModulus .i64
  valid : refValidInMem m .shared u64 (.ptr ⟨some aid, o, .isize⟩) = .ok ()
  read : loadIndirectV2 m u64 ⟨aid, o.toNat⟩ = .ok (some (num .i64 n))

theorem decoded {bs : List AllocByte} {v : Val} (h : decodeValV2 profileV2TargetEndian u64 bs = .ok (some v)) :
    ∃ n, n < intWidthModulus .i64 ∧ v = num .i64 n := by
  change (if !Nat.beq bs.length 8 then Except.error FaultKind.unsupported
    else if Nat.beq 8 0 then (match evalConstLit u64 .zeroSized with | .ok v => Except.ok (some v) | .error k => Except.error k)
    else match initBytes? bs with
      | none => Except.ok none
      | some r => match evalConstLit u64 (.scalar (BitVec.ofNat 128 (decodeUInt .little r))) with
        | .ok v => Except.ok (some v)
        | .error k => Except.error k) = Except.ok (some v) at h
  cases hL : Nat.beq bs.length 8 with
  | false => rw [hL] at h; cases h
  | true =>
    rw [hL, ite_false' (by rfl), ite_false' (by rfl)] at h
    cases hI : initBytes? bs with
    | none => rw [hI] at h; cases h
    | some r =>
      rw [hI] at h
      dsimp only at h
      generalize BitVec.ofNat 128 (decodeUInt .little r) = x at h
      change (match (if truncateBits .i64 x != x then Except.error FaultKind.unsupported
        else Except.ok (Val.scalar ⟨.i64, false, truncateBits .i64 x⟩)) with
        | .ok v => Except.ok (some v)
        | .error k => Except.error k) = Except.ok (some v) at h
      cases hB : (truncateBits .i64 x != x) with
      | true => rw [hB] at h; cases h
      | false =>
        rw [hB] at h
        have hT : truncateBits .i64 x = x := bne_eq_false_iff_eq.mp hB
        cases h
        exact num_in (checkValV2_int_iff.mpr ⟨_, rfl, by rw [hT, hT]⟩)

/-- A valid `&u64` of the caller has a number behind it. -/
theorem behind_of {m : MemoryState} {p : PtrVal} (hW : p.width = .isize)
    (h : refValidInMem m .shared u64 (.ptr p) = .ok ()) :
    ∃ aid o n, p = ⟨some aid, o, .isize⟩ ∧ Behind m aid o n := by
  cases p with | mk pa o w =>
  dsimp only at hW
  subst hW
  have h0 := h
  unfold refValidInMem at h
  dsimp only at h
  rw [ite_false' (by rfl), show layoutOfTyV2 u64 = some ⟨8, 3⟩ from rfl] at h
  dsimp only at h
  cases pa with
  | none =>
    dsimp only at h
    rw [show (Nat.beq o.toNat 0 || Nat.blt 0 8) = true from by cases Nat.beq o.toNat 0 <;> rfl] at h
    cases h
  | some aid =>
    dsimp only at h
    cases hF : findAllocation aid m.allocations with
    | none => rw [hF] at h; cases h
    | some a =>
      rw [hF] at h
      dsimp only at h
      cases hC : (!a.live || !isInBounds a o.toNat 8 || !isAligned a o.toNat 3) with
      | true => rw [hC] at h; cases h
      | false =>
        rw [hC, ite_false' (by rfl), ite_false' (by rfl), ite_false' (by rfl)] at h
        have hLive : a.live = true := by cases hX : a.live with | true => rfl | false => rw [hX] at hC; cases hC
        have hIn : isInBounds a o.toNat 8 = true := by
          cases hX : isInBounds a o.toNat 8 with | true => rfl | false => rw [hLive, hX] at hC; cases hC
        have hAl : isAligned a o.toNat 3 = true := by
          cases hX : isAligned a o.toNat 3 with | true => rfl | false => rw [hLive, hIn, hX] at hC; cases hC
        cases hD : decodeValV2 profileV2TargetEndian u64 ((a.bytes.drop o.toNat).take 8) with
        | error k => rw [hD] at h; cases h
        | ok ov => cases ov with
          | none => rw [hD] at h; cases h
          | some v =>
            have ⟨n, hn, hv⟩ := decoded hD
            refine ⟨aid, o, n, rfl, hn, h0, ?_⟩
            unfold loadIndirectV2
            rw [show layoutOfTyV2 u64 = some ⟨8, 3⟩ from rfl]
            dsimp only
            rw [readBytes_ok_of_alloc hF hLive hIn hAl]
            dsimp only
            rw [hD, hv]

/-- Every allocation of `xs` is older than `id`. -/
def Older (xs : List Allocation) (id : AllocId) : Prop := ∀ a, a ∈ xs → a.allocId < id

theorem find_last {xs : List Allocation} {x : Allocation} (h : Older xs x.allocId) :
    findAllocation x.allocId (xs ++ [x]) = some x :=
  findAllocation_append_single_fresh (fun a ha hE => Nat.lt_irrefl _ (hE ▸ h a ha))

theorem replace_last {xs : List Allocation} {x x' : Allocation} (hId : x.allocId = x'.allocId)
    (h : Older xs x'.allocId) : replaceAllocation x' (xs ++ [x]) = xs ++ [x'] :=
  replaceAllocation_append_fresh hId xs (fun a ha hE => Nat.lt_irrefl _ (hE ▸ h a ha))

/-- The stack slot of a `u64`. -/
def cell (id : AllocId) (bs : List AllocByte) : Allocation :=
  { allocId := id, alignLog2 := 3, mutability := .mut, bytes := bs, live := true }

/-- The eight bytes of a number. -/
noncomputable def encoded (n : Nat) : List AllocByte := match encodeValV2 profileV2TargetEndian u64 (num .i64 n) with
  | .ok bs => bs
  | .error _ => []

theorem encoded_spec {n : Nat} (hn : n < intWidthModulus .i64) :
    encodeValV2 profileV2TargetEndian u64 (num .i64 n) = .ok (encoded n) ∧ (encoded n).length = 8 ∧
      decodeValV2 profileV2TargetEndian u64 (encoded n) = .ok (some (num .i64 n)) := by
  have ⟨bs, hEnc, hLen, hDec⟩ := Anneal.MirSymExec.V2.decodeValV2_encodeValV2_int (w := .i64) (s := false) (num_ok hn)
  have e : encoded n = bs := by
    unfold encoded
    rw [show encodeValV2 profileV2TargetEndian u64 (num .i64 n) = .ok bs from hEnc]
  rw [e]
  exact ⟨hEnc, hLen, hDec⟩

/-- A local that is not yet in memory moves to a new stack slot. -/
theorem promote {bl : List MirTy} {l l1 : List LocalSlot} {id : AllocId} {xs : List Allocation} {k s : Nat} {t : MirTy}
    {v : Val} {bs : List AllocByte} (hOld : Older xs id) (hLay : layoutOfTyV2 t = some ⟨s, 3⟩) (hPos : Nat.beq s 0 = false)
    (hEnc : encodeValV2 profileV2TargetEndian t v = .ok bs) (hLen : bs.length = s)
    (hBl : Trusted.MirSemantics.getElem? bl k = some t)
    (hL : Trusted.MirSemantics.getElem? l k = some (.immediate (some v)))
    (hSet : Trusted.MirSemantics.setElem? l k (.indirect ⟨id, 0⟩) = some l1) :
    promoteLocalToMemory bl l ⟨id, xs, []⟩ k = .ok (t, ⟨id, 0⟩, l1, ⟨id + 1, xs ++ [cell id bs], []⟩) := by
  have hBlank : (List.replicate s AllocByte.uninit).length = s := List.length_replicate
  have hStore : storeIndirectV2 ⟨id + 1, xs ++ [cell id (List.replicate s .uninit)], []⟩ t ⟨id, 0⟩ v =
      .ok ⟨id + 1, xs ++ [cell id bs], []⟩ := by
    unfold storeIndirectV2
    rw [hLay]
    dsimp only
    rw [hEnc]
    dsimp only
    rw [writeBytes_nonempty_ok_of_alloc (a := cell id (List.replicate s .uninit)) (by rw [hLen]; exact hPos)
      (find_last (x := cell id (List.replicate s .uninit)) hOld) rfl rfl
      (by rw [hLen]; unfold isInBounds cell; dsimp only; rw [hBlank, Nat.zero_add]; exact Nat.ble_eq_true_of_le (Nat.le_refl s)) rfl]
    dsimp only [cell]
    rw [hLen, Nat.zero_add, show (List.replicate s AllocByte.uninit).drop s = [] from
      List.drop_eq_nil_of_le (by rw [hBlank]; exact Nat.le_refl s),
      show List.take 0 (List.replicate s AllocByte.uninit) = [] from rfl, List.nil_append, List.append_nil]
    exact congrArg (fun ys => Except.ok (MemoryState.mk (id + 1) ys []))
      (replace_last (x := cell id (List.replicate s .uninit)) (x' := cell id bs) rfl hOld)
  unfold promoteLocalToMemory
  rw [hBl, hL]
  dsimp only
  rw [hLay]
  dsimp only [allocateStack, MemoryState.reserveAllocId]
  change (match storeIndirectV2 ⟨id + 1, xs ++ [cell id (List.replicate s .uninit)], []⟩ t ⟨id, 0⟩ v with
    | .error k => Except.error k | .ok mem2 => _) = _
  rw [hStore]
  dsimp only
  rw [hSet]

/-- A number that stands in a stack slot, behind a reference to it. -/
theorem behind_cell {m : MemoryState} {id : AllocId} {n : Nat} (hn : n < intWidthModulus .i64)
    (hF : findAllocation id m.allocations = some (cell id (encoded n))) : Behind m id 0 n := by
  have ⟨_, hLen, hDec⟩ := encoded_spec hn
  have hIn : isInBounds (cell id (encoded n)) 0 8 = true := by
    unfold isInBounds cell; dsimp only; rw [hLen]; rfl
  have hAll : ((encoded n).drop 0).take 8 = encoded n := by
    change (encoded n).take 8 = encoded n
    rw [← hLen]; exact List.take_length
  refine ⟨hn, ?_, ?_⟩
  · unfold refValidInMem
    dsimp only
    rw [ite_false' (by rfl), show layoutOfTyV2 u64 = some ⟨8, 3⟩ from rfl]
    dsimp only
    rw [hF]
    dsimp only
    rw [show (0 : UInt64).toNat = 0 from rfl, hIn, ite_false' (by rfl), ite_false' (by rfl), ite_false' (by rfl)]
    dsimp only [cell]
    rw [hAll, hDec]
    rfl
  · unfold loadIndirectV2
    rw [show layoutOfTyV2 u64 = some ⟨8, 3⟩ from rfl]
    dsimp only
    rw [show (0 : UInt64).toNat = 0 from rfl, readBytes_ok_of_alloc hF rfl hIn rfl]
    dsimp only [cell]
    rw [hAll]
    exact hDec

/-- `&_k`, for a number `_k` not yet in memory: it moves to a new stack slot. -/
theorem ref_eval {bl : List MirTy} {l l1 : List LocalSlot} {vt : List VTableDesc} {id : AllocId} {xs : List Allocation}
    {k n : Nat} (hn : n < intWidthModulus .i64) (hOld : Older xs id)
    (hBl : Trusted.MirSemantics.getElem? bl k = some u64)
    (hL : Trusted.MirSemantics.getElem? l k = some (.immediate (some (num .i64 n))))
    (hSet : Trusted.MirSemantics.setElem? l k (.indirect ⟨id, 0⟩) = some l1) :
    evalRvalueV2 bl l ⟨id, xs, []⟩ refTy (.ref .shared ⟨k, []⟩) vt =
      .ok (.ptr ⟨some id, 0, .isize⟩, l1, ⟨id + 1, xs ++ [cell id (encoded n)], []⟩) := by
  have ⟨hEnc, hLen, _⟩ := encoded_spec hn
  unfold evalRvalueV2 evalRefRvalueV2
  dsimp only
  rw [promote hOld (show layoutOfTyV2 u64 = some ⟨8, 3⟩ from rfl) rfl hEnc hLen hBl hL hSet]
  dsimp only
  rw [ite_false' (by rfl), show UInt64.ofNat 0 = (0 : UInt64) from rfl,
    (behind_cell hn (find_last (x := cell id (encoded n)) hOld)).valid]

/-- `_k`, for a number that lives on the stack. -/
theorem read_local {bl : List MirTy} {l : List LocalSlot} {m : MemoryState} {id : AllocId} {k n : Nat} (h : Behind m id 0 n)
    (hBl : Trusted.MirSemantics.getElem? bl k = some u64)
    (hL : Trusted.MirSemantics.getElem? l k = some (.indirect ⟨id, 0⟩)) :
    evalOperandToSlotV2 bl l m (.copy ⟨k, []⟩) = .ok (u64, some (num .i64 n), l, m) := by
  dsimp only [evalOperandToSlotV2]
  unfold readPlaceV2
  dsimp only
  rw [hBl, hL]
  dsimp only
  rw [ite_false' (by rfl), show loadIndirectV2 m u64 ⟨id, 0⟩ = .ok (some (num .i64 n)) from h.read]
  rfl

/-- `*_k`, for a `&u64` in `_k`. -/
theorem deref_eval {bl : List MirTy} {l : List LocalSlot} {m : MemoryState} {vt : List VTableDesc} {k n : Nat}
    {aid : AllocId} {o : UInt64} (hB : Behind m aid o n)
    (hBl : Trusted.MirSemantics.getElem? bl k = some refTy)
    (hL : Trusted.MirSemantics.getElem? l k = some (.immediate (some (.ptr ⟨some aid, o, .isize⟩)))) :
    evalRvalueV2 bl l m u64 (.use (.copy ⟨k, [.deref]⟩)) vt = .ok (num .i64 n, l, m) := by
  refine use_eval ?_ rfl
  dsimp only [evalOperandToSlotV2]
  unfold readPlaceV2
  dsimp only
  rw [hBl, hL]
  dsimp only [List.isEmpty]
  rw [ite_false' (by rfl), ite_false' (by rfl), ite_false' (by rfl), show layoutOfTyV2 u64 = some ⟨8, 3⟩ from rfl]
  dsimp only
  rw [hB.read]

/-- The type of the closure `|used| used.checked_add(upper_bound)`: a struct that holds `&upper_bound`. -/
abbrev envTy (l : StructLayout) : MirTy := .struct_ l [refTy]

theorem env_refs {m : MemoryState} {aid : AllocId} {o : UInt64} {n : Nat} {l : StructLayout} (hB : Behind m aid o n) :
    refsValidInMem m (envTy l) (.tuple [.ptr ⟨some aid, o, .isize⟩]) = true := by
  change ((match refValidInMem m .shared u64 (.ptr ⟨some aid, o, .isize⟩) with | .ok () => true | .error _ => false) && true) = true
  rw [hB.valid]
  rfl

theorem refs_two {m : MemoryState} {s t : MirTy} {v w : Val} (h : refsValidInMem m s v = true)
    (h' : refsValidInMem m t w = true) : refsValidInMemList m [s, t] [v, w] = true := by
  change (refsValidInMem m s v && (refsValidInMem m t w && true)) = true
  rw [h, h']
  rfl

/-- `with_retag` on the move of the closure. -/
theorem env_retag {bl : List MirTy} {l l1 : List LocalSlot} {m : MemoryState} {vt : List VTableDesc} {op : Operand}
    {aid : AllocId} {o : UInt64} {n : Nat} {lay : StructLayout} (hB : Behind m aid o n)
    (hOp : evalOperandToSlotV2 bl l m op = .ok (envTy lay, some (.tuple [.ptr ⟨some aid, o, .isize⟩]), l1, m))
    (hBeq : MirTy.beq (envTy lay) (envTy lay) = true) :
    evalRvalueV2 bl l m (envTy lay) (.useRetag op) vt = .ok (.tuple [.ptr ⟨some aid, o, .isize⟩], l1, m) := by
  unfold evalRvalueV2
  dsimp only
  rw [hOp]
  dsimp only
  rw [ite_false' (by rw [hBeq]; rfl),
    ite_false' (b := !(if !tyHasDynV2 (envTy lay) then refsValidInMem m (envTy lay) (.tuple [.ptr ⟨some aid, o, .isize⟩])
      else refsValidInMemWithVTables vt m (envTy lay) (.tuple [.ptr ⟨some aid, o, .isize⟩])))
      (by rw [show tyHasDynV2 (envTy lay) = false from rfl]
          change (!(refsValidInMem m (envTy lay) (.tuple [.ptr ⟨some aid, o, .isize⟩]))) = false
          rw [env_refs hB]; rfl)]

/-- The return of the first frame, once the memory is known to be the caller's own. -/
theorem return_step {p : Program} {body : Body} {bb : BasicBlock} {d : DefId} {b i : Nat} {l : List LocalSlot}
    {cm : CallerMemory} {m : MemoryState} {ty : MirTy} {v : Val} (hMem : extractReturnMemoryV2 cm m l = cm)
    (hBody : Trusted.MirSemantics.getElem? p.bodies d = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks b = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements i = none)
    (hEnd : Nat.beq i bb.statements.length = true) (hTerm : bb.terminator = .return_) (hClean : bb.cleanup = false)
    (hTy : Trusted.MirSemantics.getElem? body.locals 0 = some ty)
    (hSlot : Trusted.MirSemantics.getElem? l 0 = some (.immediate (some v)))
    (hStay : refsStayInCallerMem cm ty v = true) (hValid : refsValidInMem m ty v = true)
    (hDisj : spansPairwiseDisjoint (valueAccessSpans m ty v) = true)
    (hRaw : tyHasRawPtrV2 ty = false) (hDyn : tyHasDynV2 ty = false) :
    evalStepV2 p (stateV2 (frameV2 d b i l) cm m) = .done (.returned ⟨v, cm⟩) := by
  rw [evalStepV2_return_ok hBody hBB hStmt hEnd hTerm hClean hTy hSlot hStay hValid hDisj hRaw hDyn, hMem]

abbrev optTy : MirTy := .option u64

/-- A stack slot after its local is gone. -/
def gone (id : AllocId) (bs : List AllocByte) : Allocation :=
  { allocId := id, alignLog2 := 3, mutability := .mut, bytes := bs, live := false }

/-- The sixteen bytes of `Some(n)`: the tag 1, then the number. -/
noncomputable def optBytes (n : Nat) : List AllocByte :=
  (encodeUInt profileV2TargetEndian 8 1).map (fun b => AllocByte.init b none) ++ encoded n

theorem optBytes_length {n : Nat} (hn : n < intWidthModulus .i64) : (optBytes n).length = 16 := by
  unfold optBytes
  rw [List.length_append, (encoded_spec hn).2.1]
  rfl

theorem optBytes_drop (n : Nat) : (optBytes n).drop 8 = encoded n := rfl

theorem opt_encode {n : Nat} (hn : n < intWidthModulus .i64) :
    encodeValV2 profileV2TargetEndian optTy (.optionVal (some (num .i64 n))) = .ok (optBytes n) := by
  change (if !checkValV2 (.optionVal (some (num .i64 n))) optTy then Except.error FaultKind.unsupported
    else match encodeValV2 profileV2TargetEndian u64 (num .i64 n) with
      | .error k => Except.error k
      | .ok payload => Except.ok ((encodeUInt profileV2TargetEndian 8 1).map (fun b => AllocByte.init b none) ++ payload)) = _
  rw [some_ok (num_ok hn), ite_false' (by rfl), (encoded_spec hn).1]
  rfl

theorem opt_decode {n : Nat} (hn : n < intWidthModulus .i64) :
    decodeValV2 profileV2TargetEndian optTy (optBytes n) = .ok (some (.optionVal (some (num .i64 n)))) := by
  change (if !Nat.beq (optBytes n).length 16 then Except.error FaultKind.unsupported
    else match decodeValV2 profileV2TargetEndian u64 (encoded n) with
      | .ok (some innerV) => Except.ok (some (Val.optionVal (some innerV)))
      | .ok none => Except.ok none
      | .error k => Except.error k) = _
  rw [optBytes_length hn, ite_false' (by rfl), (encoded_spec hn).2.2]

/-- The slot `id` holds `Some(n)`. -/
structure Holds (m : MemoryState) (id : AllocId) (n : Nat) : Prop where
  fits : n < intWidthModulus .i64
  found : findAllocation id m.allocations = some (cell id (optBytes n))

theorem Holds.load {m : MemoryState} {id : AllocId} {n : Nat} (h : Holds m id n) :
    loadIndirectV2 m optTy ⟨id, 0⟩ = .ok (some (.optionVal (some (num .i64 n)))) := by
  unfold loadIndirectV2
  rw [show layoutOfTyV2 optTy = some ⟨16, 3⟩ from rfl]
  dsimp only
  rw [readBytes_ok_of_alloc h.found rfl
    (by unfold isInBounds cell; dsimp only; rw [optBytes_length h.fits]; rfl) rfl]
  dsimp only [cell]
  rw [show ((optBytes n).drop 0).take 16 = optBytes n from by
    change (optBytes n).take 16 = optBytes n
    rw [← optBytes_length h.fits]; exact List.take_length]
  exact opt_decode h.fits

theorem payload_bytes {n : Nat} (hn : n < intWidthModulus .i64) : ((optBytes n).drop 8).take 8 = encoded n := by
  rw [optBytes_drop, ← (encoded_spec hn).2.1]
  exact List.take_length

/-- The number inside, behind a reference to it. -/
theorem Holds.behind {m : MemoryState} {id : AllocId} {n : Nat} (h : Holds m id n) : Behind m id 8 n := by
  have hIn : isInBounds (cell id (optBytes n)) 8 8 = true := by
    unfold isInBounds cell; dsimp only; rw [optBytes_length h.fits]; rfl
  refine ⟨h.fits, ?_, ?_⟩
  · unfold refValidInMem
    dsimp only
    rw [ite_false' (by rfl), show layoutOfTyV2 u64 = some ⟨8, 3⟩ from rfl]
    dsimp only
    rw [h.found]
    dsimp only
    rw [show (8 : UInt64).toNat = 8 from rfl, hIn, ite_false' (by rfl), ite_false' (by rfl), ite_false' (by rfl)]
    dsimp only [cell]
    rw [payload_bytes h.fits, (encoded_spec h.fits).2.2]
    rfl
  · unfold loadIndirectV2
    rw [show layoutOfTyV2 u64 = some ⟨8, 3⟩ from rfl]
    dsimp only
    rw [show (8 : UInt64).toNat = 8 from rfl, readBytes_ok_of_alloc h.found rfl hIn (by dsimp only [isAligned, cell]; rfl)]
    dsimp only [cell]
    rw [payload_bytes h.fits]
    exact (encoded_spec h.fits).2.2

theorem Holds.place {m : MemoryState} {id : AllocId} {n : Nat} (h : Holds m id n) :
    projectMemoryPlaceV2 m id 0 optTy [] [.downcast 1, .field 0 u64] = .ok (u64, 8) := by
  unfold projectMemoryPlaceV2 projectMemoryPlaceAuxV2
  rw [show projectMemoryLayoutV2 optTy [] = .ok (optTy, 0) from rfl]
  dsimp only
  rw [ite_false' (by rfl), show optionSomeOffsetV2 u64 = some 8 from rfl]
  dsimp only
  rw [ite_false' (by rfl), show downcastAlignAtV2 none optTy [] = none from rfl]
  dsimp only [loadOptAlignV2]
  rw [Nat.add_zero, h.load]
  rfl

theorem holds_new {id : AllocId} {xs : List Allocation} {n : Nat} (hn : n < intWidthModulus .i64) (hOld : Older xs id) :
    Holds ⟨id + 1, xs ++ [cell id (optBytes n)], []⟩ id n :=
  ⟨hn, find_last (x := cell id (optBytes n)) hOld⟩

/-- `&((_k as Some).0)`, for an `Option<u64>` not yet in memory. -/
theorem ref_payload {bl : List MirTy} {l l1 : List LocalSlot} {vt : List VTableDesc} {id : AllocId} {xs : List Allocation}
    {k n : Nat} (hn : n < intWidthModulus .i64) (hOld : Older xs id)
    (hBl : Trusted.MirSemantics.getElem? bl k = some optTy)
    (hL : Trusted.MirSemantics.getElem? l k = some (.immediate (some (.optionVal (some (num .i64 n))))))
    (hSet : Trusted.MirSemantics.setElem? l k (.indirect ⟨id, 0⟩) = some l1) :
    evalRvalueV2 bl l ⟨id, xs, []⟩ refTy (.ref .shared ⟨k, [.downcast 1, .field 0 u64]⟩) vt =
      .ok (.ptr ⟨some id, 8, .isize⟩, l1, ⟨id + 1, xs ++ [cell id (optBytes n)], []⟩) := by
  have hP := promote hOld (show layoutOfTyV2 optTy = some ⟨16, 3⟩ from rfl) rfl (opt_encode hn) (optBytes_length hn) hBl hL hSet
  have hH := holds_new hn hOld
  have hA : placeAddrV2 bl l ⟨id, xs, []⟩ true k [.downcast 1, .field 0 u64] =
      .ok (u64, .mut, ⟨some id, 8, .isize⟩, l1, ⟨id + 1, xs ++ [cell id (optBytes n)], []⟩) := by
    unfold placeAddrV2
    dsimp only
    rw [hP]
    dsimp only
    rw [hH.place]
    rfl
  unfold evalRvalueV2 evalRefRvalueV2
  dsimp only
  rw [show resolveIndexProjsV2 bl l ⟨id, xs, []⟩ [.downcast 1, .field 0 u64] = .ok [.downcast 1, .field 0 u64] from rfl]
  dsimp only
  rw [hBl]
  dsimp only [Option.getD]
  rw [ite_false' (by rfl)]
  rw [ite_false' (by rfl), ite_false' (by rfl), hA]
  dsimp only
  rw [ite_false' (by rfl), ite_false' (by rfl), hH.behind.valid]

/-- `(_k as Some).0`, for an `Option<u64>` that lives on the stack. -/
theorem read_payload {bl : List MirTy} {l : List LocalSlot} {m : MemoryState} {id : AllocId} {k n : Nat} (h : Holds m id n)
    (hBl : Trusted.MirSemantics.getElem? bl k = some optTy)
    (hL : Trusted.MirSemantics.getElem? l k = some (.indirect ⟨id, 0⟩)) :
    evalOperandToSlotV2 bl l m (.copy ⟨k, [.downcast 1, .field 0 u64]⟩) = .ok (u64, some (num .i64 n), l, m) := by
  dsimp only [evalOperandToSlotV2]
  unfold readPlaceV2
  dsimp only
  rw [hBl, hL]
  dsimp only
  rw [ite_false' (by rfl), show resolveIndexProjsV2 bl l m [.downcast 1, .field 0 u64] = .ok [.downcast 1, .field 0 u64] from rfl]
  dsimp only
  rw [h.place]
  dsimp only
  rw [show loadPlaceLeafAtV2 m optTy [.downcast 1, .field 0 u64] u64 ⟨id, 8⟩ = loadIndirectV2 m u64 ⟨id, 8⟩ from rfl,
    show loadIndirectV2 m u64 ⟨id, 8⟩ = .ok (some (num .i64 n)) from h.behind.read]

/-! ## The end of a slot -/

theorem older_push {xs : List Allocation} {id : AllocId} {x : Allocation} (h : Older xs id) (hx : x.allocId = id) :
    Older (xs ++ [x]) (id + 1) := by
  intro a ha
  cases List.mem_append.mp ha with
  | inl h1 => exact Nat.lt_succ_of_lt (h a h1)
  | inr h1 => rw [List.mem_singleton.mp h1, hx]; exact Nat.lt_succ_self id

theorem free_slot {j : Nat} {xs ys : List Allocation} {id : AllocId} {bs : List AllocByte}
    (hF : findAllocation id xs = some (cell id bs)) (hR : replaceAllocation (gone id bs) xs = ys) :
    deallocateStack ⟨j, xs, []⟩ ⟨id, 0⟩ = .ok ⟨j, ys, []⟩ := by
  unfold deallocateStack
  dsimp only
  rw [ite_false' (by rfl), hF]
  dsimp only [cell]
  rw [ite_false' (by rfl)]
  exact congrArg (fun zs => Except.ok (MemoryState.mk j zs [])) hR

/-- The newest slot ends. -/
theorem free_newest {j : Nat} {xs : List Allocation} {id : AllocId} {bs : List AllocByte} (hOld : Older xs id) :
    deallocateStack ⟨j, xs ++ [cell id bs], []⟩ ⟨id, 0⟩ = .ok ⟨j, xs ++ [gone id bs], []⟩ :=
  free_slot (find_last (x := cell id bs) hOld) (replace_last (x := cell id bs) (x' := gone id bs) rfl hOld)

theorem replace_left {x' : Allocation} : ∀ {xs ys : List Allocation} {a : Allocation},
    findAllocation x'.allocId xs = some a → replaceAllocation x' (xs ++ ys) = replaceAllocation x' xs ++ ys
  | [], _, _, h => by cases h
  | x :: xs, ys, a, h => by
    unfold findAllocation at h
    dsimp only [List.cons_append, replaceAllocation]
    cases hB : Nat.beq x.allocId x'.allocId with
    | true => rfl
    | false =>
      rw [hB] at h
      rw [show replaceAllocation x' (xs ++ ys) = replaceAllocation x' xs ++ ys from replace_left h]
      rfl

theorem live_nil {ids f : List AllocId} : ∀ {l : List Allocation},
    (∀ a, a ∈ l → a.allocId ∈ ids ∨ a.allocId ∈ f ∨ a.live = false) → calleeLiveAllocations ids f l = []
  | [], _ => rfl
  | a :: rest, h => by
    have ih : calleeLiveAllocations ids f rest = [] := live_nil (fun b hb => h b (.tail _ hb))
    change (if a.live && Mutability.beq a.mutability .mut && natNotElem a.allocId ids && natNotElem a.allocId f then
        a :: calleeLiveAllocations ids f rest
      else calleeLiveAllocations ids f rest) = []
    rw [ih]
    cases h a (.head _) with
    | inl hIn => rw [natNotElem_false_of_mem hIn, Bool.and_false, Bool.false_and]; rfl
    | inr h1 => cases h1 with
      | inl hIn => rw [natNotElem_false_of_mem hIn, Bool.and_false]; rfl
      | inr hD => rw [hD, Bool.false_and, Bool.false_and, Bool.false_and]; rfl

/-- What the caller sees after the run: its own memory, for every new slot is dead or belonged to the returning frame. -/
theorem return_clean {cm : CallerMemory} (hCM : validCallerMemory cm = true) {j : Nat} {ext : List Allocation}
    {l : List LocalSlot} (h : ∀ a, a ∈ ext → a.allocId ∈ frameLocalAllocIds l ∨ a.live = false) :
    extractReturnMemoryV2 cm ⟨j, cm.allocations ++ ext, []⟩ l = cm := by
  unfold extractReturnMemoryV2
  rw [live_nil (fun a ha => by
    cases List.mem_append.mp ha with
    | inl h1 => exact .inl (mem_allocIdsOf h1)
    | inr h1 => exact .inr (h a h1)), List.append_nil]
  exact extractCallerMemory_append _ hCM

theorem return_one {cm : CallerMemory} (hCM : validCallerMemory cm = true) {j : Nat} {a : Allocation} {l : List LocalSlot}
    (h : a.allocId ∈ frameLocalAllocIds l ∨ a.live = false) :
    extractReturnMemoryV2 cm ⟨j, cm.allocations ++ [a], []⟩ l = cm :=
  return_clean hCM (fun b hb => by rw [List.mem_singleton.mp hb]; exact h)

theorem return_two {cm : CallerMemory} (hCM : validCallerMemory cm = true) {j : Nat} {a b : Allocation} {l : List LocalSlot}
    (h : a.allocId ∈ frameLocalAllocIds l ∨ a.live = false) (h' : b.allocId ∈ frameLocalAllocIds l ∨ b.live = false) :
    extractReturnMemoryV2 cm ⟨j, (cm.allocations ++ [a]) ++ [b], []⟩ l = cm := by
  rw [List.append_assoc]
  refine return_clean hCM (fun c hc => ?_)
  cases List.mem_append.mp hc with
  | inl h1 => rw [List.mem_singleton.mp h1]; exact h
  | inr h1 => rw [List.mem_singleton.mp h1]; exact h'

theorem return_none {cm : CallerMemory} (hCM : validCallerMemory cm = true) {j : Nat} {l : List LocalSlot} :
    extractReturnMemoryV2 cm ⟨j, cm.allocations, []⟩ l = cm := by
  have h := return_clean (l := l) (j := j) (ext := []) hCM (fun a ha => by cases ha)
  rw [List.append_nil] at h
  exact h

/-! ## Steps -/

/-- `_k = rv` in a frame above its callers, where evaluating `rv` may change the memory. -/
theorem assign_mem_in {p : Program} {body : Body} {bb : BasicBlock} {f : FrameState} {rest : List FrameState} {k : Nat}
    {l1 l2 : List LocalSlot} {cm : CallerMemory} {m m1 : MemoryState} {rv : Rvalue} {ty : MirTy} {v : Val} {old : Option Val}
    (hRv : evalRvalueV2 body.locals f.locals m ty rv body.vtables = .ok (v, l1, m1))
    (hV : checkValV2 v ty = true)
    (hBody : activeFrameBody p f = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks f.blockIdx = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements f.stmtIdx = some (.assign ⟨k, []⟩ rv))
    (hTy : placeStaticTyV2 body.locals ⟨k, []⟩ = some ty)
    (hSlot : Trusted.MirSemantics.getElem? l1 k = some (.immediate old))
    (hSet : Trusted.MirSemantics.setElem? l1 k (.immediate (some v)) = some l2)
    (hHaz : checkAssignCopyHazardV2 body.locals f.locals m (.local k) ty rv = .ok ()) :
    evalStepV2 p (stackStateV2 (f :: rest) cm m) =
      .step (stackStateV2 ({ f with stmtIdx := f.stmtIdx + 1, locals := l2 } :: rest) cm m1) := by
  refine evalStepV2_frame_lift_step_single (s' := stateV2 { f with stmtIdx := f.stmtIdx + 1, locals := l2 } cm m1) ?_
  have h := evalStatementV2_assign_local_frame (cm := cm) hTy hRv (writePlaceDestV2_immediate_ok hV hSlot hSet) hHaz
  unfold evalStepV2
  dsimp only
  rw [hBody]; dsimp only; rw [hBB]; dsimp only; rw [hStmt]; dsimp only
  rw [h]
  rfl

/-- `StorageDead(_k)`, for a local that lives on the stack. -/
theorem free_in {p : Program} {body : Body} {bb : BasicBlock} {f : FrameState} {rest : List FrameState} {k : Nat}
    {l1 : List LocalSlot} {cm : CallerMemory} {m m1 : MemoryState} {mp : MemPlace}
    (hD : deallocateStack m mp = .ok m1)
    (hBody : activeFrameBody p f = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks f.blockIdx = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements f.stmtIdx = some (.storageDead k))
    (hNz : Nat.beq k 0 = false)
    (hSlot : Trusted.MirSemantics.getElem? f.locals k = some (.indirect mp))
    (hSet : Trusted.MirSemantics.setElem? f.locals k .dead = some l1) :
    evalStepV2 p (stackStateV2 (f :: rest) cm m) =
      .step (stackStateV2 ({ f with stmtIdx := f.stmtIdx + 1, locals := l1 } :: rest) cm m1) := by
  refine evalStepV2_frame_lift_step_single (s' := stateV2 { f with stmtIdx := f.stmtIdx + 1, locals := l1 } cm m1) ?_
  have h : evalStatementV2 body f m cm (.storageDead k) =
      .step (stateV2 { f with stmtIdx := f.stmtIdx + 1, locals := l1 } cm m1) := by
    unfold evalStatementV2
    dsimp only
    rw [hNz, ite_false' (by rfl), hSlot]
    dsimp only
    rw [hSet]
    dsimp only [deallocateLocal]
    rw [hD]
  unfold evalStepV2
  dsimp only
  rw [hBody]; dsimp only; rw [hBB]; dsimp only; rw [hStmt]; dsimp only
  rw [h]
  rfl

theorem refs_of_two {m : MemoryState} {s t : MirTy} {v w : Val} (h : refsValidInMemList m [s, t] [v, w] = true) :
    refsValidInMem m s v = true ∧ refsValidInMem m t w = true := by
  change (refsValidInMem m s v && (refsValidInMem m t w && true)) = true at h
  have h1 := Bool.and_eq_true_iff.mp h
  exact ⟨h1.1, (Bool.and_eq_true_iff.mp h1.2).1⟩

/-- What the closure holds: one valid reference of the caller's. -/
theorem holder_of {v : Val} {l : StructLayout} {m : MemoryState} (h : checkValV2 v (envTy l) = true)
    (hR : refsValidInMem m (envTy l) v = true) :
    ∃ aid o n, v = .tuple [.ptr ⟨some aid, o, .isize⟩] ∧ Behind m aid o n := by
  have ⟨x, e, hx⟩ := newtype_of h
  subst e
  have ⟨p, e, hW⟩ := (checkValV2_ref_sized_iff (reqMut := .shared) (pt := u64)).mp hx
  subst e
  change ((match refValidInMem m .shared u64 (.ptr p) with | .ok () => true | .error _ => false) && true) = true at hR
  cases hP : refValidInMem m .shared u64 (.ptr p) with
  | error k => rw [hP] at hR; cases hR
  | ok _ =>
    have ⟨aid, o, n, e, hB⟩ := behind_of hW hP
    subst e
    exact ⟨aid, o, n, rfl, hB⟩

end Proof

end
