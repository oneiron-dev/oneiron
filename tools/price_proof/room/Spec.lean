module
prelude
public import Trusted.MirSemantics

@[expose] public section

/-!
The room of `checked_room` in core/core-gate-read/src/quote.rs, for every input it can be given.

The room is what the cap leaves after what is settled and what is held, and 0 when they pass the cap.
The answer is `Overflow` if settled and held together do not fit 64 bits, and else the room.
-/

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

inductive Answer where
  | ok (room : Nat)
  | overflow

/-- The subtraction of the natural numbers stops at 0. -/
def answer (cap settled live : Nat) : Answer :=
  match Nat.blt (settled + live) (2 ^ 64) with
  | true => .ok (cap - (settled + live))
  | false => .overflow

/-! Below this line: the sentence above, said of the compiled function. -/

/-- A number as a Rust integer without sign: `.i64` stands for `u64`. -/
def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- An answer as a Rust `Result<u64, CeilingError>`. The errors go by their place in the enum: 0 `ZeroInput`, 1 `Overflow`. -/
def answerVal (errors : EnumTy) : Answer → Val
  | .ok n => .adtVal 0 (.tuple [num .i64 n])
  | .overflow => .adtVal 1 (.tuple [.enumVal errors 1])

/-- For every three numbers below 2^64, the function ends, and what it returns is `answer`: no other value, no panic, no
endless run, and the memory of its caller as it was. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body errors,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::quote::checked_room" ∧ errors.discriminants = [0, 1] ∧
    ∀ (cap settled live : Nat) (cm : CallerMemory),
      cap < 2 ^ 64 → settled < 2 ^ 64 → live < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i64 cap, num .i64 settled, num .i64 live], callerMem := cm }
      let expected := TerminalOut.returned ⟨answerVal errors (answer cap settled live), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- `safety` is what a caller must keep to: nothing. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
