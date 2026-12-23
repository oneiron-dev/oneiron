module
prelude
public import Trusted.MirSemantics

@[expose] public section

/-!
A new hold, `LineCount::with_hold` in core/core-line/src/hold.rs, for every count, amount and cap it can be given.

It fits when held, spent and the amount together do not pass the cap. A line with no cap is never refused for a cap.
The answer is `OverCap` if it does not fit, `Overflow` if the new held does not fit 64 bits, and else the count with the amount
in held. So a hold never takes held plus spent past the cap.
-/

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

inductive Answer where
  | ok (held spent : Nat)
  | overCap
  | overflow

/-- Whether the amount fits the cap; `none` is a line with no cap. -/
def fitsCap (held spent amount : Nat) : Option Nat → Bool
  | none => true
  | some cap => Nat.ble (held + spent + amount) cap

def answer (held spent amount : Nat) (cap : Option Nat) : Answer :=
  match fitsCap held spent amount cap with
  | false => .overCap
  | true =>
    match Nat.blt (held + amount) (2 ^ 64) with
    | true => .ok (held + amount) spent
    | false => .overflow

/-- The rule itself: after a hold under a cap, held plus spent is within the cap, and only held has changed. -/
def rule : Prop := ∀ held spent amount cap held' spent' : Nat,
  answer held spent amount (some cap) = .ok held' spent' → held' + spent' ≤ cap ∧ held' = held + amount ∧ spent' = spent

/-- And under a cap `Overflow` is never the answer. -/
def oneRefusal : Prop := ∀ held spent amount cap : Nat, cap < 2 ^ 64 → answer held spent amount (some cap) ≠ .overflow

/-! Below this line: the sentences above, said of the compiled function. -/

/-- A number as a Rust integer without sign: `.i64` stands for `u64`. -/
def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- A `LineCount { held, spent }`. -/
def countVal (held spent : Nat) : Val := .tuple [num .i64 held, num .i64 spent]

/-- `Cap::Uncapped`, or `Cap::AtMost(cap)`. -/
def capVal : Option Nat → Val
  | none => .adtVal 0 (.tuple [])
  | some cap => .adtVal 1 (.tuple [num .i64 cap])

/-- An answer as a Rust `Result<LineCount, CountRefused>`. The errors go by their place in the enum: 0 `OverCap`, 1 `Overflow`,
2 `NotHeld`. -/
def answerVal (errors : EnumTy) : Answer → Val
  | .ok held spent => .adtVal 0 (.tuple [countVal held spent])
  | .overCap => .adtVal 1 (.tuple [.enumVal errors 0])
  | .overflow => .adtVal 1 (.tuple [.enumVal errors 1])

/-- For all numbers below 2^64, with a cap and without, the function ends, and what it returns is `answer`: no other value, no
panic, no endless run, and the memory of its caller as it was. -/
noncomputable def property (prog : Program) : Prop :=
  (∃ body errors,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::hold::LineCount::with_hold" ∧ errors.discriminants = [0, 1, 2] ∧
    ∀ (held spent amount : Nat) (cap : Option Nat) (cm : CallerMemory),
      held < 2 ^ 64 → spent < 2 ^ 64 → amount < 2 ^ 64 → (∀ c, cap = some c → c < 2 ^ 64) → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [countVal held spent, num .i64 amount, capVal cap], callerMem := cm }
      let expected := TerminalOut.returned ⟨answerVal errors (answer held spent amount cap), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected) ∧
  rule ∧ oneRefusal

/-- `safety` is what a caller must keep to: nothing. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
