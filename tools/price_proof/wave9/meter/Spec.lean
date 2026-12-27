module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec
open Trusted.MirAst Trusted.MirSemantics

/-- Probe exactly when there is no suspension, booking, cancellation or active attempt. -/
def needsProbe (suspended booked cancelled attempted : Bool) : Bool :=
  !(suspended || booked || cancelled || attempted)

/-- Termination, exact output and unchanged empty memory (scalar profile). -/
noncomputable def property (prog : Program) : Prop :=
  ∃ body,
    Trusted.MirSemantics.getElem? prog.bodies 0 = some body ∧
    body.identity = "rust-path-v1::meter::should_probe_meter_shortage" ∧
    ∀ (suspended booked cancelled attempted : Bool),
      let p := entryProgForBody prog 0
      let q : Query := { args := [.bool suspended, .bool booked, .bool cancelled, .bool attempted] }
      let expected := TerminalOut.returned ⟨.bool (needsProbe suspended booked cancelled attempted), ⟨[]⟩⟩
      SatisfiesPost p q (fun out => out = expected) ∧ ¬ Diverges p q ∧ Behavior p q expected

noncomputable def specs : Specs := { safety := fun _ _ => True, property := property }

end Spec

end
