module
prelude
public import Lemmas
public import Anneal.MirWp.CallSafety

@[expose] public section

/-! What a proof needs when a function calls others that were captured with it: a closure, a helper, or a body of the core
library such as that of `ok_or`. Written by hand; no line depends on how a function is compiled. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

abbrev u64 : MirTy := .int .i64 false

theorem struct_eval {bl : List MirTy} {l l1 : List LocalSlot} {m : MemoryState} {vt : List VTableDesc}
    {ops : List Operand} {typed : List (MirTy × Val)} {lay : StructLayout} {tys : List MirTy} {vs : List Val}
    (hBeq : MirTy.beq (.struct_ lay tys) (.struct_ lay tys) = true)
    (hArgs : evalArgOperandsV2 bl l m ops = .ok (typed, l1, m))
    (hVals : argValues typed = vs) (hTys : typedArgsMatchV2 typed tys = true) (hOk : checkValV2List vs tys = true) :
    evalRvalueV2 bl l m (.struct_ lay tys) (.aggregateStruct (.struct_ lay tys) ops) vt = .ok (.tuple vs, l1, m) := by
  unfold evalRvalueV2
  dsimp only
  rw [hBeq, ite_false' (by rfl), hArgs]
  dsimp only
  rw [hVals, hTys, hOk]
  rfl

/-! ## Into another captured body, through it, and back -/

/-- A call of the captured body `c`. -/
theorem call_step {p : Program} {body cb : Body} {bb : BasicBlock} {caller : FrameState} {rest : List FrameState}
    {c : DefId} {k t : Nat} {l1 : List LocalSlot} {cm : CallerMemory} {m : MemoryState} {uw : UnwindAction} {ds : LocalSlot}
    {args : List Operand} {typed : List (MirTy × Val)} {ty rty : MirTy}
    (hChk : checkArgsMatchV2 (argValues typed) ((cb.locals.drop 1).take cb.argumentCount) = true)
    (hArgs : evalArgOperandsV2 body.locals caller.locals m args = .ok (typed, l1, m))
    (hBody : activeFrameBody p caller = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks caller.blockIdx = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements caller.stmtIdx = none)
    (hEnd : Nat.beq caller.stmtIdx bb.statements.length = true)
    (hTerm : bb.terminator = .call c args ⟨k, []⟩ (some t) uw)
    (hUw : callUnwindAllowedV2 p.panicStrategy uw = true)
    (hDisj : moveDefinitelyDisjoint args ⟨k, []⟩ = true)
    (hNoIn : callInPlaceArgsV2 caller.locals args = false)
    (hImm : localIsIndirectV2 caller.locals k = false)
    (hTy : Trusted.MirSemantics.getElem? body.locals k = some ty)
    (hC : Trusted.MirSemantics.getElem? p.bodies c = some cb)
    (hAdm : bodyCallAdmittedV2 cb = true)
    (hR : Trusted.MirSemantics.getElem? cb.locals 0 = some rty)
    (hEq : MirTy.beq rty ty = true)
    (hSlot : Trusted.MirSemantics.getElem? l1 k = some ds)
    (hLive : ds ≠ .dead)
    (hTyped : typedArgsMatchV2 typed ((cb.locals.drop 1).take cb.argumentCount) = true)
    (hRefs : refsValidInMemList m ((cb.locals.drop 1).take cb.argumentCount) (argValues typed) = true)
    (hSpans : spansPairwiseDisjoint (valueAccessSpansList m ((cb.locals.drop 1).take cb.argumentCount) (argValues typed)) = true)
    (hNoDyn : tyListHasDynV2 ((cb.locals.drop 1).take cb.argumentCount) = false)
    (hVt : ((p.vtables.isEmpty && cb.vtables.isEmpty) || vtableDescListBeq cb.vtables p.vtables) = true) :
    evalStepV2 p (stackStateV2 (caller :: rest) cm m) =
      .step (stackStateV2 (callFrameV2 c 0 0 (initLocalsLoop cb (argValues typed) 0 cb.locals) (some ⟨k, []⟩) (some t) ::
        { caller with locals := l1 } :: rest) cm m) :=
  evalStepV2_call_push hBody hBB hStmt hEnd hTerm hUw hDisj hNoIn hImm hTy hC hAdm hR hEq hArgs hSlot hLive hTyped hChk
    hRefs hSpans hNoDyn hVt

/-- The return of a captured body to its caller. -/
theorem ret_step {p : Program} {body cbody : Body} {bb cbb : BasicBlock} {f caller : FrameState} {rest : List FrameState}
    {k t c : Nat} {l2 : List LocalSlot} {cm : CallerMemory} {m m1 : MemoryState} {uw : UnwindAction} {old : Option Val}
    {args : List Operand} {cdst : Place} {ct : Option BasicBlockId} {ty rty : MirTy} {v : Val}
    (hFree : deallocateFrameLocalsV2 m f.locals = .ok m1)
    (hOk : checkValV2 v ty = true)
    (hBody : activeFrameBody p f = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks f.blockIdx = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements f.stmtIdx = none)
    (hEnd : Nat.beq f.stmtIdx bb.statements.length = true)
    (hTerm : bb.terminator = .return_)
    (hClean : bb.cleanup = false)
    (hR : Trusted.MirSemantics.getElem? body.locals 0 = some rty)
    (hV : Trusted.MirSemantics.getElem? f.locals 0 = some (.immediate (some v)))
    (hRefs : (if !tyHasDynV2 rty then refsValidInMem m1 rty v else refsValidInMemWithVTables body.vtables m1 rty v) = true)
    (hSpans : spansPairwiseDisjoint (if !tyHasDynV2 rty then valueAccessSpans m1 rty v
      else valueAccessSpansWithVTables body.vtables m1 rty v) = true)
    (hDst : f.retDst? = some ⟨k, []⟩) (hTgt : f.retTarget? = some t)
    (hCB : activeFrameBody p caller = some cbody)
    (hCBB : Trusted.MirSemantics.getElem? cbody.basicBlocks caller.blockIdx = some cbb)
    (hCT : cbb.terminator = .call c args cdst ct uw)
    (hTy : Trusted.MirSemantics.getElem? cbody.locals k = some ty)
    (hCE : Nat.beq caller.stmtIdx cbb.statements.length = true)
    (hSlot : Trusted.MirSemantics.getElem? caller.locals k = some (.immediate old))
    (hSet : Trusted.MirSemantics.setElem? caller.locals k (.immediate (some v)) = some l2)
    (hRes : resolvePlaceDestV2 cbody.locals caller.locals m1 ⟨k, []⟩ ty = .ok (.local k)) :
    evalStepV2 p (stackStateV2 (f :: caller :: rest) cm m) =
      .step (stackStateV2 ({ caller with blockIdx := t, stmtIdx := 0, locals := l2 } :: rest) cm m1) := by
  have hWr : writePlaceV2 cbody.locals caller.locals m1 ⟨k, []⟩ ty v = .ok (l2, m1) := by
    unfold writePlaceV2; rw [hRes]; exact writePlaceDestV2_immediate_ok hOk hSlot hSet
  unfold evalStepV2
  dsimp only
  rw [hBody]; dsimp only; rw [hBB]; dsimp only; rw [hStmt]; dsimp only
  rw [hEnd, hTerm]
  dsimp only
  unfold evalReturnToCallerV2
  rw [ite_false' hClean, hR]
  dsimp only
  rw [hV]
  dsimp only
  rw [hFree]
  dsimp only
  rw [ite_false' (b := (!(if !tyHasDynV2 rty then refsValidInMem m1 rty v else refsValidInMemWithVTables body.vtables m1 rty v) ||
      !spansPairwiseDisjoint (if !tyHasDynV2 rty then valueAccessSpans m1 rty v
        else valueAccessSpansWithVTables body.vtables m1 rty v))) (by rw [hRefs, hSpans]; rfl), hDst, hTgt]
  dsimp only
  rw [hCB]; dsimp only; rw [hCBB]; dsimp only
  rw [hCT]; dsimp only; rw [hTy]; dsimp only
  rw [ite_false' (b := (!Nat.beq caller.stmtIdx cbb.statements.length || !List.isEmpty (α := ProjectionElem) [])) (by rw [hCE]; rfl), hWr]
  rfl

/-- `_k = rv` in a frame above its callers. -/
theorem assign_in {p : Program} {body : Body} {bb : BasicBlock} {f : FrameState} {rest : List FrameState} {k : Nat}
    {l1 l2 : List LocalSlot} {cm : CallerMemory} {m : MemoryState} {rv : Rvalue} {ty : MirTy} {v : Val} {old : Option Val}
    (hRv : evalRvalueV2 body.locals f.locals m ty rv body.vtables = .ok (v, l1, m))
    (hV : checkValV2 v ty = true)
    (hBody : activeFrameBody p f = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks f.blockIdx = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements f.stmtIdx = some (.assign ⟨k, []⟩ rv))
    (hTy : placeStaticTyV2 body.locals ⟨k, []⟩ = some ty)
    (hSlot : Trusted.MirSemantics.getElem? l1 k = some (.immediate old))
    (hSet : Trusted.MirSemantics.setElem? l1 k (.immediate (some v)) = some l2)
    (hHaz : checkAssignCopyHazardV2 body.locals f.locals m (.local k) ty rv = .ok ()) :
    evalStepV2 p (stackStateV2 (f :: rest) cm m) =
      .step (stackStateV2 ({ f with stmtIdx := f.stmtIdx + 1, locals := l2 } :: rest) cm m) := by
  refine evalStepV2_frame_lift_step_single (s' := stateV2 { f with stmtIdx := f.stmtIdx + 1, locals := l2 } cm m) ?_
  have h := evalStatementV2_assign_local_frame (cm := cm) hTy hRv (writePlaceDestV2_immediate_ok hV hSlot hSet) hHaz
  unfold evalStepV2
  dsimp only
  rw [hBody]; dsimp only; rw [hBB]; dsimp only; rw [hStmt]; dsimp only
  rw [h]
  rfl

/-- `_k = f(args)` for a core call, in a frame above its callers. -/
theorem core_in {p : Program} {body : Body} {bb : BasicBlock} {f : FrameState} {rest : List FrameState} {k t : Nat}
    {l1 l2 : List LocalSlot} {cm : CallerMemory} {m : MemoryState} {uw : UnwindAction} {old : Option Val} {op : CoreCallOp}
    {args : List Operand} {typed : List (MirTy × Val)} {ty : MirTy} {v : Val}
    (hCall : execCoreCallOpWithMemOutcome m op typed ty = .ok v m) (hOk : checkValV2 v ty = true)
    (hArgs : evalArgOperandsV2 body.locals f.locals m args = .ok (typed, l1, m))
    (hBody : activeFrameBody p f = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks f.blockIdx = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements f.stmtIdx = none)
    (hLen : Nat.beq f.stmtIdx bb.statements.length = true)
    (hTerm : bb.terminator = .coreCall op args ⟨k, []⟩ (some t) uw)
    (hTy : Trusted.MirSemantics.getElem? body.locals k = some ty)
    (hSlot : Trusted.MirSemantics.getElem? l1 k = some (.immediate old))
    (hSet : Trusted.MirSemantics.setElem? l1 k (.immediate (some v)) = some l2)
    (hRes : resolvePlaceDestV2 body.locals l1 m ⟨k, []⟩ ty = .ok (.local k))
    (hAdm : coreCallOperandsAdmittedV2 f.locals op args ⟨k, []⟩ = true)
    (hVt : execCoreCallOpWithVTablesOutcome body.vtables m op typed ty = execCoreCallOpWithMemOutcome m op typed ty) :
    evalStepV2 p (stackStateV2 (f :: rest) cm m) =
      .step (stackStateV2 ({ f with blockIdx := t, stmtIdx := 0, locals := l2 } :: rest) cm m) :=
  evalStepV2_coreCall_ok hBody hBB hStmt hLen hTerm rfl hTy hArgs hCall
    (by unfold writePlaceV2; rw [hRes]; exact writePlaceDestV2_immediate_ok hOk hSlot hSet) hAdm hVt

theorem use_eval {bl : List MirTy} {l l1 : List LocalSlot} {m : MemoryState} {vt : List VTableDesc} {op : Operand}
    {ty : MirTy} {v : Val} (hOp : evalOperandToSlotV2 bl l m op = .ok (ty, some v, l1, m)) (hBeq : MirTy.beq ty ty = true) :
    evalRvalueV2 bl l m ty (.use op) vt = .ok (v, l1, m) := by
  unfold evalRvalueV2
  dsimp only
  rw [hOp]
  dsimp only
  rw [ite_false' (by rw [hBeq]; rfl)]

theorem set_leaf {v old : Val} (h : checkValV2 v u64 = true) : updateValAtProjV2 u64 old [] v = .ok v := by
  unfold updateValAtProjV2
  rw [h]
  rfl

theorem set_first {l : StructLayout} {a b v : Val} (h : checkValV2 v u64 = true) :
    updateValAtProjV2 (.struct_ l [u64, u64]) (.tuple [a, b]) [.field 0 u64] v = .ok (.tuple [v, b]) := by
  unfold updateValAtProjV2
  dsimp only [Trusted.MirSemantics.getElem?]
  rw [ite_false' (by rfl), set_leaf h]
  rfl

theorem set_second {l : StructLayout} {a b v : Val} (h : checkValV2 v u64 = true) :
    updateValAtProjV2 (.struct_ l [u64, u64]) (.tuple [a, b]) [.field 1 u64] v = .ok (.tuple [a, v]) := by
  unfold updateValAtProjV2
  dsimp only [Trusted.MirSemantics.getElem?]
  rw [ite_false' (by rfl), set_leaf h]
  rfl

/-- `_k.field = op`, for a struct `_k` held in its slot. -/
theorem field_step {p : Program} {body : Body} {bb : BasicBlock} {d : DefId} {b i k : Nat} {l l1 l2 : List LocalSlot}
    {cm : CallerMemory} {m : MemoryState} {rv : Rvalue} {ty bt : MirTy} {v old new : Val} {pr : List ProjectionElem}
    (hUpd : updateValAtProjV2 bt old pr v = .ok new)
    (hV : checkValV2 v ty = true)
    (hRv : evalRvalueV2 body.locals l m ty rv body.vtables = .ok (v, l1, m))
    (hBody : Trusted.MirSemantics.getElem? p.bodies d = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks b = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements i = some (.assign ⟨k, pr⟩ rv))
    (hTy : placeStaticTyV2 body.locals ⟨k, pr⟩ = some ty)
    (hRes : resolvePlaceDestV2 body.locals l m ⟨k, pr⟩ ty = .ok (.localProj k bt pr))
    (hSlot : Trusted.MirSemantics.getElem? l1 k = some (.immediate (some old)))
    (hSet : Trusted.MirSemantics.setElem? l1 k (.immediate (some new)) = some l2)
    (hHaz : checkAssignCopyHazardV2 body.locals l m (.localProj k bt pr) ty rv = .ok ()) :
    evalStepV2 p (stateV2 (frameV2 d b i l) cm m) = .step (stateV2 (frameV2 d b (i + 1) l2) cm m) := by
  have hW : writePlaceDestV2 l1 m (.localProj k bt pr) ty v = .ok (l2, m) := by
    unfold writePlaceDestV2
    rw [ite_false' (by rw [hV]; rfl)]
    dsimp only
    rw [hSlot]
    dsimp only
    rw [hUpd]
    dsimp only
    rw [hSet]
  rw [evalStepV2_stmt hBody hBB hStmt]
  unfold evalStatementV2
  dsimp only
  rw [hTy]
  dsimp only
  rw [hRes]
  dsimp only
  rw [hRv]
  dsimp only
  rw [hW]
  dsimp only
  rw [hHaz]

/-! ## Values that pass the check of their type -/

theorem args_ok {v : Val} {ty : MirTy} {vs : List Val} {tys : List MirTy} (h : checkValV2 v ty = true)
    (hs : checkArgsMatchV2 vs tys = true) : checkArgsMatchV2 (v :: vs) (ty :: tys) = true :=
  checkArgsMatchV2_cons_iff.mpr ⟨v, vs, rfl, h, hs⟩

theorem some_ok {v : Val} {ty : MirTy} (h : checkValV2 v ty = true) : checkValV2 (.optionVal (some v)) (.option ty) = true := h

/-! ## Which values a function can be given -/

theorem option_of {v : Val} {ty : MirTy} (h : checkValV2 v (.option ty) = true) :
    v = .optionVal none ∨ ∃ x, v = .optionVal (some x) ∧ checkValV2 x ty = true := by
  cases v with
  | optionVal o => cases o with
    | none => exact .inl rfl
    | some x => exact .inr ⟨x, rfl, h⟩
  | boxPtr _ o => cases o <;> cases h
  | _ => cases h

theorem enum_of {v : Val} {ety : EnumTy} (h : checkValV2 v (.enum ety) = true) : ∃ e k, v = .enumVal e k := by
  cases v with
  | enumVal e k => exact ⟨e, k, rfl⟩
  | boxPtr _ o => cases o <;> cases h
  | optionVal o => cases o <;> cases h
  | _ => cases h

theorem list_nil_of {vs : List Val} (h : checkValV2List vs [] = true) : vs = [] := by
  cases vs with
  | nil => rfl
  | cons _ _ => cases h

theorem list_cons_of {vs : List Val} {ty : MirTy} {tys : List MirTy} (h : checkValV2List vs (ty :: tys) = true) :
    ∃ x xs, vs = x :: xs ∧ checkValV2 x ty = true ∧ checkValV2List xs tys = true := by
  cases vs with
  | nil => cases h
  | cons x xs =>
    change (checkValV2 x ty && checkValV2List xs tys) = true at h
    exact ⟨x, xs, rfl, Bool.and_eq_true_iff.mp h⟩

theorem struct_of {v : Val} {l : StructLayout} {tys : List MirTy} (h : checkValV2 v (.struct_ l tys) = true) :
    ∃ vs, v = .tuple vs ∧ checkValV2List vs tys = true := by
  cases v with
  | tuple vs => exact ⟨vs, rfl, h⟩
  | boxPtr _ o => cases o <;> cases h
  | optionVal o => cases o <;> cases h
  | _ => cases h

theorem newtype_of {v : Val} {l : StructLayout} {ty : MirTy} (h : checkValV2 v (.struct_ l [ty]) = true) :
    ∃ x, v = .tuple [x] ∧ checkValV2 x ty = true := by
  have ⟨vs, e, h1⟩ := struct_of h
  have ⟨x, xs, e1, hx, h2⟩ := list_cons_of h1
  have e2 := list_nil_of h2
  subst e2 e1 e
  exact ⟨x, rfl, hx⟩

theorem empty_struct_of {v : Val} {l : StructLayout} (h : checkValV2 v (.struct_ l []) = true) : v = .tuple [] := by
  have ⟨vs, e, h1⟩ := struct_of h
  have e1 := list_nil_of h1
  subst e1 e
  rfl

/-- A `Result` holds its `Ok` or its `Err`. -/
theorem result_of {v : Val} {l : AdtEnumLayout} {t0 t1 : MirTy} {l0 l1 : StructLayout}
    (h : checkValV2 v (.adtEnum l [.struct_ l0 [t0], .struct_ l1 [t1]]) = true) :
    (∃ x, v = .adtVal 0 (.tuple [x]) ∧ checkValV2 x t0 = true) ∨ (∃ x, v = .adtVal 1 (.tuple [x]) ∧ checkValV2 x t1 = true) := by
  cases v with
  | adtVal i p => cases i with
    | zero =>
      have ⟨x, e, hx⟩ := newtype_of (v := p) (l := l0) (ty := t0) h
      subst e
      exact .inl ⟨x, rfl, hx⟩
    | succ i => cases i with
      | zero =>
        have ⟨x, e, hx⟩ := newtype_of (v := p) (l := l1) (ty := t1) h
        subst e
        exact .inr ⟨x, rfl, hx⟩
      | succ i => cases h
  | boxPtr _ o => cases o <;> cases h
  | optionVal o => cases o <;> cases h
  | _ => cases h

/-- An unsigned number is below its width's modulus. -/
theorem num_in {v : Val} {w : IntWidth} (h : checkValV2 v (.int w false) = true) : ∃ n, n < intWidthModulus w ∧ v = num w n := by
  have ⟨bits, hv, hT⟩ := checkValV2_int_iff.mp h
  refine ⟨bits.toNat, ?_, ?_⟩
  · rw [← hT, toNat_truncateBits]
    exact Nat.mod_lt _ (by cases w <;> decide)
  · rw [hv]
    unfold num
    rw [ofNat_toNat]

theorem pair_of {v : Val} {l : StructLayout} {s t : MirTy} (h : checkValV2 v (.struct_ l [s, t]) = true) :
    ∃ x y, v = .tuple [x, y] ∧ checkValV2 x s = true ∧ checkValV2 y t = true := by
  have ⟨vs, e, h1⟩ := struct_of h
  have ⟨x, xs, e1, hx, h2⟩ := list_cons_of h1
  have ⟨y, ys, e2, hy, h3⟩ := list_cons_of h2
  have e3 := list_nil_of h3
  subst e3 e2 e1 e
  exact ⟨x, y, rfl, hx, hy⟩

theorem one_arg {v : List Val} {ty : MirTy} (h : checkArgsMatchV2 v [ty] = true) : ∃ x, v = [x] ∧ checkValV2 x ty = true := by
  have ⟨x, r, e, hx, h1⟩ := checkArgsMatchV2_cons_iff.mp h
  have e1 := checkArgsMatchV2_nil_iff.mp h1
  subst e1 e
  exact ⟨x, rfl, hx⟩

theorem two_args {v : List Val} {s t : MirTy} (h : checkArgsMatchV2 v [s, t] = true) :
    ∃ x y, v = [x, y] ∧ checkValV2 x s = true ∧ checkValV2 y t = true := by
  have ⟨x, r, e, hx, h1⟩ := checkArgsMatchV2_cons_iff.mp h
  have ⟨y, e1, hy⟩ := one_arg h1
  subst e1 e
  exact ⟨x, y, rfl, hx, hy⟩

theorem three_args {v : List Val} {s t u : MirTy} (h : checkArgsMatchV2 v [s, t, u] = true) :
    ∃ x y z, v = [x, y, z] ∧ checkValV2 x s = true ∧ checkValV2 y t = true ∧ checkValV2 z u = true := by
  have ⟨x, r, e, hx, h1⟩ := checkArgsMatchV2_cons_iff.mp h
  have ⟨y, z, e1, hy, hz⟩ := two_args h1
  subst e1 e
  exact ⟨x, y, z, rfl, hx, hy, hz⟩

theorem blt_false {a b : Nat} (h : Nat.blt a b = false) : ¬ a < b := fun hL => by
  rw [show Nat.blt a b = true from Nat.ble_eq_true_of_le hL] at h
  cases h

/-! ## From a run to what is claimed of a body -/

theorem ran {ctx : BodyCtx} {q : Query} {post : TerminalOut → Prop} (hB : ctx.HasBody)
    (hA : BodyStaticAdmittedV2 ctx.program ctx.body = true) (hV : ValidEntryArgsV2 ctx.body q)
    (hP : tyListHasRawPtrV2 (List.take ctx.body.argumentCount (List.drop 1 ctx.body.locals)) = false)
    (h : Ends ctx.entryProg (stateV2 (frameV2 ctx.defId 0 0 (initLocalsLoop ctx.body q.args 0 ctx.body.locals)) q.callerMem
      (entryMemoryWithCaller q.callerMem)) post) : ∃ k, execProgV2 ctx.entryProg k q post := by
  have ⟨k, hk⟩ := h
  refine ⟨k, ?_⟩
  unfold execProgV2
  rw [ctx.initStateV2_ok_frameV2 hB hA hV hP]
  exact hk

/-- A run that ends is a run without a fault. -/
theorem sound {p : Program} {q : Query} {post : TerminalOut → Prop} (h : ∃ k, execProgV2 p k q post) : WellFormedV2 p q :=
  have ⟨_, w⟩ := h
  (wellFormed_and_spec_of_execV2_base _ _ _ _ w).1.1

/-- A run that ends in `out`: the function returns that, and always ends. -/
theorem exactly {p : Program} {q : Query} {out : TerminalOut} (h : ∃ k, execProgV2 p k q (fun o => o = out)) :
    SatisfiesPostV2 p q (fun o => o = out) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q out :=
  have ⟨_, w⟩ := h
  have ⟨hPost, hEnds, _, hBeh, hOut⟩ := wellFormed_and_spec_of_execV2_base _ _ _ _ w
  ⟨hPost, hEnds, hOut ▸ hBeh⟩

end Proof

end
