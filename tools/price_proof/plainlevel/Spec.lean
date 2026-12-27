module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

def num (w : IntWidth) (n : Nat) : Val := .scalar ⟨w, false, BitVec.ofNat 128 n⟩

/-- Tag 0 carries the entire stamped byte (even a reserved one). Tag 1 is
unstamped and falls back to level 2. Tag 2 means unproved: no level. -/
inductive Band where
  | stamped (n : Nat)
  | unstamped
  | unproved

def valid : Band → Prop
  | .stamped n => n < 256
  | _ => True

def input : Band → Val
  | .stamped n => .adtVal 0 (.tuple [num .i8 n])
  | .unstamped => .adtVal 1 (.tuple [])
  | .unproved => .adtVal 2 (.tuple [])

def answer : Band → Val
  | .stamped n => .optionVal (some (num .i8 n))
  | .unstamped => .optionVal (some (num .i8 2))
  | .unproved => .optionVal none

/-- On every input the captured function terminates without panic, returns precisely this
answer and leaves every valid caller memory unchanged. -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::w5_plainlevel::plain_band_level" ∧
    ∀ (b : Band) (cm : CallerMemory), valid b → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [input b], callerMem := cm }
      let expected := TerminalOut.returned ⟨answer b, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
