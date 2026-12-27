module
prelude
public import Scalar

@[expose] public section

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

set_option maxHeartbeats 4000000 in
theorem answered (suspended booked cancelled attempted : Bool) :
    execProg program 18 { args := [.bool suspended, .bool booked, .bool cancelled, .bool attempted] }
      (fun o => o = .returned ⟨.bool (needsProbe suspended booked cancelled attempted), ⟨[]⟩⟩) := by
  cases suspended <;> cases booked <;> cases cancelled <;> cases attempted <;> rfl

end Proof

end
