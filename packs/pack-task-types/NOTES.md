# pack-task-types: notes of the first build

**The three numbers** (on the builders' machine, shared at a load near 40, `tools/crate_seconds.sh pack-task-types`,
three runs of the tool, each the median of 3): `cargo check -p pack-task-types` after a one-line edit 0.40 / 0.48 /
0.43 s (the workspace's check after it 0.48 / 0.69 / 0.53 s); its tests 2.31 / 5.58 / 4.82 s (build and run);
1,564 lines of Rust, tests apart (550 lines of tests), against 3,024 old lines.

The pack `tasktype` answers one question once: what kind of task is this? It keeps one tree of types with its
versions and a project's fork, and places each task and spawn in it. Seven verbs, two tables of its own, four
Setting keys (today's numbers of the old code), no job, no hook, no port, hears nothing, asks no Grant for itself.

## The gate (the brief's section 6), sentence by sentence

| # | sentence | state | test (`tests/task_types/gate.rs`) |
|---|---|---|---|
| 1 | after the install `tasktype.tree.read` answers version 1 with the seven seeded types | PASSED | `after_the_install_tree_read_answers_version_1_with_the_seven_seeded_types` |
| 2 | `tasktype.place` writes one placement that names a type and the tree's version, and `tasktype.of` answers both | PASSED (by the rule rung: no model is in hand) | `place_writes_one_placement_that_names_a_type_and_the_trees_version_and_of_answers_both` |
| 2 | an unsure judgment places at the root | PASSED for the rule rung (`an_unsure_placement_places_at_the_root`); the law on a judgment's answer is proved pure (`the_answer_of_the_judgment_places_or_the_root_stands`); through a real scored judgment NOT PASSED, G9 | |
| 3 | a pin stands over a judgment; after `tasktype.unpin` the judgment's type is read again | PASSED | `a_pin_stands_over_a_judgment_and_after_unpin_the_judgments_type_is_read_again` |
| 4 | after a new version, old placements name the old version, a project's fork names the version it left; close, reopen and tick change no row | PASSED (the project is a facet place: `proofs-host` cannot start a project) | `after_a_new_version_old_placements_name_the_old_version_and_a_fork_names_the_version_it_left_and_a_close_reopen_and_tick_change_no_row` |
| 5 | a reader with no Grant at the task's place gets no placement of that task from `tasktype.of` | PASSED | `a_reader_with_no_grant_at_the_tasks_place_gets_no_placement_of_that_task` |
| 6 | erasing a task removes its placement | PASSED (the pack switched off by the core's own verb during the erase) | `erasing_a_task_removes_its_placement` |
| 7 | money leaving: a place on a spent line is refused by the judgment's hold; a replay pays once | NOT PASSED: G83, G9 (no nested judgment exists to hold or pay) | none |
| 8 | a split with fewer than 3 runs for one winner is refused and names the key; at 1 it lands | PASSED | `a_proposed_split_with_fewer_than_3_runs_for_one_winner_is_refused_and_names_the_key_and_with_the_key_at_1_the_same_proposal_lands` |

Also proved through the host: `a_proposal_read_from_an_old_version_is_refused_and_restore_proposes_the_version_before`,
`a_forks_leaf_that_held_up_takes_the_upstream_name_and_one_that_did_not_stays_in_the_fork`.

The four every pack owes: installed and used with no step by hand (every test: `installed()` is the core's install and
one tick); close, reopen and tick change nothing (sentence 4); a second reader (sentence 5: without the power at the
task's place, with no Grant at all, and with the power at another place); an erase reaches the placement and the
words with the pack switched off (sentence 6, a scan of every stored row).

## The old lines each piece stands for

| new | lines | old (paths of the old repository) | old lines |
|---|---|---|---|
| `src/tree.rs` | 420 | `crates/oneiron/src/task_type/mod.rs`, `split.rs`, `promote.rs`; `agent_dispatch/task_type_tree/validation.rs` (FIX 9566); `team/doors.rs` `check_structure`, `authored_tree` | 885 + 122 + 27 + 99 + about 100 |
| `src/placement.rs` | 222 | `crates/oneiron/src/task_type/placement.rs` | 567 |
| `src/body.rs`, `src/declaration.rs`, `src/lib.rs`, `src/forms.rs` | 442 + 105 + 106 + 269 | REWRITE: `agent_dispatch/task_type_tree.rs` (the tree as rows with versions), `team/doors.rs` (the Owner's doors) | 756 + about 376 |
| dropped | 0 | `crates/oneiron-server/src/ai_host/coach_host/type_tree_upkeep.rs` (the Coach's recipe calls `tasktype.tree.propose`; a version the rules refuse is never written: every write passes `Tree::check_whole` and the split and promote rules) | 92 |

Every numbered fix of the old files is a case: FIX 2971 (a fresh child for each generation), FIX 9052 (a promoted leaf
names the upstream twin), FIX 9053 (one id length, winners kept apart), FIX 9566 (a tree is whole on store and on
read), FIX 5216 (two versions of one number proposed apart both stay: the row's key ends with the act's id; in code,
no two-machine test). FIX 4432 (a `u64` version) holds by the form.

## The rows, and what stays after an erase
- `tasktype.placement`: one row per placed row and tree version (`<table>\0<key>/judged/<version><v|p>`) and one pin
  row (`.../pin`; an unpin writes it again with no type, so a second machine does not bring a deleted pin back). Each
  names the placed row as its source (`ReadersOfSources`): read by whoever may read that row and its place; it goes
  with that row on an erase (proved). It holds the placed row's key, a type's id and version, how it was made: no word.
  The label and the spec handed to `tasktype.place` are read for that call and kept nowhere (proved by a scan).
- `tasktype.tree`: one row per version of a tree, beside each other: the vault's at the whole of the world it was
  proposed in, a project's fork at its place. WHAT A NODE'S NAME IS: a seed's word (`generate`, ...); for a split
  child `<parent's node id> where <axis word> is <winner>`, made by the code; for an authored tree the name its
  proposer gave. A winner is the name or id of a pattern, a model or a critic as attribution counts it (the input's
  `Evidence::winner`). Node ids are seed words, `root`, the 66-character hex of a fingerprint, or authored ids.
  WHAT ERASES IT: no erase of a row reaches a tree row (it names no source and no kind names it in `erased_with`); it
  goes with the vault. A fork at a project's place: whether a project's erase reaches it is NOT PROVED (no project in
  `proofs-host`). So a node's name and a winner must hold no person's words: the Coach's recipe and a person who
  authors a tree name decisions and types, never a person or what a person wrote. A name is at most 256 bytes
  (`tree::MAX_NAME_BYTES`). When the core reads a `Tree` document for every reader (TT-1), the tree moves into an
  entity of Memory's and goes with the erase of its place.
- Write answers hold ids, stamps and versions only.

## Choices (marked in the code)
- CHOICE[tree-rows]: a table of the pack's own, not an entity with a `Tree` document: a body could not read a document
  back, and a vault-level entity is not shown to a member at a project, who must read the vault's tree (TT-1). The
  seed is data in the crate (G14).
- CHOICE[split-evidence]: a proposal hands in the counts (runs per winner, held-out runs and wins) with the rows they
  rest on; the tree keeps no counts. Merge therefore folds no counts into the parent.
- CHOICE[upkeep]: the rules and thresholds are here; when the tree is reshaped is the Coach's.
- The placement's typed question (`tasktype.question.place`, labels `tasktype.type.<node>`, at most 64, root first) is
  built (`placement::question`) and not asked: no `checkin.decide` reaches a pack (G9). The rule rung reads alone, as
  the old code did where no ladder was in hand: keyword evidence places its type; a kind hint alone is unsure, so the
  root. The key `tasktype.place.hint_probability_permille` gives the rule rung's chance for a hint; it changes no
  placement until the rule rung is one rung of a judgment (G9).
- Powers are verbs' names (the design's `tasktype.read` and `tasktype.reshape` are not declared). Role presets: admin
  the reads, place, pin, unpin; member and delegate the reads and place; the Coach's own Grant asks for propose.
- The receipt words of the brief are not declared: a body cannot put a word on its receipt (TT-2).
- A change of the vault's tree is written at the vault's place; a fork at the place it was made at. A call made
  elsewhere is refused by the Gate (`gate.outside_the_place`). A promotion is called at the vault and names the fork.

## NOT done, each with its reason
- A real scored judgment and sentence 7: G9, G83.
- A real project: `proofs-host` has no helper that starts one (a birth signed with a device key; `proofs-gate` has
  one). Sentence 4 and the promotion use a facet of the world. A lead point.
- Not carried, by design: the thin-leaf borrow (`effective_prior_ref`, `effective_winner`) and the counters
  (`record_receipt`, `record_held_out`, `split_candidates`, `diverges_from`): the counts are the readers' and
  attribution's; `tasktype.path` hands the path and the number. `ensure_type_ref` / `require_type_ref` (a caller's
  stamp kept when valid): a caller carries the id. The wire form `node@version`: the forms are postcard. The spawn
  read `observe_spawn_as`: `agent-dispatch`'s. The cut of the label and spec into a model's state: the question
  carries no content.
- A test of two machines proposing one version apart (FIX 5216 in code only): a paired machine's own propose is held
  for a person, and in two tries no open ask of it reached the Owner's machine after an exchange. A lead point.
- One tree per world: the vault's tree is written at the whole of the calling place's world and read at places
  inside it. A vault with content in two worlds holds a tree for each. Open for the lead.

## The names other packs lean on
`NAMES.md` of the job folder holds them in full (verbs, forms, kinds, keys, words). In short: call `tasktype.of` AT
the placed row's place with `PlacedRef { placed }`; carry `Placed::type_id` (the same in every fork). The Coach calls
`tasktype.tree.propose`.

## The stand-in
None: the pack reaches nothing outside the vault.
