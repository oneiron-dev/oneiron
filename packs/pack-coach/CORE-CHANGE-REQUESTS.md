# Needs of the core

Filed by this build:
- COACH-ORDERED-NAME | a pack's Setting key of type Name with a declared order whose stricter value wins (`wait` over `local_model` over `overdraw`); today only a notion of the core supplies an ordered rule | the brief marks `coach.line.when_empty` "the stricter wins" | none of the gate (the key is RISKY, so every change is the Owner's); can wait
- COACH-JOB-SWITCH | a declarative job gated by a Bool key: off means not armed and nothing fires | a recipe whose craft is absent ships switched off | 6.2, 6.3
- COACH-RUNG-ON-RECEIPT | `MadeWith` names the rung's place (local or far) and route beside the model | old one-rung rule compares model, place and route | none of the gate (audits files nothing on two models; two routes of one model look like one rung); can wait
- COACH-GRANTS-OF-AGENT | a read verb that shows an agent the Grants another holder holds, with their terms (`grant.show` shows the caller's own) | the environment draft targets the failing agent's actual Grants | none of the gate (the draft names what the case shows and says so); can wait
- COACH-LAPSE-CADENCE | `LapseAfter` that reads the window from a cadence key's `Trigger::Every` value; `LapseAfter::Setting` reads a whole number of ms and a cadence key holds a map | `coach.tune` lapses after one cadence, the Owner's cadence | 6.3 for `coach.tune` once G22 lands (today the window is a fixed day)

Landed with J4 (landing 128): G22, COACH-JOB-SWITCH, COACH-LAPSE-CADENCE (`LapseAfter::Cadence`).

Known by their ids, not filed again:
- DREAM-WAKE-CAUSE | no source gives a firing's own occurrence as `WakeArgs::cause`; a fixed cause is answered with the first wake | 6.2, 6.3 (a run each occurrence)
- DREAM-JOB-WAKE-FORM | `JobWake { recipe, wrap_at, planned_share }`: no source gives the firing's moment; an Int key cannot fill a `u32` (the recipe is met: a Literal table, then the FilePin) | 6.2
- G22 | a job that names a declared verb and an input; a bodyless pack runs no job | 6.2, 6.3 (runs), 6.9 (the waiting wake)
- G30 | a pack that brings its own agent (the bodyless pack's agent, admitted at install) | 6.1, 6.2, 6.4, 6.6 (the Coach as the caller)
- G14 | a file of this pack read by another pack's body (the loop reads the recipe) | 6.2
- CORE-WRITES-PACK-ROWS | the agent writes an entity of a bodyless pack's kind with its document and sources | 6.2, 6.7, 6.8
- G64 | a call with no power becomes a proposal a holder applies | 6.5
- G142 | a Grant over the class of Settings `engine.controls` that other packs declare | 6.6
- G83 | the context names the run and the line that pays for work no person started | 6.9
- G195 | the warning of what stops when the pack is switched off | can wait
- G207 | a key with a range (`coach.improve.min_outcomes` above 0; a reader treats a value at or below 0 as the default) | can wait
- G76 | "not by the doer nor its lineage" on the crafts' check, judge and admit verbs | 6.4 (declared by the crafts)
- G194 | keys of a bodyless build declaration | BUILT; proved here
- MARK | a key's RISKY or NORMAL mark | BUILT (`KeyDecl::risky`); used here
