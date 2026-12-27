module
prelude
public import Scalar

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

/-- Reduce all four executions against the captured short-circuit branches. -/
theorem answered (a b : Bool) :
    execProg program 12 { args := [.bool a, .bool b] }
      (fun o => o = .returned ⟨.bool (answer a b), ⟨[]⟩⟩) := by
  cases a <;> cases b <;> rfl

end Proof

end
