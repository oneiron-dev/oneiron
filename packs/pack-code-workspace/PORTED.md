# pack-code-workspace: the pure rules ported ahead of the pack's first build

Old paths are in the old repository at commit fc850abbb26. `CK/` is `crates/oneiron/src/checkout/`, `CV/` is
`crates/oneiron/src/code_view/`. The rows are the PORT rows of the pack's brief, section 3; there is no COPY row.
The spine (the declaration, the body, the job, the work and the tests through the Gate) was built after this page: NOTES.md.

## One line per module

- `src/blueprint_values.rs` | PORTED FROM `CK/env_blueprint/values.rs` lines 1 to 211 (whole) | the typed texts of a
  blueprint and the one containment grammar of a path inside the repository | public:
  `StepId::parse(impl Into<String>) -> BlueprintResult<StepId>`, `RepoRelativePath::parse(..) -> BlueprintResult<RepoRelativePath>`,
  `RepoRelativePath::root() -> RepoRelativePath`, `RepoRelativeGlob::parse(..) -> BlueprintResult<RepoRelativeGlob>`,
  `EnvKey::parse(..) -> BlueprintResult<EnvKey>`, `SecretName::parse(..) -> BlueprintResult<SecretName>`, each with
  `as_str(&self) -> &str` | not kept: nothing; renamed `EnvStepId` to `StepId` and `EnvSecretRef` (`parse_name`) to
  `SecretName` (`parse`), and the error kind `secret_ref` to `secret_name` (one name for one thing) | mechanism b7
  (relative paths) has no home in `core-pack-api` yet: this file is the pack's one place for it.
- `src/blueprint.rs` | PORTED FROM `CK/env_blueprint/blueprint.rs` lines 1 to 457 and 589 to 635, with
  `CK/env_blueprint/mod.rs` lines 1 to 10 (the module's contract) | the blueprint's form, its one validation pass, the
  shell lint, the projection for a runner | public: `validate_blueprint(&Blueprint, SecretDetector<'_>) -> BlueprintResult<()>`,
  `run_plan(&Blueprint, SecretDetector<'_>) -> BlueprintResult<RunPlan>`, the forms `Blueprint { init, maintenance,
  knowledge }`, `Step { id, argv, cwd, timeout_secs, env }`, `EnvValue::{Literal, SecretName}`,
  `KnowledgeInput::{Path, Glob}`, `KnowledgeSource { id, inputs, corpus_hint }`, `RunPlan { init, maintenance }`,
  `BlueprintError`, `SecretDetector<'a> = &'a dyn Fn(&str, &str) -> Option<String>` (location, value: the reason
  when the value is secret-shaped), the constants `SHELL_CONTROL_TOKENS` and the ceilings `STEPS_CEILING` (1,024),
  `ARGV_CEILING` (4,096), `ENV_CEILING` (1,024), `KNOWLEDGE_SOURCES_CEILING` (1,024), `KNOWLEDGE_INPUTS_CEILING`
  (1,024), `TEXT_BYTES_CEILING` (16 MiB) | kept: the order of the pass (step ids over both stages, then each `init`
  step, each `maintenance` step, the knowledge); every refusal and its text; the detector before the grammar error
  that carries a value (cwd, env key), so no refusal echoes a secret-shaped value; the same location labels; the
  shell-string lint and the interpreter lint with their sets; knowledge never in the runner's plan; the containment
  check again on a decoded form | not kept, and why: (1) the detector `scan_file_content` of
  `crates/oneiron/src/batch/secret_scan.rs`: `core-pack-api` names no detector, so it is the argument `detect`,
  called at the same places in the same order; (2) `schema_version` and its refusals `UnsupportedSchemaVersion`,
  `SchemaVersionMismatch`, `EmptyRow`, `Encode`, `RepoKeyMismatch`, `Store` (lines 20 to 24, 91 to 99, 186 to 190,
  459 to 587): the row codec, the side table and the vault are replaced (brief: `store`, `side_table`, `vault`,
  `error`); the stored form is read through the contract's strict reader and pinned by the declaration;
  (3) `repo_ref`, its scan (line 191) and the commit-stripped identity with its BLAKE3 key (lines 522 to 546): the
  repository is the `workspace.blueprint` row's key, and hashing is the core's (mechanism a1); (4) the
  materialization policy `resolve_materialization` and the plan's `materialization` (lines 26, 85 to 87, 120 to 122,
  138 to 183): the new form has no task class; the area's form is the Setting `workspace.form` (`files` or `git`) and
  a git checkout's depth is the filler `git-bridge`'s; (5) `thiserror`: a Display by hand with the same texts;
  (6) the wire form: the old adjacent `kind`/`value` tags of `EnvValue` and `KnowledgeInput` are plain serde enums,
  encoded by postcard | added, NEW (the old route has none of them and took a blueprint of any size): the six
  ceilings above are bounds of THIS parser (a parser's bound, the design's part 5 "Not limits"), checked in one linear
  pass before the rest; the refusal `OverCeiling { what, ceiling }` names which. A blueprint the old code took over
  one of them is refused here. No verb reads a blueprint yet (`workspace.blueprint` is not declared).
- `src/teardown.rs` | PORTED FROM `CK/lease/teardown.rs` lines 42 to 113 (the decision; lines 1 to 41, the steps
  around it, are the spine's), with the values it reads from `crates/oneiron/src/store/checkout_lease.rs`
  (`PushedHeadReceipt`, `CheckoutRetainReason`, `CheckoutTeardownInspection`, `TeardownReceiptMatch`) and
  `uncertain_inspection` of `crates/oneiron/src/git_wire/checkout.rs` | when an area's folder may be deleted
  (CWS-I1; FIX 8654) | public: `teardown_verdict(&AreaHold, TeardownStage, Option<&SaveMark>,
  Option<&FolderInspection>, Option<&AreaHold>) -> TeardownVerdict`, `FolderInspection::uncertain() ->
  FolderInspection`, the forms `AreaHold { area, try_ref }`, `SaveMark { hold, saved_state }`, `SaveMatch`,
  `FolderInspection { observed_state, dirty, save_match, occupant }`, `KeepReason::{NoSave, SaveMismatch,
  LiveOccupant, DirtyOrUncertain}`, `TeardownStage::{NotStarted, Started}`, `TeardownVerdict { keep, moves_to }`,
  `AreaTeardownState::{Kept(KeepReason), DeleteStarted}` | kept: the precedence (no save; a save of another area
  or try; a foreign occupant or live try; dirty or uncertain; a state other than the saved one); a started teardown
  whose folder is gone finishes without a look; one whose folder is there is judged again and never forced, and the
  row stays started; a first teardown moves the row to kept or to started; a folder absent at a first teardown is
  uncertain and kept | not kept, and why: `fenced_in_txn` and `require_not_regressed` (the fence, the epoch and the
  clock are Run's: CHOICE[CWS-1]); the pushed head becomes the save's `saved_state` (CHOICE[CWS-3]); the writes of
  the row, the folder's removal and the clearing of the live mark (`teardown_through`, `store_act_in_txn`,
  `updated_at = now`) are the spine's batch and `cx.at`. The spine looks at the folder only when it is there (the
  old `tree_present` before `inspect_teardown`): an absent folder is `None`.

## Lines

| module | old lines it stands for | new lines, tests apart | test lines |
|---|---|---|---|
| `blueprint_values.rs` | 211 | 204 | 33 |
| `blueprint.rs` | 635 + 45 = 680 | 378 | 243 |
| `teardown.rs` | 113 (+ about 40 of its values elsewhere) | 143 | 117 |
| `lib.rs` | | 5 | |
| total | 1,004 | 730 | 393 |

## Left for the spine

- The PORT and COPY rows: none left; both PORT rows are here.
- A rule of a PORT row that needs the core: the secret detector for `validate_blueprint` (`core-pack-api` names
  none); the row's key by repository, one row for every commit of a repository and none shared by two (old test
  `env_blueprint_row_spans_commits_but_not_repositories`); validation of a decoded row on every read (old `get`);
  the materialization policy, if `git-bridge` wants it (lines 138 to 151 of the old `blueprint.rs`); the teardown's
  steps around the verdict (old `teardown_through`: decide and write in one batch, delete the folder, write the end).
- Pure parts of REWRITE rows, not taken (not this run's rows): the frame parser of a language server and its two
  bounds, 8,192 bytes of header and 8 MiB of body (`CV/language_server.rs`, FIX 9723); the rule for a view's paths
  (`crates/oneiron/src/store/checkout_lease.rs`, FIX 21326); the area's state table (trial `CHECKOUT_LIFE`).
- The old tests that need a store: `CK/env_blueprint/tests.rs` lines 223 to 407 and 585 to 631 (keys, codec, the
  vault); the teardown cases of `CK/tests.rs` that count calls of the folder's port (lines 637 to 733) are the spine's
  through its body; their decisions are proved here.
