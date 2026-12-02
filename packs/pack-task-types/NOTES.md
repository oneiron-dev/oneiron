# pack-task-types: notes (the first build and the four mend runs after its readings)

**The three numbers** (on the builders' machine, shared with other builders): `tools/crate_seconds.sh pack-task-types`, one run of the tool at a load near 27 (fourth mend run): `cargo check -p pack-task-types` after a one-line edit 0.36 s (the workspace's check after it 0.95 s); its tests 5.09 s (build and run; `test_change.py` ran the 36 tests in 2.6 s);
1,658 lines of Rust, tests apart (963 lines of tests), against 3,024 old lines.

The pack `tasktype` answers one question once: what kind of task is this? It keeps one tree of types for each world,
with its versions and a project's fork, and places each task and spawn in it. Seven verbs, two tables of its own, three
Setting keys (today's numbers of the old code), four receipt words, no job, no hook, no port, hears nothing, asks no
Grant for itself.

A VERSION'S NAME (`forms::Version`): its number together with a mark, the fingerprint of its number, scope and
types. A version is told apart by what it is, so the same rows give the same names and the same tree in force on
every machine and at every read; nothing is numbered at a read.

A TREE BELONGS TO THE WORLD IT WAS PROPOSED IN. Its rows are kept at the whole of that world and its key holds that
place; a stored version is a version only at the place its tree is kept at (`body::read_version`), so a proposal
changes the tree of the call's own world and no other, a reader in another world is answered nothing of it (not
its types' names, not its version under its name), and a world with no version of its own reads the seeded tree.
Each world counts its own versions from the seed. Two machines that propose apart can each make a
version of one number: both stay, each under its own name, and of the two the one whose mark sorts first is in
force (the newest version is the highest number, then the first mark). A proposal names the version it was read
from by that name (`ProposeArgs::based_on`), a placement's stamp (`TypeRef::version`), a fork
(`Scope::Project::forked_from_version`), a restore and the two reads carry it too.

A TYPE'S ID (`tree::type_id`, answered as `Placed::type_id` and in `PathSeen::path`; the lead's ruling of the fourth
mend run). The root and the seven seeded types are no world's: the id of each is the fingerprint of its node id
alone, one id in every world. Every other type (born of a split, a merge, a promotion or a person's authored tree in
a world's tree) takes that world beside its node id: one id in the world's tree and in every fork of it, and
another id in another world, though the node ids are spelled alike (the same child of the same split in two worlds
is two types). `tasktype.of` answers the id of the tree the placement was made in (the world of the placement's
row); `tasktype.path` the id in the tree of the call's world. A neighbour that keys its numbers by this id keeps one
world's numbers apart from another's and shares the seeded types' numbers across worlds.

## The gate (the brief's section 6), sentence by sentence

| # | sentence | state | test (`tests/task_types/gate.rs`) |
|---|---|---|---|
| 1 | after the install `tasktype.tree.read` answers version 1 with the seven seeded types | PASSED. The answer comes from the seed held as data in the crate, not from a stored row (G14, CHOICE[tree-rows]): what the test proves through the host is that the installed verb answers it | `after_the_install_tree_read_answers_version_1_with_the_seven_seeded_types` |
| 2 | `tasktype.place` writes one placement that names a type and the tree's version, and `tasktype.of` answers both | PASSED for the rule rung (no model is in hand) | `place_writes_one_placement_that_names_a_type_and_the_trees_version_and_of_answers_both` |
| 2 | an unsure judgment places at the root | PASSED for the rule rung (`an_unsure_placement_places_at_the_root`); through a real scored judgment NOT PASSED, G9 | |
| 3 | a pin stands over a judgment; after `tasktype.unpin` the judgment's type is read again | PASSED; the "judgment" is the rule rung's (a scored one: G9) | `a_pin_stands_over_a_judgment_and_after_unpin_the_judgments_type_is_read_again` |
| 4 | after a new version, old placements name the old version; close, reopen and tick change no row | PASSED (the new version is a person's authored tree) | `after_a_new_version_old_placements_name_the_old_version_and_a_close_reopen_and_tick_change_no_row` |
| 4 | a project's fork names the version it left | NOT PASSED: SETUP-PROJECT (the test set-up starts no project). Tried in the third mend run at a place SHAPED as a project (`Place { project: Axis::One(id), .. }`, no birth): the Gate refuses every call there with `project.unknown_project` ("a project on the chain has no link record"; `tasktype.tree.read`, `tasktype.tree.propose` and `memory.put_record` were each refused), so no fork test runs through the host before a project is born the real way. A fork is a project's: asked for at any other place it is refused, proved by `a_fork_asked_for_at_a_place_that_is_not_a_project_is_refused_and_writes_nothing`. PASSED on values and on rows only (`src/tests.rs`): "a fork names the version it left" (`a_fork_names_the_version_it_left`; for both values of `seeded_at_birth`, and a fork's versions read inside its project only, in their own counting: `a_forks_versions_are_read_inside_its_project_only_in_their_own_counting_and_the_worlds_tree_moves_nothing_there`) | |
| 5 | a reader with no Grant at the task's place gets no placement of that task from `tasktype.of` | PASSED (the Gate's word `grant.missing_power` asserted; a reader who holds the power in another place gets none; a reader who holds it AT the task's place and is not shown the task, a sealed row of the Owner's, gets none) | `a_reader_with_no_grant_at_the_tasks_place_gets_no_placement_of_that_task` |
| 6 | erasing a task removes its placement | PASSED (the pack switched off by the core's own verb during the erase) | `erasing_a_task_removes_its_placement` |
| 7 | money leaving: a place on a spent line is refused by the judgment's hold; a replay pays once | NOT PASSED: G83, G9 (no nested judgment exists to hold or pay) | none |
| 8 | a split with fewer than 3 runs for one winner is refused and names the key | PASSED on the rule, with values handed in (`src/tests.rs`, `a_split_whose_winner_has_2_runs_is_refused_with_the_key_at_3_and_names_the_key_and_lands_with_the_key_at_1`: with the key at 3 a split whose second winner has 2 runs is refused and the refusal names the declared key; at 2 and at 1 the same split lands). NOT PASSED through the host: waits for the read verb of outcome-attribution (READ-RUNS). Not proved anywhere: that the body hands the Setting's value to the rule (`body.rs`, `int_key`), since no call through the host reaches the rule | none through the host |
| 8 | with the key at 1 the same proposal lands | PASSED on the rule (the same test). NOT PASSED through the host: waits for the read verb of outcome-attribution (READ-RUNS). What the host proves until then is another thing: a proposal that rests on rows that are no run's outcome (three notes of the caller's own) is refused with `tasktype.not_a_run` at every value of the key (`a_proposal_that_rests_on_rows_that_are_no_runs_outcome_is_refused_at_every_value_of_the_key`); a split with no evidence at all is refused and names the key at every value of the key, which proves no reading of the key | |

Also proved through the host:
`a_tree_belongs_to_the_world_it_was_proposed_in_and_a_reader_in_another_world_reads_the_seeded_tree_and_no_authored_name`
(one vault, two worlds: a member who holds `tasktype.tree.propose` in the first world alone authors a type there; a
member of the other world reads the seeded tree, is refused the first world's version under its name and the
authored type's path; the first member's proposal for the other world is refused by the Gate; the Owner's proposal
there, read from the seed, is that world's own version 2 and moves nothing in the first; a task there is judged in
that world's tree; each version's row sits at the whole of its own world. It fails on the body before the mend.
Since the fourth mend run: a holder of `tasktype.tree.propose` at a facet of the first world proposes there and is
refused `gate.outside_the_place`, and the first world's tree does not move),
`a_type_a_world_authored_has_an_id_of_that_world_and_the_root_and_each_seeded_type_have_one_id_in_every_world` (the
same child of the same split of `solve`, authored in both worlds' trees because a split itself waits for READ-RUNS,
pinned in each: two ids, and the id `tasktype.of` answers is the one `tasktype.path` gives in that world; the root
and the seven seeded types, and a type the rule placed, one id each in both worlds; it failed before the mend at the
two ids), on values `the_children_of_one_split_in_two_worlds_trees_have_two_ids_and_the_root_and_the_seven_seeded_types_one_each`,
`two_versions_of_one_number_made_on_two_machines_read_in_one_order_on_both_and_a_third_proposal_comes_into_force_on_both`
(two paired machines; old FIX 5216; it also proves that one version proposed on both machines apart is one name
and one row on each after they meet),
`a_placement_a_pin_and_an_unpin_made_from_the_vaults_level_sit_at_the_tasks_place_and_a_reader_there_reads_them`
(a caller at the whole of the world, a task at a narrower place, a member of that place reads all three),
`a_proposal_read_from_an_old_version_is_refused_and_restore_proposes_the_version_before`. The receipt words asserted
on the receipt of a done act: `tasktype.placed` (sentence 2's test), `tasktype.pinned` (sentence 3's),
`tasktype.reshaped` (sentence 4's). `tasktype.forked` is NOT asserted through the host: no fork can be made
there (SETUP-PROJECT; the Gate refuses a call at a project no birth made). A promotion through the host: NOT PASSED (it needs a fork and runs: SETUP-PROJECT, READ-RUNS);
its rule is proved on values (`a_promotion_needs_enough_held_out_runs_that_held_up`, FIX 9052's test).

The four every pack owes: installed and used with no step by hand (every test: `installed()` is the core's install and
one tick); close, reopen and tick change nothing (sentence 4); a second reader (sentence 5: without the power at the
task's place, with no Grant at all, with the power at another place, and with the power at the task's place for a
row the reader is not shown); an erase reaches the placement and the
words with the pack switched off (sentence 6, a scan of every stored row).

## The old lines each piece stands for

| new | lines | old (paths of the old repository) | old lines |
|---|---|---|---|
| `src/tree.rs` | 445 | `crates/oneiron/src/task_type/mod.rs`, `split.rs`, `promote.rs`; `agent_dispatch/task_type_tree/validation.rs` (FIX 9566); `team/doors.rs` `check_structure`, `authored_tree` | 885 + 122 + 27 + 99 + about 100 |
| `src/placement.rs` | 160 | `crates/oneiron/src/task_type/placement.rs` (the rule rung; the ladder is the core's) | 567 |
| `src/body.rs`, `src/declaration.rs`, `src/lib.rs`, `src/forms.rs` | 544 + 108 + 115 + 286 | REWRITE: `agent_dispatch/task_type_tree.rs` (the tree as rows with versions), `team/doors.rs` (the Owner's doors) | 756 + about 376 |
| dropped | 0 | `crates/oneiron-server/src/ai_host/coach_host/type_tree_upkeep.rs` (the Coach's recipe calls `tasktype.tree.propose`; a version the rules refuse is never written: every write passes `Tree::check_whole` and the split and promote rules) | 92 |

Every numbered fix of the old files is a case: FIX 2971 (a fresh child for each generation), FIX 9052 (a promoted leaf
names the upstream twin), FIX 9053 (one id length, winners kept apart), FIX 9566 (a tree is whole on store and on
read, found with visited sets: `the_whole_check_walks_the_longest_chain_with_visited_sets_and_finds_a_cycle_at_its_end`),
FIX 5216 (no name of a version stands for two structures). The old code stored a clashing tree once more under the
next number. Here a version's name is its number and its mark, and its row's key is made from that name, so two
versions of one number are two rows under two names for ever and nothing is moved or numbered at a read:
`fix_5216_two_versions_of_one_number_are_two_names_that_each_keep_their_structure_whatever_is_written_later` (on rows
as a body's view gives them, with a row stored under another version's name passed over) and the test on two paired
machines named above. A stored tree whose mark is not the fingerprint of what it is, or whose key names another
version, is no version (`Tree::check_whole`, `body::read_version`). FIX 4432 (a `u64` number) holds by the form.

## The rows, and what stays after an erase
- `tasktype.placement`: every row is written once (a key that stands refuses the act), AT THE PLACED ROW'S OWN
  PLACE (inside the call's place), so a reader at that row's place reads it wherever the caller stood, and the tree
  it is judged in is the one in force at that row's place. A judgment:
  `<table>\0<key>/judged/<version><v|p><act>`. A pin: `.../pin/<act>`. The lifting of a pin: `.../unpin/<the act
  that pinned>`. The read orders them: the newest pin no unpin lifted, else the judgment made in the tree the row's
  place belongs to now (a fork's while a fork holds the place, else the world's), then the highest version, the later
  stamp, the key. Each names the placed row as its source (`ReadersOfSources`): read by whoever may read that row
  and its place; it goes with that row on an erase (proved). It holds the placed row's key, a type's id and version,
  how it was made: no word. The label and the spec handed to `tasktype.place` are read for that call and kept nowhere
  (proved by a scan). The writer is the act's proved writer; a placement the rule made is written as generated (the
  agent's class), never as a person's statement.
- `tasktype.tree`: one row per version of a tree, beside each other, written once: a world's tree at the whole of
  the world it was proposed in, a project's fork at the project's place. Key: `v` and the whole of the world's
  place, or `p` and the project's place; then the complement of the version's number (8 bytes, so the newest sorts
  first) and its mark (33 bytes). A row that does not sit at the place its key names is no version (a row is data). The tree in
  force is the first row of that range, asked with a limit of one, and one version is decoded; a version asked by
  its name is one read by key. The fork a place belongs to is found by the key of the project the place sits in: no
  scan of every fork. LIMIT: the Gate's narrowed view reads the range it is asked whole before it cuts at the limit,
  so the rows of one tree are still loaded on a read; only one is decoded. A stored row that is no version of the
  tree is passed over, at most 64 of them (`body::MAX_PASSED_OVER`); THE CEILING: with more than 64 such rows before
  a tree's newest version (only another machine of the vault can send them, and no verb of the pack removes a tree
  row) every verb that reads that tree answers `tasktype.row_unreadable`; since the fourth mend run so do
  `tasktype.of` and `tasktype.unpin` for a row whose place sits in that fork's project (they no longer read the
  refusal as "no fork": `a_fork_that_does_not_read_answers_tasktype_of_with_the_refusal_of_that_read_and_not_as_no_fork`,
  on rows). WHAT A NODE'S NAME IS: a seed's word (`generate`, ...); for a split child
  `<parent's node id> where <axis word> is <winner>`, made by the code; for an authored tree the name its proposer
  gave. A winner is the name or id of a pattern, a model or a critic as attribution counts it (the input's
  `Evidence::winner`). Node ids are seed words, `root`, the 66-character hex of a fingerprint, or authored ids, which
  are spelled as a `Name`. WHAT ERASES IT: no erase of a row reaches a tree row (it names no source and no kind names
  it in `erased_with`); it goes with the vault. A fork at a project's place: whether a project's erase reaches it is
  NOT PROVED (the set-up starts no project). So a node's name and a winner must hold no person's words. A name is at
  most 256 bytes (`tree::MAX_NAME_BYTES`). The tree's kind declares no reader rule, so the body itself
  keeps the places: a world's tree is read only at places of that world (every reader there reads it, also from a
  narrower place), a fork only from inside the fork's place or, for a promotion, a fork inside the call's place.
- Write answers hold ids, stamps and versions only.

## Choices (marked in the code)
- CHOICE[tree-rows] (the TREE only): a table of the pack's own, not an entity with a `Tree` document: an entity at
  the whole of a world is not shown to a member at a project, who must read the world's tree (TT-1). The seed is data in the crate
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
  winner. WHAT COUNTS AS A RUN is a row that is a run's outcome, as the read verb of the pack that owns such rows
  gives it; a pack reads another pack's rows only through that pack's verb. `outcome-attribution` publishes none
  yet (READ-RUNS), so today NO row counts: a split, a merge or a promotion that rests on rows is refused with
  `tasktype.not_a_run` (`body::is_a_runs_outcome`, marked `NAMES[outcome-attribution]`: the one place a next run
  changes). The tree keeps no counts, so a merge folds none into the parent.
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
  place back to the world's tree (a new version alone is undone by `Change::Restore`).
- Powers are verbs' names (the design's `tasktype.read` and `tasktype.reshape` are not declared). Role presets: admin
  the reads, place, pin, unpin; member and delegate the reads and place; the Coach's own Grant asks for propose.
- A change of a world's tree is written at the whole of that world (the call's own); a fork at its project's place. A FORK IS A
  PROJECT'S (the lead's ruling): `Change::Fork` is refused unless the call's place is a project and nothing
  narrower. A call made elsewhere is refused by the Gate (`gate.outside_the_place`). A promotion is called at the
  whole of the world and names a place whose project's fork sits inside the call's place; a fork out of reach is answered in the
  words of one that is not there.

## NOT done, each with its reason
- A real scored judgment and sentence 7: G9, G83.
- "A project's fork" of sentence 4, the receipt word `tasktype.forked` and every path behind a fork (a fork's own
  versions, a judgment made in a fork standing before an older one of the world's tree, a promotion) through the
  host: the test set-up has no helper that starts a project (SETUP-PROJECT), and a place only shaped as a project
  is refused by the Gate. The code is there and is not run by a test through the host; a judgment made in a fork is
  not proved at all (the fork's read and its naming of the version it left are proved on rows and on values).
- A split, a merge and a promotion that LAND through the host: READ-RUNS. Their rules are proved on values.
- Of two versions of one number, the one that is not in force stays stored and readable under its name; it comes
  into force again only by `Change::Restore`. Which of the two stands first is fixed by their marks, not by which
  was written later (the old code let the later one stand). Open for the lead if the later one should win.
- `tasktype.unpin` lifts the newest pin the caller is shown, whoever set it (a LOW line of the second and the fourth
  readings: the input does not name one pin). Left as it is, by the lead's order for this case: THE OLD CODE IS
  SILENT. Old `crates/oneiron/src/task_type/` has no person's pin of a placement at all (its only pin is the
  decision ladder's `human_pin`, a rung of the ladder, not a type set by hand); the pin and the unpin are the brief's
  section 2, which says no rule of whose pin an unpin lifts.
- The writer's class is not proved through the host: the set-up has no read of the class a row was written under.
- The placement as a record of Memory's: see CHOICE[placement-rows].
- A change that ends a fork (so that a forked place returns to the world's tree): not built; the verb names no undo.
- Not carried, by design: the thin-leaf borrow (`effective_prior_ref`, `effective_winner`) and the counters
  (`record_receipt`, `record_held_out`, `split_candidates`, `diverges_from`): the counts are the readers' and
  attribution's; `tasktype.path` hands the path and the number. `ensure_type_ref` / `require_type_ref` (a caller's
  stamp kept when valid): a caller carries the id. The wire form `node@version`: the forms are postcard. The spawn
  read `observe_spawn_as`: `agent-dispatch`'s.
- A version N+1 proposed from the loser of a clash BEFORE the two machines meet (a LOW line of the third reading):
  not tried on two machines; it goes with the open ruling on which of two clashing versions stands first.

## The names other packs lean on
`NAMES.md` of the job folder holds them in full (verbs, forms, kinds, keys, words). In short: call `tasktype.of` AT
the placed row's place with `PlacedRef { placed }`; carry `Placed::type_id` (since the fourth mend run: a seeded
type's id is one in every world; any other type's is its world's, one in that world's tree and its forks). The Coach calls
`tasktype.tree.propose` with the rows its evidence rests on. Every row of this pack another pack reads has a read
verb: `tasktype.of` (a placement), `tasktype.tree.read` and `tasktype.path` (the tree).

## The stand-in
None: the pack reaches nothing outside the vault.
