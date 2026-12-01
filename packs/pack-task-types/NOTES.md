# pack-task-types: notes (the first build and the mend run after its second reading)

**The three numbers** (on the builders' machine, shared with other builders): `tools/crate_seconds.sh pack-task-types`, one run of the tool at a load near 28: `cargo check -p pack-task-types` after a one-line edit 0.39 s (the workspace's check after it 0.58 s); its tests 1.50 s (build and run);
1,571 lines of Rust, tests apart (688 lines of tests), against 3,024 old lines.

The pack `tasktype` answers one question once: what kind of task is this? It keeps one tree of types with its
versions and a project's fork, and places each task and spawn in it. Seven verbs, two tables of its own, three
Setting keys (today's numbers of the old code), four receipt words, no job, no hook, no port, hears nothing, asks no
Grant for itself.

## The gate (the brief's section 6), sentence by sentence

| # | sentence | state | test (`tests/task_types/gate.rs`) |
|---|---|---|---|
| 1 | after the install `tasktype.tree.read` answers version 1 with the seven seeded types | PASSED | `after_the_install_tree_read_answers_version_1_with_the_seven_seeded_types` |
| 2 | `tasktype.place` writes one placement that names a type and the tree's version, and `tasktype.of` answers both | PASSED for the rule rung (no model is in hand) | `place_writes_one_placement_that_names_a_type_and_the_trees_version_and_of_answers_both` |
| 2 | an unsure judgment places at the root | PASSED for the rule rung (`an_unsure_placement_places_at_the_root`); through a real scored judgment NOT PASSED, G9 | |
| 3 | a pin stands over a judgment; after `tasktype.unpin` the judgment's type is read again | PASSED; the "judgment" is the rule rung's (a scored one: G9) | `a_pin_stands_over_a_judgment_and_after_unpin_the_judgments_type_is_read_again` |
| 4 | after a new version, old placements name the old version; close, reopen and tick change no row | PASSED | `after_a_new_version_old_placements_name_the_old_version_and_a_close_reopen_and_tick_change_no_row` |
| 4 | a project's fork names the version it left | NOT PASSED: the test set-up starts no project (a need of the set-up, filed with the lead). The fork is tried at a facet of the world, which is not counted: `a_fork_at_a_narrower_place_names_the_version_it_left_and_a_judgment_made_in_the_fork_stands_before_an_older_one_of_the_vaults_tree` | |
| 5 | a reader with no Grant at the task's place gets no placement of that task from `tasktype.of` | PASSED (the Gate's word `grant.missing_power` asserted; a reader who holds the power in another place gets none) | `a_reader_with_no_grant_at_the_tasks_place_gets_no_placement_of_that_task` |
| 6 | erasing a task removes its placement | PASSED (the pack switched off by the core's own verb during the erase) | `erasing_a_task_removes_its_placement` |
| 7 | money leaving: a place on a spent line is refused by the judgment's hold; a replay pays once | NOT PASSED: G83, G9 (no nested judgment exists to hold or pay) | none |
| 8 | a split with fewer than 3 runs for one winner is refused and names the key; at 1 it lands | PASSED, on stored rows the proposal rests on | `a_proposed_split_with_fewer_than_3_runs_for_one_winner_is_refused_and_names_the_key_and_with_the_key_at_1_the_same_proposal_lands` |

Also proved through the host: `a_split_is_judged_on_the_rows_it_rests_on_and_never_on_a_number_the_caller_types`,
`a_proposal_read_from_an_old_version_is_refused_and_restore_proposes_the_version_before`,
`a_forks_leaf_that_held_up_takes_the_upstream_name_and_one_that_did_not_stays_in_the_fork` (with a fork out of the
call's reach answered as one that is not there). The receipt words are each asserted on the receipt of a done act:
`tasktype.placed` (sentence 2's test), `tasktype.pinned` (sentence 3's), `tasktype.reshaped` (sentence 4's),
`tasktype.forked` (the fork's test).

The four every pack owes: installed and used with no step by hand (every test: `installed()` is the core's install and
one tick); close, reopen and tick change nothing (sentence 4); a second reader (sentence 5: without the power at the
task's place, with no Grant at all, and with the power at another place); an erase reaches the placement and the
words with the pack switched off (sentence 6, a scan of every stored row).

## The old lines each piece stands for

| new | lines | old (paths of the old repository) | old lines |
|---|---|---|---|
| `src/tree.rs` | 419 | `crates/oneiron/src/task_type/mod.rs`, `split.rs`, `promote.rs`; `agent_dispatch/task_type_tree/validation.rs` (FIX 9566); `team/doors.rs` `check_structure`, `authored_tree` | 885 + 122 + 27 + 99 + about 100 |
| `src/placement.rs` | 160 | `crates/oneiron/src/task_type/placement.rs` (the rule rung; the ladder is the core's) | 567 |
| `src/body.rs`, `src/declaration.rs`, `src/lib.rs`, `src/forms.rs` | 504 + 104 + 112 + 272 | REWRITE: `agent_dispatch/task_type_tree.rs` (the tree as rows with versions), `team/doors.rs` (the Owner's doors) | 756 + about 376 |
| dropped | 0 | `crates/oneiron-server/src/ai_host/coach_host/type_tree_upkeep.rs` (the Coach's recipe calls `tasktype.tree.propose`; a version the rules refuse is never written: every write passes `Tree::check_whole` and the split and promote rules) | 92 |

Every numbered fix of the old files is a case: FIX 2971 (a fresh child for each generation), FIX 9052 (a promoted leaf
names the upstream twin), FIX 9053 (one id length, winners kept apart), FIX 9566 (a tree is whole on store and on
read, found with visited sets: `the_whole_check_walks_the_longest_chain_with_visited_sets_and_finds_a_cycle_at_its_end`),
FIX 5216 (no version number names two structures: of two stored rows with one number that differ, the later key
moves to the highest number plus one, on every read, the same on every machine:
`fix_5216_a_clashing_version_moves_to_the_highest_number_plus_one_so_no_number_names_two_structures`, on rows as a
body's view gives them; not through two paired machines, see below). FIX 4432 (a `u64` version) holds by the form.

## The rows, and what stays after an erase
- `tasktype.placement`: every row is written once (a key that stands refuses the act). A judgment:
  `<table>\0<key>/judged/<version><v|p><act>`. A pin: `.../pin/<act>`. The lifting of a pin: `.../unpin/<the act
  that pinned>`. The read orders them: the newest pin no unpin lifted, else the judgment made in the tree the row's
  place belongs to now (a fork's while a fork holds the place, else the vault's), then the highest version, the later
  stamp, the key. Each names the placed row as its source (`ReadersOfSources`): read by whoever may read that row
  and its place; it goes with that row on an erase (proved). It holds the placed row's key, a type's id and version,
  how it was made: no word. The label and the spec handed to `tasktype.place` are read for that call and kept nowhere
  (proved by a scan). The writer is the act's proved writer; a placement the rule made is written as generated (the
  agent's class), never as a person's statement.
- `tasktype.tree`: one row per version of a tree, beside each other, written once: the vault's at the whole of the
  world it was proposed in, a project's fork at its place. Only the version chosen is decoded and checked on a read;
  the numbering reads keys alone. WHAT A NODE'S NAME IS: a seed's word (`generate`, ...); for a split child
  `<parent's node id> where <axis word> is <winner>`, made by the code; for an authored tree the name its proposer
  gave. A winner is the name or id of a pattern, a model or a critic as attribution counts it (the input's
  `Evidence::winner`). Node ids are seed words, `root`, the 66-character hex of a fingerprint, or authored ids, which
  are spelled as a `Name`. WHAT ERASES IT: no erase of a row reaches a tree row (it names no source and no kind names
  it in `erased_with`); it goes with the vault. A fork at a project's place: whether a project's erase reaches it is
  NOT PROVED (the set-up starts no project). So a node's name and a winner must hold no person's words. A name is at
  most 256 bytes (`tree::MAX_NAME_BYTES`). The tree's kind declares no reader rule: every reader of the vault reads
  the vault's tree, also from a narrower place, and the body itself reads a fork only from inside the fork's place
  or, for a promotion, a fork inside the call's place.
- Write answers hold ids, stamps and versions only.

## Choices (marked in the code)
- CHOICE[tree-rows] (the TREE only): a table of the pack's own, not an entity with a `Tree` document: a vault-level
  entity is not shown to a member at a project, who must read the vault's tree (TT-1). The seed is data in the crate
  (G14).
- CHOICE[placement-rows]: the brief's section 2 has the placement as a record of Memory's (derived, written once).
  Built: written once, as rows of the pack's own table. What forbids the record today is not TT-1 but two things of
  the record itself: (1) a record's key is Memory's own, a fingerprint of its origin, so the judgments and pins of
  one placed row cannot be listed by the start of their keys, and the list by source
  (`MemoryCalls::rows_written_from`) answers nothing in a real vault until the Gate's door for it lands (the core's
  news names the need SOURCES-DOOR); (2) a record carries a text and fields of text, and a placement holds no word.
  When the door lands, a next run can move the rows into records and list them by their source.
- CHOICE[split-evidence]: a proposal names the rows its evidence rests on (one row a run), and the verb counts the
  rows its act's view gives at the call's place, each once in a proposal; the form carries no count. An empty list
  is refused; a bound below 1 reads as 1; a merge needs one decision on which both siblings have the same clear
  winner. LIMIT: what a row SAYS (that it is a run under that type, won by that winner) is still the caller's word:
  the rows are another pack's, and a pack reads another pack's rows only through that pack's read verb.
  `outcome-attribution` publishes none for its runs yet (a line for the lead). The tree keeps no counts, so a merge
  folds none into the parent.
- CHOICE[upkeep]: the rules and thresholds are here; when the tree is reshaped is the Coach's.
- CUT UNTIL G9: the placement's typed question (`tasktype.question.place`, labels `tasktype.type.<node>`), the law on
  a judgment's answer (a label that names a live, offered type places it; an abstention, an unknown label or a type
  no longer live is the root), the rule rung's chance for a kind hint alone, and the key
  `tasktype.place.hint_probability_permille` (old `HINT_PROBABILITY`, 0.5). No call could reach them, and the
  question copied the fields of a type of the core. When `checkin.decide` reaches a pack: build the question from
  the core's own form, ask it in `body.rs::place`, place by the law above, and declare the key then. The rule rung
  reads alone meanwhile, as the old code did where no ladder was in hand.
- The undos say what is true: `tasktype.pin` is undone by `tasktype.unpin` (it lifts the newest pin, so what stood
  before that pin is read again); `tasktype.unpin` by `tasktype.pin` (a pin of the same type); `tasktype.place` and
  `tasktype.tree.propose` name none (`Unstated`): no verb takes a judgment back, and no proposal brings a forked
  place back to the vault's tree (a new version alone is undone by `Change::Restore`).
- Powers are verbs' names (the design's `tasktype.read` and `tasktype.reshape` are not declared). Role presets: admin
  the reads, place, pin, unpin; member and delegate the reads and place; the Coach's own Grant asks for propose.
- A change of the vault's tree is written at the vault's place; a fork at the place it was made at. A call made
  elsewhere is refused by the Gate (`gate.outside_the_place`). A promotion is called at the vault and names a fork
  inside the call's place; a fork out of reach is answered in the words of one that is not there.

## NOT done, each with its reason
- A real scored judgment and sentence 7: G9, G83.
- "A project's fork" of sentence 4: the test set-up has no helper that starts a project. A need of the set-up.
- FIX 5216 through two paired machines: proved on rows as a view gives them. In the set-up a row at a world does not
  reach the second paired machine, and a paired machine's own propose is held for a person. LIMIT of the mend: a
  placement stamped on the machine whose version moved keeps the number it was stamped with, so it reads against the
  structure that kept that number (the stamp names no act). An act's id in the stamp would close it; that is a
  change of a published form, for the lead to rule.
- The writer's class is not proved through the host: the set-up has no read of the class a row was written under.
- The placement as a record of Memory's: see CHOICE[placement-rows].
- A change that ends a fork (so that a forked place returns to the vault's tree): not built; the verb names no undo.
- Not carried, by design: the thin-leaf borrow (`effective_prior_ref`, `effective_winner`) and the counters
  (`record_receipt`, `record_held_out`, `split_candidates`, `diverges_from`): the counts are the readers' and
  attribution's; `tasktype.path` hands the path and the number. `ensure_type_ref` / `require_type_ref` (a caller's
  stamp kept when valid): a caller carries the id. The wire form `node@version`: the forms are postcard. The spawn
  read `observe_spawn_as`: `agent-dispatch`'s.
- One tree per world: the vault's tree is written at the whole of the calling place's world and read at places
  inside it. A vault with content in two worlds holds a tree for each. Open for the lead.

## The names other packs lean on
`NAMES.md` of the job folder holds them in full (verbs, forms, kinds, keys, words). In short: call `tasktype.of` AT
the placed row's place with `PlacedRef { placed }`; carry `Placed::type_id` (the same in every fork). The Coach calls
`tasktype.tree.propose` with the rows its evidence rests on. Every row of this pack another pack reads has a read
verb: `tasktype.of` (a placement), `tasktype.tree.read` and `tasktype.path` (the tree).

## The stand-in
None: the pack reaches nothing outside the vault.
