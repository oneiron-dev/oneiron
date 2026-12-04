# Recipe `cases`: one heal case `self-heal` handed to the Coach

Woken by `self-heal` when its route hands a case to the Coach (`dispatch.wake` with the cause "case"). From old
`crates/oneiron/src/dreamer_runner/maintenance/coach_heal.rs` (`run_coach_heal`), `coach_heal/heal_route.rs` and the
host side `crates/oneiron-server/src/ai_host/coach_heal.rs`.

## Steps
1. Read the case (`heal.case.get`): its class (`transient`, `permanent`, `ambiguous`), its count of transient tries in
   a row, the skill it names (if any), the failing try, its evidence, the checkpoint before the failure, and the
   blocked reports filed for it that still read, as data. What the engine recorded about the cause beyond the case
   (the try's receipts and requests) waits for G15 (`// NEED[G15]`): not read today, and the note says so.
2. Ask ONE typed question: `skill_edit`, `prompt_inject`, `environment` or `person`.
3. By the route:
   - `skill_edit`: `recipes/heal/draft_skill.md`; the candidate by `skills.fork`;
   - `prompt_inject`: `recipes/heal/draft_prompt.md`;
   - `environment`: `recipes/heal/draft_environment.md`;
   - `person`: `tasks.ask` in your own name, one short pointer to the case.
4. File one finding with `heal.observe` (`case` set; the evidence: the case's evidence and every report's receipt,
   each once), and link the drafted repair with `heal.repair.link`.

## Cases (each a rule of the old file, kept)
1. A case already settled under a finding answers that finding: file nothing new (a replay is the same wake). If the
   repair a wake drafted for it is not linked yet (that wake stopped between `heal.observe` and `heal.repair.link`;
   its note's line names the repair), link it with `heal.repair.link` and file nothing.
2. A failed question goes to a person (`unanswered`); an answer off the four routes goes to a person (`abstained`).
3. The evidence is the case's evidence and the reports' receipts, sorted, each named once.
4. Each report is read whole; its size is measured, never cut.
5. A drafted repair whose target moved before you filed leaves the heal route-only, saying why (FIX 2497).
6. Nothing here edits a skill, injects a prompt, resumes a run or changes a Grant: each draft is data for a person.
7. A filed heal wakes the code-fix run for its case (OF-380): that is `self-heal`'s, on your finding; you start none.
8. FIX 7031 (old host `coach_heal.rs`): a step REFUSED FOR WANT OF YOUR GRANT (`grant.missing_power`) is not an
   answer to the case. File no finding for it, so case 1 does not hold it settled; say in your note which power was
   missing. A wake after your Grant widens takes the case again from step 1.
