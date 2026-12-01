# pack-outcome-attribution: notes of the first run (the pure modules, ahead of the spine)

- Lines of Rust: 1,926 code and 603 tests (2,529 in all) in 11 files; they stand for about 3,440 old lines (table below).
- `cargo check -p pack-outcome-attribution` after a one-line edit: 0.33 s, 0.41 s, 0.66 s (`tools/crate_seconds.sh`, three
  runs on the builders' machine under a load near 29); its tests: 1.24 s, 1.27 s, 1.70 s (36 unit tests).
- Outside crates: none beyond `core-pack-api`, `serde` and `postcard` (no old parser or codec was needed); `proptest` for tests.

## What this run is

The pack cannot make its first build yet (its brief, section 5). This run ported the pure rules only: values in, values out.
There is NO declaration, body, verb, job, Setting declaration, test through the Gate, `NAMES.md` or names commit: those are
the spine's. The gate of the brief's section 6 is therefore NOT PASSED in all nine sentences: nothing of this run reaches a
vault. `PORTED.md` beside this file says, module by module, the old file and lines, the public functions, the rules not kept
and why, and every PORT row left for the spine.

## The old lines each module stands for

| module | old lines (at fc850abbb26) | new code | tests |
|---|---|---|---|
| `labels` | types.rs of oneiron-skill-attribution (about 430 of 503); taxonomy.rs 539-566; judge.rs 497-508 | 292 | 23 |
| `split` | skill_attribution/split.rs 129-347; taxonomy.rs 500-537 | 194 | 89 |
| `rule_tier` | skill_attribution/judge.rs 312-495 | 61 | 46 |
| `amendment` | edit_distance/attribution/taxonomy.rs 1-499 (about 200 of them: the cause and its routing) | 114 | 43 |
| `reliability_estimate` | skill_reliability/posterior.rs 1-212, floor.rs (about 110), ledger.rs 515-712, provenance.rs 81-160; the contracts' posterior.rs (29) | 312 | 80 |
| `substitutions` | edit_distance/miner/mining.rs 415-635, config.rs (about 100), hunks.rs 1-144 | 280 | 66 |
| `patterns` | edit_distance/miner/model.rs 207-276, emission.rs 73-216, mining.rs 95-125 | 124 | 43 |
| `persistent_failure` | edit_distance/attribution/worsening.rs (about 197), triage.rs (about 114) | 125 | 46 |
| `floor_fit` | skill_attribution/calibration.rs 25-211; the records' calibration.rs 1-60 | 199 | 96 |
| `lineage_credit` | skill_attribution/late_credit.rs 145-252, credit_join.rs 379-388, contribution.rs 107-112, contribution_targets.rs 1-60, decay_fit.rs 1-50 | 212 | 70 |

Three scans that were quadratic in the old code are not here: the fit of the unclear floor (every case under every candidate),
the distinct receipts of a pattern (a scan of the receipts at each fold) and the hunk pairs (a scan at each endpoint line).

## What stays after an erase

Nothing: no module keeps a row, a word or a state. Every value the spine stores from these functions is its own to erase.

## What is NOT done

Everything that reads or writes a row, calls the core, asks or decides who may: the declaration, the body, the two jobs,
the witness of a use, the projection, the unclear ledger, the model tier of the judge, the triage question, the miner's
marks and its policy routes, and an agent's lessons. `PORTED.md`, "Left for the spine", gives each with its reason.

## Names other packs lean on

None yet: the pack's names (its kinds, verbs, the filler of `skills.rank`) are the spine's to publish.
