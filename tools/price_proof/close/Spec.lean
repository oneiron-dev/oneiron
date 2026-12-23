module
prelude
public import Trusted.MirSemantics

@[expose] public section

/-!
The end of a hold, `LineCount::closed` in core/core-line/src/hold.rs, for every count, amount and cost it can be given.

The amount leaves held. What is charged enters spent: the cost, but never more than the amount; the whole amount when the cost is
not known. The answer is `NotHeld` if held is less than the amount, `Overflow` if the new spent does not fit 64 bits, and
else the new count. So the end of a hold never raises held plus spent.
-/

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

inductive Answer where
  | ok (held spent : Nat)
  | notHeld
  | overflow

/-- What a hold of `amount` is charged; `none` is a cost that is not known. -/
def charged (amount : Nat) : Option Nat → Nat
  | none => amount
  | some cost => Nat.min cost amount

def answer (held spent amount : Nat) (cost : Option Nat) : Answer :=
  match Nat.ble amount held with
  | false => .notHeld
  | true =>
    match Nat.blt (spent + charged amount cost) (2 ^ 64) with
    | true => .ok (held - amount) (spent + charged amount cost)
    | false => .overflow

/-- The rule itself: the end of a hold charges no more than was held, and never raises held plus spent. -/
def rule : Prop := ∀ (held spent amount : Nat) (cost : Option Nat) (held' spent' : Nat),
  answer held spent amount cost = .ok held' spent' →
    held' + spent' ≤ held + spent ∧ held' = held - amount ∧ spent ≤ spent' ∧ spent' ≤ spent + amount

/-! Below this line: the sentences above, said of the compiled function. -/

/-- A number as a Rust integer without sign: `.i64` stands for `u64`. -/
def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- A `LineCount { held, spent }`. -/
def countVal (held spent : Nat) : Val := .tuple [num .i64 held, num .i64 spent]

/-- An `Option<u64>`. -/
def costVal : Option Nat → Val
  | none => .optionVal none
  | some cost => .optionVal (some (num .i64 cost))

/-- An answer as a Rust `Result<LineCount, CountRefused>`. The errors go by their place in the enum: 0 `OverCap`, 1 `Overflow`,
2 `NotHeld`. -/
def answerVal (errors : EnumTy) : Answer → Val
  | .ok held spent => .adtVal 0 (.tuple [countVal held spent])
  | .notHeld => .adtVal 1 (.tuple [.enumVal errors 2])
  | .overflow => .adtVal 1 (.tuple [.enumVal errors 1])

/-- For all numbers below 2^64, with a cost and without, the function ends, and what it returns is `answer`: no other value, no
panic, no endless run, and the memory of its caller as it was. -/
noncomputable def property (prog : Program) : Prop :=
  (∃ body errors,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::hold::LineCount::closed" ∧ errors.discriminants = [0, 1, 2] ∧
    ∀ (held spent amount : Nat) (cost : Option Nat) (cm : CallerMemory),
      held < 2 ^ 64 → spent < 2 ^ 64 → amount < 2 ^ 64 → (∀ c, cost = some c → c < 2 ^ 64) → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [countVal held spent, num .i64 amount, costVal cost], callerMem := cm }
      let expected := TerminalOut.returned ⟨answerVal errors (answer held spent amount cost), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected) ∧
  rule

/-- `safety` is what a caller must keep to: nothing. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
