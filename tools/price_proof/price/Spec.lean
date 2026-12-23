module
prelude
public import Trusted.MirSemantics

@[expose] public section

/-!
The price of `checked_ceiling` in core/core-gate-read/src/quote.rs, for every input it can be given.

The exact price is the duration in whole quanta, rounded up, times the units a quantum costs, in whole Line units, rounded up.
The answer is `ZeroInput` if an input is 0, `Overflow` if the exact price does not fit 64 bits, and else the exact price.
-/

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- `a / b`, rounded up. The natural numbers have no largest one, so nothing here can overflow. -/
def ceilDiv (a b : Nat) : Nat := (a + (b - 1)) / b

/-- The exact price. -/
def price (duration quantum units divisor : Nat) : Nat := ceilDiv (ceilDiv duration quantum * units) divisor

inductive Answer where
  | ok (price : Nat)
  | zeroInput
  | overflow

def answer (duration quantum units divisor : Nat) : Answer :=
  match Nat.beq duration 0 || Nat.beq quantum 0 || Nat.beq units 0 || Nat.beq divisor 0 with
  | true => .zeroInput
  | false =>
    match Nat.blt (price duration quantum units divisor) (2 ^ 64) with
    | true => .ok (price duration quantum units divisor)
    | false => .overflow

/-! Below this line: the sentence above, said of the compiled function. -/

/-- A number as a Rust integer without sign: `.i64` stands for `u64`. -/
def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- An answer as a Rust `Result<u64, CeilingError>`. The errors go by their place in the enum: 0 `ZeroInput`, 1 `Overflow`. -/
def answerVal (errors : EnumTy) : Answer → Val
  | .ok n => .adtVal 0 (.tuple [num .i64 n])
  | .zeroInput => .adtVal 1 (.tuple [.enumVal errors 0])
  | .overflow => .adtVal 1 (.tuple [.enumVal errors 1])

/-- For every four numbers below 2^64, the function ends, and what it returns is `answer`: no other value, no panic, no
endless run, and the memory of its caller as it was. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body errors,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::quote::checked_ceiling" ∧ errors.discriminants = [0, 1] ∧
    ∀ (duration quantum units divisor : Nat) (cm : CallerMemory),
      duration < 2 ^ 64 → quantum < 2 ^ 64 → units < 2 ^ 64 → divisor < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i64 duration, num .i64 quantum, num .i64 units, num .i64 divisor], callerMem := cm }
      let expected := TerminalOut.returned ⟨answerVal errors (answer duration quantum units divisor), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- `safety` is what a caller must keep to: nothing. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
