module
prelude
public import Init.Data.BitVec.Lemmas
public import Spec
public import Init.Data.Nat.Lemmas
public import Init.Data.List.Lemmas
public import Init.Omega
public import Init.Data.List.TakeDrop
public import Init.Data.List.Nat.TakeDrop
public import Anneal.MirWp
public import Anneal.MirWp.V2Memory
public import Anneal.MirWp.V2ReturnMem
public import Anneal.MirWp.V2StepShield

@[expose] public section

/-! What the proofs share: one step of Anneal's model for each kind of statement these functions compile to, the numbers
of Rust as natural numbers, and the arithmetic of the calls into the core library. Written by hand; no line depends on how a
function is compiled. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec


/-! ## Running -/

theorem exec_step {p : Program} {post : TerminalOut → Prop} {k : Nat} {s s' : State}
    (h : evalStepV2 p s = .step s') (rest : execStateV2 p k s' post) : execStateV2 p (k + 1) s post := by
  change (match evalStepV2 p s with
    | .step st' => execOutcomeStateV2 p post (fun _ => False) k st'
    | .done out => post out | .fault _ => False)
  rw [h]; exact rest

theorem exec_done {p : Program} {post : TerminalOut → Prop} {k : Nat} {s : State} {out : TerminalOut}
    (h : evalStepV2 p s = .done out) (hp : post out) : execStateV2 p (k + 1) s post := by
  change (match evalStepV2 p s with
    | .step st' => execOutcomeStateV2 p post (fun _ => False) k st'
    | .done out => post out | .fault _ => False)
  rw [h]; exact hp

/-! ## Values that pass the type check -/

theorem trunc_ofNat {w : IntWidth} {n : Nat} (h : n < intWidthModulus w) :
    truncateBits w (BitVec.ofNat 128 n) = BitVec.ofNat 128 n :=
  truncateBits_ofNat_of_lt w h

theorem scalar_ok {w : IntWidth} {n : Nat} (h : n < intWidthModulus w) :
    checkValV2 (.scalar ⟨w, false, BitVec.ofNat 128 n⟩) (.int w false) = true :=
  checkValV2_int_iff.mpr ⟨_, rfl, trunc_ofNat h⟩

theorem ite_false' {α : Type u} {b : Bool} {t f : α} (h : b = false) : (if b = true then t else f) = f := by
  rw [h]; rfl

/-! ## Statements and calls -/

/-- `_k = op`, for a value that passes the check of its type. -/
theorem use_step {p : Program} {body : Body} {bb : BasicBlock} {d : DefId} {b i k : Nat} {l l1 l2 : List LocalSlot}
    {cm : CallerMemory} {m : MemoryState} {op : Operand} {ty : MirTy} {v : Val} {old : Option Val}
    (hOp : evalOperandToSlotV2 body.locals l m op = .ok (ty, some v, l1, m))
    (hV : checkValV2 v ty = true)
    (hBody : Trusted.MirSemantics.getElem? p.bodies d = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks b = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements i = some (.assign ⟨k, []⟩ (.use op)))
    (hTy : placeStaticTyV2 body.locals ⟨k, []⟩ = some ty)
    (hBeq : MirTy.beq ty ty = true)
    (hSlot : Trusted.MirSemantics.getElem? l1 k = some (.immediate old))
    (hSet : Trusted.MirSemantics.setElem? l1 k (.immediate (some v)) = some l2)
    (hHaz : checkAssignCopyHazardV2 body.locals l m (.local k) ty (.use op) = .ok ()) :
    evalStepV2 p (stateV2 (frameV2 d b i l) cm m) = .step (stateV2 (frameV2 d b (i + 1) l2) cm m) := by
  refine evalStepV2_assign_local hBody hBB hStmt hTy (v := v) (l1 := l1) (m1 := m) ?_
    (writePlaceDestV2_immediate_ok hV hSlot hSet) hHaz
  unfold evalRvalueV2
  dsimp only
  rw [hOp]
  dsimp only
  rw [ite_false' (by rw [hBeq]; rfl)]

/-- `_k = rv`, for an rvalue that leaves the memory as it is. -/
theorem assign_step {p : Program} {body : Body} {bb : BasicBlock} {d : DefId} {b i k : Nat} {l l1 l2 : List LocalSlot}
    {cm : CallerMemory} {m : MemoryState} {rv : Rvalue} {ty : MirTy} {v : Val} {old : Option Val}
    (hRv : evalRvalueV2 body.locals l m ty rv body.vtables = .ok (v, l1, m))
    (hV : checkValV2 v ty = true)
    (hBody : Trusted.MirSemantics.getElem? p.bodies d = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks b = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements i = some (.assign ⟨k, []⟩ rv))
    (hTy : placeStaticTyV2 body.locals ⟨k, []⟩ = some ty)
    (hSlot : Trusted.MirSemantics.getElem? l1 k = some (.immediate old))
    (hSet : Trusted.MirSemantics.setElem? l1 k (.immediate (some v)) = some l2)
    (hHaz : checkAssignCopyHazardV2 body.locals l m (.local k) ty rv = .ok ()) :
    evalStepV2 p (stateV2 (frameV2 d b i l) cm m) = .step (stateV2 (frameV2 d b (i + 1) l2) cm m) :=
  evalStepV2_assign_local hBody hBB hStmt hTy hRv (writePlaceDestV2_immediate_ok hV hSlot hSet) hHaz

theorem variant_eval {bl : List MirTy} {l l1 : List LocalSlot} {m : MemoryState} {vt : List VTableDesc}
    {ops : List Operand} {typed : List (MirTy × Val)} {ty : MirTy} {variants : List MirTy} {lay : LayoutData}
    {sl : StructLayout} {tys : List MirTy} {vi : Nat} {vs : List Val}
    (hVar : adtVariantsV2 ty = some variants) (hLay : layoutOfTyV2 ty = some lay)
    (hAt : Trusted.MirSemantics.getElem? variants vi = some (.struct_ sl tys))
    (hBeq : MirTy.beq ty ty = true)
    (hArgs : evalArgOperandsV2 bl l m ops = .ok (typed, l1, m))
    (hVals : argValues typed = vs) (hTys : typedArgsMatchV2 typed tys = true) (hOk : checkValV2List vs tys = true) :
    evalRvalueV2 bl l m ty (.aggregateAdtEnum ty vi ops) vt = .ok (.adtVal vi (.tuple vs), l1, m) := by
  unfold evalRvalueV2
  dsimp only
  rw [hVar, hLay]
  dsimp only
  rw [hAt]
  dsimp only
  rw [hBeq, ite_false' (by rfl), hArgs]
  dsimp only
  rw [hVals, hTys, hOk]
  rfl

theorem fields_ok {v : Val} {ty : MirTy} {vs : List Val} {tys : List MirTy} (h : checkValV2 v ty = true)
    (hs : checkValV2List vs tys = true) : checkValV2List (v :: vs) (ty :: tys) = true := by
  change (checkValV2 v ty && checkValV2List vs tys) = true
  rw [h, hs]; rfl

/-! ## Runs of any length -/

def Ends (p : Program) (s : State) (post : TerminalOut → Prop) : Prop := ∃ k, execStateV2 p k s post

theorem Ends.step {p : Program} {post : TerminalOut → Prop} {s s' : State} (h : evalStepV2 p s = .step s')
    (rest : Ends p s' post) : Ends p s post :=
  have ⟨k, hk⟩ := rest
  ⟨k + 1, exec_step h hk⟩

theorem Ends.done {p : Program} {post : TerminalOut → Prop} {s : State} {out : TerminalOut}
    (h : evalStepV2 p s = .done out) (hp : post out) : Ends p s post := ⟨1, exec_done h hp⟩

/-! ## Numbers -/

theorem num_ok {w : IntWidth} {n : Nat} (h : n < intWidthModulus w) : checkValV2 (num w n) (.int w false) = true :=
  scalar_ok h

theorem modulus_le (w : IntWidth) : intWidthModulus w ≤ 2 ^ 128 := by cases w <;> decide

theorem num_bits {w : IntWidth} {n : Nat} (h : n < intWidthModulus w) :
    (truncateBits w (BitVec.ofNat 128 n)).toNat = n := by
  rw [trunc_ofNat h]
  exact Nat.mod_eq_of_lt (Nat.lt_of_lt_of_le h (modulus_le w))

theorem num_int {w : IntWidth} {n : Nat} (h : n < intWidthModulus w) :
    decodeScalar ⟨w, false, BitVec.ofNat 128 n⟩ = Int.ofNat n := by
  unfold decodeScalar
  dsimp only
  rw [num_bits h]
  rfl

theorem widthBeq (w : IntWidth) : IntWidth.beq w w = true := by cases w <;> rfl

theorem num_eq {w : IntWidth} {n c : Nat} (hn : n < intWidthModulus w) (hc : c < intWidthModulus w) :
    evalBinOp .eq (num w n) (num w c) = .ok (.bool (Nat.beq n c)) := by
  unfold evalBinOp num
  dsimp only
  rw [num_int hn, num_int hc, widthBeq w]
  have hb : (Int.ofNat n == Int.ofNat c) = Nat.beq n c := by
    cases hN : Nat.beq n c with
    | true => rw [Nat.eq_of_beq_eq_true hN]; exact beq_self_eq_true _
    | false =>
      exact beq_eq_false_iff_ne.mpr (fun hE => by
        have := Int.ofNat.inj hE
        subst this
        rw [Nat.beq_refl] at hN
        cases hN)
  change (Except.ok (Val.bool (Int.ofNat n == Int.ofNat c)) : Except FaultKind Val) = _
  rw [hb]

theorem num_gt {w : IntWidth} {n c : Nat} (hn : n < intWidthModulus w) (hc : c < intWidthModulus w) :
    evalBinOp .gt (num w n) (num w c) = .ok (.bool (decide (c < n))) := by
  unfold evalBinOp num
  dsimp only
  rw [num_int hn, num_int hc, widthBeq w]
  change (Except.ok (Val.bool (decide (Int.ofNat n > Int.ofNat c))) : Except FaultKind Val) = _
  have hb : decide (Int.ofNat n > Int.ofNat c) = decide (c < n) := by
    apply Bool.eq_iff_iff.mpr
    rw [decide_eq_true_iff, decide_eq_true_iff]
    exact Int.ofNat_lt
  rw [hb]

theorem num_le {w : IntWidth} {n c : Nat} (hn : n < intWidthModulus w) (hc : c < intWidthModulus w) :
    evalBinOp .le (num w n) (num w c) = .ok (.bool (decide (n ≤ c))) := by
  unfold evalBinOp num
  dsimp only
  rw [num_int hn, num_int hc, widthBeq w]
  change (Except.ok (Val.bool (decide (Int.ofNat n ≤ Int.ofNat c))) : Except FaultKind Val) = _
  have hb : decide (Int.ofNat n ≤ Int.ofNat c) = decide (n ≤ c) := by
    apply Bool.eq_iff_iff.mpr
    rw [decide_eq_true_iff, decide_eq_true_iff]
    exact Int.ofNat_le
  rw [hb]

/-- The comparisons of Rust. -/
inductive Comparison : BinOp → Prop where
  | eq : Comparison .eq
  | ne : Comparison .ne
  | lt : Comparison .lt
  | le : Comparison .le
  | gt : Comparison .gt
  | ge : Comparison .ge

theorem bin_eval {bl : List MirTy} {l l1 l2 : List LocalSlot} {m : MemoryState} {vt : List VTableDesc} {a b : Operand}
    {op : BinOp} {x y v : Val} (hop : Comparison op) (hA : evalPrimitiveOperandV2 bl l m a = .ok (x, l1, m))
    (hB : evalPrimitiveOperandV2 bl l1 m b = .ok (y, l2, m)) (hV : evalBinOp op x y = .ok v) :
    evalRvalueV2 bl l m .bool (.binaryOp op a b) vt = .ok (v, l2, m) := by
  cases hop <;>
    (unfold evalRvalueV2
     dsimp only
     rw [hA]
     dsimp only
     rw [hB]
     dsimp only
     rw [hV])

/-- `x as T`, for a number that fits `T`. -/
theorem cast_eval {bl : List MirTy} {l l1 : List LocalSlot} {m : MemoryState} {vt : List VTableDesc} {op : Operand}
    {w w' : IntWidth} {n : Nat} (hn : n < intWidthModulus w) (hn' : n < intWidthModulus w')
    (hOp : evalOperandToSlotV2 bl l m op = .ok (.int w false, some (num w n), l1, m))
    (hBeq : MirTy.beq (.int w' false) (.int w' false) = true) :
    evalRvalueV2 bl l m (.int w' false) (.cast .intToInt op (.int w' false)) vt = .ok (num w' n, l1, m) := by
  have hBits : intLikeBits (num w n) = some n := by
    change some (truncateBits w (BitVec.ofNat 128 n)).toNat = some n
    rw [num_bits hn]
  have hC : evalIntToIntCast (num w n) (.int w' false) = .ok (num w' n) := by
    unfold evalIntToIntCast
    rw [hBits]
    dsimp only
    rw [trunc_ofNat hn']
    rfl
  unfold evalRvalueV2
  dsimp only
  rw [hOp]
  dsimp only
  rw [hBeq, ite_false' (by rfl), hC]

/-- `_k = f(args)` for a core call that leaves the memory as it is. -/
theorem core_step {p : Program} {body : Body} {bb : BasicBlock} {d : DefId} {b i k t : Nat} {l l1 l2 : List LocalSlot}
    {cm : CallerMemory} {m : MemoryState} {uw : UnwindAction} {old : Option Val} {op : CoreCallOp} {args : List Operand}
    {typed : List (MirTy × Val)} {ty : MirTy} {v : Val}
    (hCall : execCoreCallOpWithMemOutcome m op typed ty = .ok v m) (hOk : checkValV2 v ty = true)
    (hArgs : evalArgOperandsV2 body.locals l m args = .ok (typed, l1, m))
    (hBody : Trusted.MirSemantics.getElem? p.bodies d = some body)
    (hBB : Trusted.MirSemantics.getElem? body.basicBlocks b = some bb)
    (hStmt : Trusted.MirSemantics.getElem? bb.statements i = none)
    (hLen : Nat.beq i bb.statements.length = true)
    (hTerm : bb.terminator = .coreCall op args ⟨k, []⟩ (some t) uw)
    (hTy : Trusted.MirSemantics.getElem? body.locals k = some ty)
    (hSlot : Trusted.MirSemantics.getElem? l1 k = some (.immediate old))
    (hSet : Trusted.MirSemantics.setElem? l1 k (.immediate (some v)) = some l2)
    (hRes : resolvePlaceDestV2 body.locals l1 m ⟨k, []⟩ ty = .ok (.local k))
    (hAdm : coreCallOperandsAdmittedV2 l op args ⟨k, []⟩ = true)
    (hVt : execCoreCallOpWithVTablesOutcome body.vtables m op typed ty = execCoreCallOpWithMemOutcome m op typed ty) :
    evalStepV2 p (stateV2 (frameV2 d b i l) cm m) = .step (stateV2 (frameV2 d t 0 l2) cm m) :=
  evalStepV2_coreCall_ok (callers := []) (f := frameV2 d b i l) (hBody : activeFrameBody p (frameV2 d b i l) = some body)
    hBB hStmt hLen hTerm rfl hTy hArgs hCall
    (by unfold writePlaceV2; rw [hRes]; exact writePlaceDestV2_immediate_ok hOk hSlot hSet) hAdm hVt

theorem pos_of_beq {n : Nat} (h : Nat.beq n 0 = false) : 0 < n := by
  cases n with
  | zero => cases h
  | succ n => exact Nat.succ_pos n

theorem ofNat_toNat (x : BitVec 128) : BitVec.ofNat 128 x.toNat = x := by
  have h : (BitVec.ofNat 128 x.toNat).toNat = x.toNat := Nat.mod_eq_of_lt x.isLt
  revert h
  generalize BitVec.ofNat 128 x.toNat = y
  cases x with | ofFin fx => cases y with | ofFin fy =>
  intro h
  exact congrArg BitVec.ofFin (Fin.eq_of_val_eq h)

/-- A `u64` argument is a number below 2^64. -/
theorem num_of {v : Val} (h : checkValV2 v (.int .i64 false) = true) : ∃ n, n < intWidthModulus .i64 ∧ v = num .i64 n := by
  have ⟨bits, hv, hT⟩ := checkValV2_int_iff.mp h
  refine ⟨bits.toNat, ?_, ?_⟩
  · rw [← hT, toNat_truncateBits]
    exact Nat.mod_lt _ (by decide)
  · rw [hv]
    unfold num
    rw [ofNat_toNat]

theorem bne_self_eq_false' {x : BitVec 128} : (x != x) = false := bne_self_eq_false x

theorem product_lt {a b : Nat} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) : a * b < 2 ^ 128 := by
  have h1 : a * b ≤ a * 2 ^ 64 := Nat.mul_le_mul_left a (Nat.le_of_lt hb)
  have h2 : a * 2 ^ 64 < 2 ^ 64 * 2 ^ 64 := Nat.mul_lt_mul_of_pos_right ha (by decide)
  rw [show (2 : Nat) ^ 128 = 2 ^ 64 * 2 ^ 64 from by decide]
  omega

theorem bv_ofInt {n : Nat} (h : n < 2 ^ 128) : bvOfInt 128 (Int.ofNat n) = BitVec.ofNat 128 n := by
  unfold bvOfInt
  change BitVec.ofNat 128 (n % 2 ^ 128) = BitVec.ofNat 128 n
  rw [Nat.mod_eq_of_lt h]

/-- A result that fits its type comes back whole. -/
theorem fits {w : IntWidth} {n : Nat} (hw : n < intWidthModulus w) :
    truncateScalarWithHostOverflow w false (Int.ofNat n) = .ok (⟨w, false, BitVec.ofNat 128 n⟩, false) := by
  have h : n < 2 ^ 128 := Nat.lt_of_lt_of_le hw (modulus_le w)
  have hO : intHostOverflow false (Int.ofNat n) = false := by
    unfold intHostOverflow
    have h1 : decide (Int.ofNat n < 0) = false := decide_eq_false (fun h => by cases h)
    have h2 : decide (Int.ofNat n ≥ HPow.hPow (2 : Int) 128) = false := by
      apply decide_eq_false
      have h3 : HPow.hPow (2 : Int) 128 = Int.ofNat (2 ^ 128) := by decide
      rw [h3]
      exact fun hLe => absurd (Int.ofNat_le.mp hLe) (Nat.not_le_of_lt h)
    rw [ite_false' (by rfl), h1, h2]
    rfl
  unfold truncateScalarWithHostOverflow truncateScalar
  dsimp only
  rw [ite_false' (by rfl), bv_ofInt h, trunc_ofNat hw]
  dsimp only
  rw [hO, bne_self_eq_false']
  rfl

/-- A result that does not fit is reported. -/
theorem does_not_fit {w : IntWidth} {n : Nat} (hw : ¬ n < intWidthModulus w) (h : n < 2 ^ 128) :
    ∃ s, truncateScalarWithHostOverflow w false (Int.ofNat n) = .ok (s, true) := by
  have hB : (truncateBits w (BitVec.ofNat 128 n) != BitVec.ofNat 128 n) = true := by
    apply bne_iff_ne.mpr
    intro hE
    have hN := congrArg BitVec.toNat hE
    rw [toNat_truncateBits, show (BitVec.ofNat 128 n).toNat = n from Nat.mod_eq_of_lt h] at hN
    exact hw (hN ▸ Nat.mod_lt n (by cases w <;> decide))
  refine ⟨⟨w, false, truncateBits w (BitVec.ofNat 128 n)⟩, ?_⟩
  unfold truncateScalarWithHostOverflow truncateScalar
  dsimp only
  rw [ite_false' (by rfl), bv_ofInt h]
  dsimp only
  rw [hB, Bool.or_true]

/-- The product of two 64-bit numbers always fits 128 bits: the function's first `Overflow` can never happen. -/
theorem mul_call {m : MemoryState} {a b : Nat} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) :
    execCoreCallOpWithMemOutcome m (.numCheckedMul .i128 false) [(.int .i128 false, num .i128 a), (.int .i128 false, num .i128 b)]
      (.option (.int .i128 false)) = .ok (.optionVal (some (num .i128 (a * b)))) m := by
  have hE : execCoreContractOpInfallible m (.numCheckedMul .i128 false)
      [(.int .i128 false, num .i128 a), (.int .i128 false, num .i128 b)] (.option (.int .i128 false)) =
      .ok (.optionVal (some (num .i128 (a * b))), m) := by
    have hA : a < intWidthModulus .i128 := Nat.lt_trans ha (by decide)
    have hB : b < intWidthModulus .i128 := Nat.lt_trans hb (by decide)
    change execCheckedArith .mul .i128 false ⟨.i128, false, BitVec.ofNat 128 a⟩ ⟨.i128, false, BitVec.ofNat 128 b⟩ m = _
    unfold execCheckedArith
    dsimp only
    rw [num_int hA, num_int hB, show Int.ofNat a * Int.ofNat b = Int.ofNat (a * b) from rfl, fits (w := .i128) (product_lt ha hb)]
    rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numCheckedMul .i128 false) _ _) = _
  rw [hE]
  rfl

theorem sum_lt {a b : Nat} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) : a + b < 2 ^ 128 :=
  Nat.lt_of_lt_of_le (Nat.add_lt_add ha hb) (by decide)

theorem add_call {m : MemoryState} {a b : Nat} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) (h : a + b < 2 ^ 64) :
    execCoreCallOpWithMemOutcome m (.numCheckedAdd .i64 false) [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)]
      (.option (.int .i64 false)) = .ok (.optionVal (some (num .i64 (a + b)))) m := by
  have hE : execCoreContractOpInfallible m (.numCheckedAdd .i64 false)
      [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)] (.option (.int .i64 false)) =
      .ok (.optionVal (some (num .i64 (a + b))), m) := by
    change execCheckedArith .add .i64 false ⟨.i64, false, BitVec.ofNat 128 a⟩ ⟨.i64, false, BitVec.ofNat 128 b⟩ m = _
    unfold execCheckedArith
    dsimp only
    rw [num_int (w := .i64) ha, num_int (w := .i64) hb, show Int.ofNat a + Int.ofNat b = Int.ofNat (a + b) from rfl,
      fits (w := .i64) h]
    rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numCheckedAdd .i64 false) _ _) = _
  rw [hE]
  rfl

theorem add_call_none {m : MemoryState} {a b : Nat} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) (h : ¬ a + b < 2 ^ 64) :
    execCoreCallOpWithMemOutcome m (.numCheckedAdd .i64 false) [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)]
      (.option (.int .i64 false)) = .ok (.optionVal none) m := by
  have hE : execCoreContractOpInfallible m (.numCheckedAdd .i64 false)
      [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)] (.option (.int .i64 false)) =
      .ok (.optionVal none, m) := by
    have ⟨s, hS⟩ := does_not_fit (w := .i64) h (sum_lt ha hb)
    change execCheckedArith .add .i64 false ⟨.i64, false, BitVec.ofNat 128 a⟩ ⟨.i64, false, BitVec.ofNat 128 b⟩ m = _
    unfold execCheckedArith
    dsimp only
    rw [num_int (w := .i64) ha, num_int (w := .i64) hb, show Int.ofNat a + Int.ofNat b = Int.ofNat (a + b) from rfl, hS]
    rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numCheckedAdd .i64 false) _ _) = _
  rw [hE]
  rfl

/-- `saturating_sub` is the subtraction of the natural numbers: it stops at 0. -/
theorem sub_call {m : MemoryState} {a b : Nat} (ha : a < 2 ^ 64) (hb : b < 2 ^ 64) :
    execCoreCallOpWithMemOutcome m (.numSaturatingSub .i64 false) [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)]
      (.int .i64 false) = .ok (num .i64 (a - b)) m := by
  have hS : saturateScalar .i64 false (Int.ofNat a - Int.ofNat b) = .ok ⟨.i64, false, BitVec.ofNat 128 (a - b)⟩ := by
    unfold saturateScalar
    cases Nat.lt_or_ge a b with
    | inr h =>
      rw [show Int.ofNat a - Int.ofNat b = Int.ofNat (a - b) from (Int.ofNat_sub h).symm,
        fits (w := .i64) (Nat.lt_of_le_of_lt (Nat.sub_le a b) ha)]
      rfl
    | inl h =>
      have hN : Int.ofNat a - Int.ofNat b < 0 := by
        have := Int.ofNat_lt.mpr h
        exact Int.sub_neg_of_lt this
      have hO : intHostOverflow false (Int.ofNat a - Int.ofNat b) = true := by
        unfold intHostOverflow
        rw [ite_false' (by rfl), decide_eq_true hN]
        rfl
      unfold truncateScalarWithHostOverflow truncateScalar
      dsimp only
      rw [ite_false' (by rfl)]
      dsimp only
      rw [hO, Bool.true_or, decide_eq_true hN, Nat.sub_eq_zero_of_le (Nat.le_of_lt h)]
      rfl
  have hE : execCoreContractOpInfallible m (.numSaturatingSub .i64 false)
      [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)] (.int .i64 false) = .ok (num .i64 (a - b), m) := by
    change (match saturateScalar .i64 false (decodeScalar ⟨.i64, false, BitVec.ofNat 128 a⟩ - decodeScalar ⟨.i64, false, BitVec.ofNat 128 b⟩) with
      | .error k => (.error k : Except FaultKind (Val × MemoryState))
      | .ok sv => .ok (.scalar sv, m)) = _
    rw [num_int (w := .i64) ha, num_int (w := .i64) hb, hS]
    rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numSaturatingSub .i64 false) _ _) = _
  rw [hE]
  rfl

/-- A difference below zero is reported. -/
theorem is_negative {a b : Nat} (h : a < b) :
    ∃ sv, truncateScalarWithHostOverflow .i64 false (Int.ofNat a - Int.ofNat b) = .ok (sv, true) := by
  have hNeg : decide (Int.ofNat a - Int.ofNat b < 0) = true := by
    apply decide_eq_true
    change (a : Int) - (b : Int) < 0
    omega
  refine ⟨⟨.i64, false, truncateBits .i64 (bvOfInt 128 (Int.ofNat a - Int.ofNat b))⟩, ?_⟩
  unfold truncateScalarWithHostOverflow truncateScalar
  dsimp only
  rw [ite_false' (by rfl)]
  dsimp only
  unfold intHostOverflow
  rw [ite_false' (by rfl), hNeg]
  rfl

theorem checked_sub_call {m : MemoryState} {a b : Nat} (ha : a < intWidthModulus .i64) (hb : b < intWidthModulus .i64) (h : b ≤ a) :
    execCoreCallOpWithMemOutcome m (.numCheckedSub .i64 false) [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)]
      (.option (.int .i64 false)) = .ok (.optionVal (some (num .i64 (a - b)))) m := by
  have hE : execCoreContractOpInfallible m (.numCheckedSub .i64 false)
      [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)] (.option (.int .i64 false)) =
      .ok (.optionVal (some (num .i64 (a - b))), m) := by
    change execCheckedArith .sub .i64 false ⟨.i64, false, BitVec.ofNat 128 a⟩ ⟨.i64, false, BitVec.ofNat 128 b⟩ m = _
    unfold execCheckedArith
    dsimp only
    rw [num_int ha, num_int hb, show Int.ofNat a - Int.ofNat b = Int.ofNat (a - b) from (Int.ofNat_sub h).symm,
      fits (w := .i64) (Nat.lt_of_le_of_lt (Nat.sub_le a b) ha)]
    rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numCheckedSub .i64 false) _ _) = _
  rw [hE]
  rfl

theorem checked_sub_call_none {m : MemoryState} {a b : Nat} (ha : a < intWidthModulus .i64) (hb : b < intWidthModulus .i64) (h : a < b) :
    execCoreCallOpWithMemOutcome m (.numCheckedSub .i64 false) [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)]
      (.option (.int .i64 false)) = .ok (.optionVal none) m := by
  have hE : execCoreContractOpInfallible m (.numCheckedSub .i64 false)
      [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)] (.option (.int .i64 false)) = .ok (.optionVal none, m) := by
    change execCheckedArith .sub .i64 false ⟨.i64, false, BitVec.ofNat 128 a⟩ ⟨.i64, false, BitVec.ofNat 128 b⟩ m = _
    unfold execCheckedArith
    dsimp only
    have ⟨sv, hO⟩ := is_negative h
    rw [num_int ha, num_int hb, hO]
    rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.numCheckedSub .i64 false) _ _) = _
  rw [hE]
  rfl

theorem min_call {m : MemoryState} {a b : Nat} (ha : a < intWidthModulus .i64) (hb : b < intWidthModulus .i64) :
    execCoreCallOpWithMemOutcome m (.cmpMin .i64 false) [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)]
      (.int .i64 false) = .ok (num .i64 (Nat.min a b)) m := by
  have hE : execCoreContractOpInfallible m (.cmpMin .i64 false)
      [(.int .i64 false, num .i64 a), (.int .i64 false, num .i64 b)] (.int .i64 false) = .ok (num .i64 (Nat.min a b), m) := by
    change (if decide (decodeScalar ⟨.i64, false, BitVec.ofNat 128 a⟩ ≤ decodeScalar ⟨.i64, false, BitVec.ofNat 128 b⟩) then
      Except.ok (Val.scalar ⟨.i64, false, BitVec.ofNat 128 a⟩, m) else Except.ok (Val.scalar ⟨.i64, false, BitVec.ofNat 128 b⟩, m)) = _
    rw [num_int ha, num_int hb]
    cases Nat.lt_or_ge b a with
    | inl h =>
      rw [show decide (Int.ofNat a ≤ Int.ofNat b) = false from decide_eq_false (fun hL => absurd (Int.ofNat_le.mp hL) (Nat.not_le_of_lt h)),
        show Nat.min a b = b from Nat.min_eq_right (Nat.le_of_lt h)]
      rfl
    | inr h =>
      rw [show decide (Int.ofNat a ≤ Int.ofNat b) = true from decide_eq_true (Int.ofNat_le.mpr h),
        show Nat.min a b = a from Nat.min_eq_left h]
      rfl
  change CoreCallOutcome.ofExcept (execCoreContractOpInfallible m (.cmpMin .i64 false) _ _) = _
  rw [hE]
  rfl

theorem widen_call {m : MemoryState} {n : Nat} (h : n < intWidthModulus .i64) (h' : n < intWidthModulus .i128) :
    execCoreCallOpWithMemOutcome m (.intFromWiden .i64 false .i128 false) [(.int .i64 false, num .i64 n)]
      (.int .i128 false) = .ok (num .i128 n) m := by
  have hWf : (⟨.i64, false, BitVec.ofNat 128 n⟩ : ScalarVal).wf = true := by
    unfold ScalarVal.wf
    rw [trunc_ofNat h]
    exact beq_self_eq_true _
  have hC : evalIntToIntCast (num .i64 n) (.int .i128 false) = .ok (num .i128 n) := by
    unfold evalIntToIntCast
    rw [show intLikeBits (num .i64 n) = some n from congrArg some (num_bits h)]
    dsimp only
    rw [trunc_ofNat h']
    rfl
  have hE : execCoreCallOp m (.intFromWiden .i64 false .i128 false) [(.int .i64 false, num .i64 n)] (.int .i128 false) =
      .ok (num .i128 n) := by
    unfold execCoreCallOp
    dsimp only [num] at hC ⊢
    rw [hWf, ite_false' (by rfl), hC]
  unfold execCoreCallOpWithMemOutcome
  dsimp only [execAllocCoreCallOutcome]
  unfold execCoreCallWithMemOutcome
  dsimp only
  rw [hE]
  rfl

end Proof

end
