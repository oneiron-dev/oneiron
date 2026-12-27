module
prelude
public import Scalar

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

set_option maxHeartbeats 2000000 in
theorem answered (reaped empty alive : Bool) :
    execProg program 16 { args := [.bool reaped, .bool empty, .bool alive] }
      (fun o => o = .returned ⟨.bool (complete reaped empty alive), ⟨[]⟩⟩) := by
  cases reaped <;> cases empty <;> cases alive <;> rfl

end Proof

end
