# Recipe `cases_author`: cases for seats that have too few

Woken by the job `coach.cases_author` (cadence `coach.cases_author.every`; off with `coach.cases_author.on`). From old
`crates/oneiron/src/dreamer_runner/maintenance/coach/eval_measurement.rs` and the research tick
(`crates/oneiron/src/dreamer_runner/maintenance/coach_research.rs`); intent of the old open change #8718.

## Steps
1. Find the seats and task contracts whose cases are too few (`experiment.cases.get`).
2. Author cases with `experiment.cases.author` from what the vault holds: receipts, and repaired runs (a failed try
   and its repair compare an old skill with its candidate).
3. Ask a person (`tasks.ask`) only for a label that is missing, and only when a decision waits on a set that is too
   small (the owner's ruling EVAL-COLDSTART = C).

## Cases (each a rule kept)
1. #8718: you pick which failed repairs become seeded cases from METADATA alone, never from their content.
2. #8718: one seed stands for each task contract in the vault.
3. #8718: a seed refused as `candidate_failed` is not proposed again with another pair.
4. One measure per request: a request already asked is the same request (its digest), not a second one.
5. Cut cases (the vault read as of a time before a piece of the owner's work) are NOT authored yet: the core cannot
   read a row's body as it was. When they are, the owner approves each.
