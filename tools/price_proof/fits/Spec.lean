module
prelude
public import Trusted.MirSemantics

@[expose] public section

/-!
Whether a price fits the room, `fits_room` in core/core-gate-read/src/quote.rs, for every input it can be given.

It fits when what is settled, what is held and the price together do not pass the cap.
The answer is `Overflow` if the three together do not fit 64 bits, and else whether they fit the cap.
-/

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

inductive Answer where
  | ok (fits : Bool)
  | overflow

def answer (upper cap settled live : Nat) : Answer :=
  match Nat.blt (settled + live + upper) (2 ^ 64) with
  | true => .ok (Nat.ble (settled + live + upper) cap)
  | false => .overflow

/-! Below this line: the sentence above, said of the compiled function. -/

/-- A number as a Rust integer without sign: `.i64` stands for `u64`. -/
def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- An answer as a Rust `Result<bool, CeilingError>`. The errors go by their place in the enum: 0 `ZeroInput`, 1 `Overflow`. -/
def answerVal (errors : EnumTy) : Answer → Val
  | .ok fits => .adtVal 0 (.tuple [.bool fits])
  | .overflow => .adtVal 1 (.tuple [.enumVal errors 1])

/-- For every four numbers below 2^64, the function ends, and what it returns is `answer`: no other value, no panic, no
endless run, and the memory of its caller as it was. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body errors,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::quote::fits_room" ∧ errors.discriminants = [0, 1] ∧
    ∀ (upper cap settled live : Nat) (cm : CallerMemory),
      upper < 2 ^ 64 → cap < 2 ^ 64 → settled < 2 ^ 64 → live < 2 ^ 64 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [num .i64 upper, num .i64 cap, num .i64 settled, num .i64 live], callerMem := cm }
      let expected := TerminalOut.returned ⟨answerVal errors (answer upper cap settled live), cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- `safety` is what a caller must keep to: nothing. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
