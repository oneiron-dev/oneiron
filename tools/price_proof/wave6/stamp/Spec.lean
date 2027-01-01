module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Result tag 0 means Ok and 1 means Err. Only clean exports publish without a
stamp. Live taint always refuses. Only stale taint depends on the policy. -/
def outcome (err : EnumTy) (k : Nat) (allowed : Bool) : Val :=
  match k with
  | 0 => .adtVal 0 (.tuple [.bool false])
  | 1 => .adtVal 1 (.tuple [.enumVal err 0])
  | _ => if allowed then .adtVal 0 (.tuple [.bool true]) else .adtVal 1 (.tuple [.enumVal err 1])

noncomputable def property (prog : Program) : Prop :=
  ∃ body state err,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::stamp::publish_taint_stamp" ∧
    state.discriminants = [0, 1, 2] ∧ err.discriminants = [0, 1] ∧
    ∀ (k : Nat) (allowed : Bool) (cm : CallerMemory), k < 3 → validCallerMemory cm = true →
      let p := entryProgForBody prog 0
      let q : Query := { args := [.enumVal state k, .bool allowed], callerMem := cm }
      let expected := TerminalOut.returned ⟨outcome err k allowed, cm⟩
      SatisfiesPostV2 p q (fun out => out = expected) ∧ ¬ DivergesV2 p q ∧ BehaviorV2 p q expected

/-- No extra preconditions. -/
noncomputable def specs : SpecsV2 := { safety := fun _ _ => True, property := property }

end Spec

end
