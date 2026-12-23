# pack-skills: notes after the second mend run

Three numbers (`tools/crate_seconds.sh pack-skills`, JOBS=4, on the builders' machine shared with other builders,
after the merge of the landed base): check after a one-line edit 0.45 s; tests, build and run, 3.46 s; lines of
Rust 5,926 (code 3,698, tests 2,228, by `tools/check_budget.py`). The estimate of the brief was 8,500 lines for the whole pack; what is built
stands for about 6,140 old lines (table below). 92 tests: 63 in `src/` (named cases and properties of the pure
rules, 18 of the skill file's reader, the declaration, the life, the stale rule, the board section's window, the
hook and the settle rule on a bench) and 29 through the Gate in ONE binary (`tests/real_vault/`).

The second mend run took the lead's three rulings on the second reading: who is a person for a mark, an admit, a
stale restore and a nested save; an erase of one load's Record; and the tables of state and files (they stand).
This run mended the lines of a second reading of the first build (one high, six medium, nine low). Each line was
checked in the code first, each mend has a test that was red before it. What the run changed is said where it
belongs below; the lines that could not be mended here are under "NOT done".

## The gate (the brief, section 6)
| # | sentence | state | test, or the need |
|---|----------|-------|-------------------|
| 1 | a person's save is in use after the fit step; an agent's is a candidate; each receipt names the writer the core stamped | PASSED | a_persons_save_is_in_use_after_the_fit_step_the_same_save_by_an_agent_is_a_candidate_and_each_receipt_names_the_writer_the_core_stamped |
| 2 | a run loads the exact hash; after a changed byte that run still reads the old hash and a new run loads the new one | PASSED | a_run_loads_the_exact_hash_it_names_and_after_a_changed_byte_is_saved_that_run_still_reads_the_old_hash_and_a_new_run_loads_the_new_one |
| 3 | the writing agent's own run, and a child run it started, are refused at admit; a person admits; revert brings the earlier back | PASSED without the child run; the child run NOT PASSED, G76 and G31 (a body is handed no lineage of the act; at another pack's verb the actor of a seat's act is the dispatch pack's own holder, the same for every run: it proves no agent, no run and no child, and a run id in the input is no proof) | the_writing_agents_own_run_is_refused_at_admit_of_its_candidate_a_person_admits_it_and_revert_brings_the_earlier_version_back_and_the_later_one_is_a_candidate |
| 4 | after a close and a reopen one tick does the owed admit on a heard verdict once; stale when the version in use moved | NOT PASSED | waits for the pack `experiment-loop` (its kind `experiment.verdict` and its forms are not published); no entry is declared |
| 5 | a second reader with no Grant at the skill's place gets nothing from list, find or load | PASSED; at a project for a skill kept at the vault's level NOT PASSED, SKILL-L5 | a_second_reader_with_no_grant_at_the_skills_place_gets_nothing_from_list_find_or_load_for_it; the rows beside a version are read by the version's readers: where_a_version_stands_and_each_of_its_files_is_a_row_written_from_the_version_and_read_by_its_readers |
| 6 | a skill made from talk names its messages; the delete of one makes it stale and the next load is refused; an erase reaches its load rows and its lineage | the erase PASSED; the first half NOT PASSED, waits for the pack `talk` | an_erase_of_the_skill_reaches_its_load_rows_its_state_and_its_lineage_with_the_body_switched_off (the load's Record, the row it is looked up by, the state, the file's row and its large bytes). The first half: the stale rule is written, reached by no birth, proved by no test through the Gate, and waits for the pack `talk` (not published); `skills.from_talk` is not built |
| 7 | money leaving: `skills.from_talk` takes its hold through `model.generate` on the caller's line | NOT PASSED | `skills.from_talk` is not built: it waits for the pack `talk` (its message kinds are not published). `model-routing` is in the base and held acts in depth have landed, so the model call no longer waits for the core alone; a paid model call stays MW-1 |
| 8 | a callable's program that calls a verb its caller may not call is refused at that verb; the receipt names the caller | NOT PASSED | G34, and waits for the packs `code-mode` and `sandbox-runner` (the runner). What this pack owes it is built and proved: a_callable_in_use_is_resolved_by_exact_hash_to_its_program_with_the_calls_arguments_and_unfit_arguments_are_refused (the answer holds a program, a tier and a shape: no secret, no file) |
| 9 | bytes taken from a hub with a rule hit land as a candidate with `skills.candidate_on_hit`; what the sender says changes nothing | NOT PASSED | waits for the pack `hubs` (`hubs.taker` and the scan's forms), and the hit "a string shaped like a secret" needs SKILL-N4. The fit step's own hit (code, with the Owner's hold on) is proved with no hub: a_persons_save_that_carries_code_is_in_use_at_once_with_the_warning_and_a_candidate_on_a_hit_while_the_hold_is_on |

The four every pack owes. Installed and used with no step by hand: every test installs with the core's verb and one
tick. Close, reopen and tick: after_a_close_a_reopen_and_a_tick_the_same_versions_stand_once_and_a_repeated_save_writes_nothing.
A second reader: sentence 5's test (no Grant at the place; a member of another place with the powers there). An erase
with the body switched off: sentence 6's test, by a scan of every stored row for the text, the name, the description,
a file's path and the content hash, after asserting where they sat; and the same for a version an agent saved
through a held act (an_erase_of_a_version_an_agent_saved_through_a_held_act_leaves_no_word_of_it).

Other doors proved through the base host: THE BOARD'S SECTION OF FOUND SKILLS AGAINST THE REAL BOARD
(the_real_board_builds_a_frame_whose_skills_section_shows_the_skill_in_use_that_the_turns_message_finds; the port's forms
are the types of the crate `forms-board`, which keeps their bytes, and its two names are the board's:
the_port_this_pack_fills_and_its_operation_are_the_boards_own_names);
every move of the life in one walk, one version in use at most after each
(after_every_move_of_a_walk_through_the_life_the_name_has_one_version_in_use_at_most); design choice 9 on two machines
(below); the fork law (a_fork_takes_its_own_name_names_its_parent_keeps_the_text_the_needs_and_the_tier_and_the_parent_stands);
the declared undos (archive_and_restore_undo_each_other_and_a_rejected_candidate_is_kept_as_evidence); the risky key of
the protected tier (an_agents_admit_of_a_protected_skill_is_refused_naming_the_setting_that_would_let_it_through) and
the tier as the NAME's (a_candidate_born_before_a_person_marked_its_name_protected_is_not_admitted_by_an_agent_and_an_agents_own_mark_protects_nothing);
the old folder reader's refusal of repository metadata
(a_file_under_a_git_folder_in_any_case_is_refused_at_a_save_and_a_gitignore_is_a_plain_file); the design's install rule
(the_same_name_and_version_with_other_bytes_is_refused_beside_a_candidate_too_and_a_matching_description_is_no_clash); site
skills (find_for_a_page_gives_only_the_site_skill_whose_site_json_names_the_exact_origin); and, with two stand-in packs
that spell this pack's published forms again, the shipped skill file by both roads and the port `skills.rank`
(`tests/real_vault/other_packs.rs`).

## What a version is, in rows
- ONE VERSION is one Entity of Memory (`skills.skill`) with a text document: the whole `SKILL.md`. It is written once
  and never again; a changed byte is a new version beside it. Its id is made from the act that saved it, never from
  the text or its hash. Its one field holds, as JSON in hex read by name, the version label, the one-line description,
  the content hash, the parent, the role, the needs, the origin, the tier mark this version took at its birth, a
  callable's contract and the fit's analysis.
- WHERE IT STANDS is one row of `skills.state`, keyed `<the version's stored id>/state`: a state, moments, ids. The six
  states and every move are one table (`src/life.rs`); the old code kept two fields (a lifecycle and an approval).
  THE BRIEF HAS THE STATE AS A FIELD OF THE ENTITY; IT IS A ROW, AND THIS IS THE LIMIT OF THE CORE THAT KEEPS IT ONE:
  a row's stamp names the actor of its last write, and Memory keeps no first writer of an Entity that is put again.
  The writer rule of an admit and sentence 1 read the version's writer from that stamp, and the version's text is
  written once; a field that every move changed would be a put of the Entity by each mover, who would then be its
  writer.
- A LOAD is a Record of Memory's of the kind `skills.load` (the brief's name), written from the version: one for the
  first load of a run and version, one more when the whole body is loaded after the index line (a Record is written
  once). Its one field `load` is the load as JSON in hex (the run, the version, the hash, line or whole body, the
  moment), so no word of it meets a search. Beside it stands the row a load is LOOKED UP by, `skills.load_row`, keyed
  `<id>/load/<the run's stored id>`: a Record's key is a hash of its origin, and a load is asked for by version and
  run.
- A FILE beside `SKILL.md` is one row of `skills.file`, keyed `<id>/file/<its number in path order>`, with its large
  bytes. The path is in the row, not in the key: a key outlives its row.
- WHO READS THEM. The three kinds of row beside a version (`skills.state`, `skills.load_row`, `skills.file`) are
  declared read by the readers of their sources, and each row names its version as its source: it is written with
  `MemoryCalls::put_table_row_in_batch`, at a birth in the batch that puts the Entity, at a move or a load with the
  Entity standing. So a row is read by whoever reads the version and by no one else, and the erase of the version
  takes it. The first build declared them read by anyone in the place. Proved as far as the base host can show it
  today: the declared rule and the stored lineage of each row. A reader inside the place but under the Entity's band
  cannot be made in a test: a Grant carries no band yet, and the core's plain read (`memory.read_row`) gives a member
  no row of a pack's own table, whatever its rule.
- WHAT ANOTHER PACK HEARS: `skills.skill` (a version is born, erased) and `skills.load` (a run was shown a version),
  both rows of Memory's own shapes. `skills.state` and `skills.load_row` are no longer heard (a hearer is told only
  Memory's shapes and a plain table read by anyone in its place): where a version stands is read with `skills.get`
  and `skills.list`. Proved with a stand-in pack that spells the names again
  (a_pack_that_hears_skills_load_is_told_the_record_of_a_load_and_reads_its_run_and_hash_and_is_told_no_row_beside_a_version).
- STATE AND FILES STAND AS TABLES OF THE PACK'S OWN (the lead's ruling on the second mend). A state is a state: the
  guide puts ids, states and moments into rows of a table of your own. A file's bytes are large bytes of a row written
  from the version's Entity, read by the readers of its sources and taken by the Entity's erase with the body off,
  which an_erase_of_the_skill_reaches_its_load_rows_its_state_and_its_lineage_with_the_body_switched_off proves.

## What stays after an erase, and why
Nothing of the pack's. Every row beside a version is written from it, the version's kind names the three tables as
erased with it and each key starts with the version's stored id, so the Owner's erase takes the Entity, its document,
its index entries, its lineage, its state, the Records of its loads and the rows they are looked up by, its files and
their large bytes (looked for on disk after the erase), with the body switched off. A key an erase closed stays
shut: the pack writes no row again under an erased version (a new save is a new version with a new id). What the core keeps: Memory's erase mark (the
version's id and the keys of its rows: ids and numbers) and the Gate's receipts (keys, no content). The answers of
`skills.save`, `skills.fork` and `skills.load` name the content hash, a fingerprint of the text, so the three verbs
say `answer_not_kept`: the first erase test found the hash in the Gate's kept answers. A read's answer is not kept.
NOT COVERED: a run's id in a load is the caller's statement (G15: no read of a run's record); a load goes with the
version's erase and not with the run's.
AN ERASE OF ONE LOAD'S RECORD (the lead's ruling on the second mend): the row that load is looked up by
(`skills.load_row`) is written from the version AND from every Record of that load (the line's, and the whole
body's after the line), so an erase of one Record takes the row: `skills.loads` no longer answers that load and no
stored row of the pack's or of Memory's names that run's load. That run's LATER load of the version meets the key
the erase closed (a closed key stays shut): it is refused `skills.load_erased`, "this run's load of this version was
erased"; a new run loads it. No new key scheme and no row remembers the erased load. What stays: the Gate's receipt
lines keep the run's id each call was handed. Proved by
an_erase_of_one_loads_record_takes_the_row_it_is_looked_up_by_and_that_runs_next_load_of_the_version_is_refused_as_erased.

## Old lines (the old repository at fc850abbb26)
| piece | new (code) | old it stands for |
|-------|-----------|-------------------|
| the pure rules of the first run (`PORTED.md`: answer_check, callable, fit_rule, needs, talk_selection, fork_identity, site_folder, admission_rules) | 1,449 | the line ranges named there, module by module: 621 + 89 + 303 + 28 + 167 + 102 + 390 + 107 = 1,807 |
| the reader of a skill file (`skill_file.rs`) | 366 | `store/skill_package/folder.rs` lines 11-21, 77-397, 410-436: 359 |
| the declaration, the names, the forms, the life (`declaration.rs`, `lib.rs`, `forms.rs`, `life.rs`) | 695 | the REWRITE row: `skill/tables.rs` 81, `skill/mod.rs` 99, `skill_convert/tables.rs` 8, `skill_convert/mod.rs` 90, `oneiron-store/src/write_envelope/skill_record/` 1,577, `oneiron-verb-wire/src/skill/` 150, `oneiron-records/src/skill/` 112: 2,117 |
| save, fork, the state after the fit, the life moves, the settle of two versions in use, the load and its Record, the hook, the tier of a name (`body/mod.rs`, `body/write.rs`) | about 790 | `skill/doors.rs` 622, `skill_hub/install_transition.rs` 269, of the load `skill/loaded_revision.rs` 136 and the exact-load door of `skill/pack_load.rs` (about 150 of 729), the file check of `store/skill_package/folder.rs` 550-565 (16): about 1,200 |
| get, list, find with the site filter and the port, loads, call (`body/read.rs`) | 191 | the read doors of `skill_hub/site.rs` (about 250 of 385) and of `skill/call.rs` (about 250 of 487, the resolve; the run is the runner's): about 500 |
| the board's section of found skills: the port's forms (then 114 lines of `board_section.rs` with the window; now the crate `forms-board`), the window, the entry (38 lines of `body/read.rs`) | 152 | `context_board/capabilities.rs` 161 |
| total | about 3,680 (the files' lines; the budget tool counts 3,672 as code) | about 6,140 |

## Rules of the old files, and where they stand
- `skill/doors.rs`. Kept: a fork is a new version that names its parent, takes a name of its own (refused
  `skills.fork_keeps_name`), keeps its parent's tier, role and call, and its parent must be a skill the caller is shown;
  the same fork again writes nothing (the old "fork source content is already resident"); a version that replaces
  another carries a version label of its own (the old `SkillVersionKept`, refused `skills.version_kept` at a birth and
  at an admit; at a birth the refusal is now the design's wider install rule: the same name and version label with
  other bytes is refused whatever state the version of that label is in, and the same bytes again write nothing);
  only a version in use is replaced, only by one that is admitted, in the same batch; no caller asks for
  "replaced" by name; a replaced version takes no move but the come-back of a revert. CHANGED ON PURPOSE:
  `// CHOICE[skills-2]`, a person's save or fork is in use after the fit step (the old code bore every skill a
  candidate). NOT KEPT: the explicit supersede of a parent by its admitted fork (FIX 4463): a fork stands beside its
  parent, and the person archives the parent; the confidence cache (ONE-1738: `outcome-attribution`'s); the resident
  of a fork (an agent's own skills, below).
- `skill_hub/install_transition.rs`. Kept as the order of a birth: a version already held keeps its state (an exact
  duplicate writes nothing); a rule hit, then code that waits while `skills.hold_code_until_its_tests_pass` is on, then the
  fit: ready lands it, an ask and a no-fit leave a candidate. The old four hold reasons are one count (`hits`) and the
  analysis text kept in the version.
- The fit step (`fit_rule.rs`, called by a birth). The static scan of taken bytes is the hub's (`// NAMES[hubs]`): a
  birth hands the fit "no scan ran". What the caller holds: a person states the needs of what they save themselves;
  for every other writer a need the version in use does not name is not held.
- The old folder reader's check of a package's files (`store/skill_package/folder.rs`, `validate_source_files`, called
  at its line 23). KEPT: a path with a `.git` segment, in any case, is refused ("repository metadata cannot enter a
  skill folder"), in the one place a file's path is read. NOT KEPT, NEEDS THE CORE (SKILL-N4): the scan of every
  file's content for a secret. The old function calls the write door's secret scan of the whole engine
  (`batch/secret_scan`, about 4,100 lines of patterns: provider tokens, key blocks, recovery phrases, assignments).
  It is neither a rule of the skill code nor the hub's scanner: in the move it is the core's own write-time scan
  (its patterns are ported once, in the core's secret crate), and no call of the contract gives a body a scan of
  bytes, nor does the Gate run it on a pack's put. A copy of those patterns in this crate would be a second place
  for one mechanism. So TODAY NO SCAN OF CONTENT RUNS ON ANY SAVE, by hand or nested: a file with a string shaped
  like a secret lands as the fit step and the writer decide. When the core gives the scan, its hit is a hit of the
  fit step on EVERY birth (a candidate with `skills.candidate_on_hit`, as the brief's sentence 9 has it; the old
  code refused the package).
- A stale version (`skill_convert/stale.rs`; the lifecycle in `write_envelope/skill_record/lifecycle.rs`). The old
  machine has two documented reversals, one of them `Stale -> Active`, and the stale note says of itself that an
  owner who flipped the skill back to active ended the episode and that a fresh episode replaces the note. Carried:
  `skills.restore` by a PERSON brings a stale version back, also while its source is gone (an erased message does
  not come back); the state row then keeps how many gone sources that person accepted (`gone_seen`), the version
  loads again, and one more lost source makes it stale again. Any other caller's restore of a stale version is
  refused `skills.source_gone` while a source is gone. So the undo `skills.mark_stale` declares, `skills.restore`,
  is true, as the brief has it; the first build refused every restore while a source was gone. Proved on the pure
  rule only (a_persons_restore_brings_a_stale_version_back_while_its_source_is_gone_and_one_more_lost_source_makes_it_stale_again):
  no birth writes a source yet.
- The load (`skill/pack_load.rs`, `loaded_revision.rs`, `pack_load/measured.rs`). Kept: a run loads exactly the hash
  it names; a hash that moved and a version that is not in use refuse; the first load is the record, once per run and
  version (FIX 10110 holds by build: a version's text is never rewritten). NOT KEPT, each for its reason: the load of a
  candidate as a measured arm (FIX 7549, FIX 10306, FIX 10677) is the entry of `experiment.target` that runs a
  candidate on one case, built for a skill a model is trained by alone (its own section, below: an agent that follows
  a candidate on a case has no runner yet); the resident-bound fork that loads in place of the shared skill
  (FIX 10153) and an agent's own lessons beside its skills (`pack_load/actor_claim.rs`, FIX 9073, FIX 8643) are not
  built; the read set of a load (FIX 7017) is the Gate's; the witness of a delivered body (`skill/delivery.rs`,
  FIX 3608) is the runner's, and `whole` in a load row is the caller's statement; the links of saved text
  (`skill/saved_prose.rs`, FIX 1230) are the Gate's link finder.
- The protected tier (`skill_optimize/mod.rs` lines 64 to 91): `life::is_optimizer_target`, tested as in
  `experiment-loop`: marked protected is never a target, marked standard is, an unmarked version only when its birth
  shows an ordinary road (made from talk, taken from a hub); a missing mark is never read as standard. THE TIER IS
  THE NAME'S AND A PERSON'S MARK: a save marks a name protected only when its proved writer is a person, no save
  clears the mark, and every version of the name at the place reads it, whenever it was born (one fold over the
  versions of a name, read at an admit, at a fork and by every read). The first build read the copy a candidate
  took at its birth, so an agent could admit a candidate born before the mark. No new verb and no new frontmatter
  field marks a tier (the lead's ruling): a skill with no mark is no target of the optimizer, as the old
  positive-evidence rule has it. The entries of `experiment.target` keep the first half of that rule (a skill marked
  protected is no target) and owe the second: `CHOICE[skills-target]`.
- The skill file's reader, three lines of the second builder. (1) A nested field of `call:` that is no JSON is bare
  text, as the old reader has it, so `reference: 'run.js'` names a file WITH its quotes and is refused as no file of
  the tree: the old rule is carried in the one place a file is read. (2) The invocation hints of a coding agent are
  read and dropped: no verb shows them. (3) The bounds the old reader lacked (a need of 1 to 512 bytes, an empty
  string refused, the counts) stand as ceilings in code, each named in its refusal.

## Found by a test and mended: what the search indexes
The core's search indexes an Entity's fields by their words. The one field of a version held the pack's bookkeeping as
JSON, and with it English words (a role's name, the fit's analysis: "the caller does not hold"): a task's message
with a common word found EVERY skill, in `skills.find` and on the board. The field is now that JSON in hex, one token
no task's words meet; a skill is found by its name and its text alone (asserted in sentence 5's test and by the real
board's frame).

## The Grant the pack asks for itself
`skills.board_section` (the entry's own power) and the core's read power: the board's rules for a filler ask a filler
to hold `memory.read` itself, since the entry reads under the filler's own Grant. The three entries of
`experiment.target`, and two reads of the pack `train`, `train.list` and `train.read`, which `skills.target.run` asks
inside the caller's act: every holder on the way of a nested call holds its power. No job, no hearing entry yet.

## The port `experiment.target`, for a skill a model is trained by
A campaign of the pack `experiment` improves a skill as it improves any target. Its thing is ONE VERSION of the skill,
by its row; its versions are that one and the forks that descend from it, each by its content hash. All three entries
are reads, in `src/body/training.rs`: what they answer was saved and measured by verbs of its own.
- `skills.target.make` answers the fork that the change names (`skills.fork` wrote it), its hash and its row. It is a
  fork of the parent the campaign forks from: the link is the version's own parent, whose hash must be among the
  request's (`skills.not_a_fork`).
- `skills.target.compare` answers the text and the program: `SKILL.md` without the name and the version label, which a
  fork always has other ones of, and every file beside it. A fork that changes nothing else is its parent again, and
  the loop refuses it.
- `skills.target.run` answers what is measured already. It asks `train.list` and `train.read` for the runs, and takes
  the test of this campaign whose run followed the version and whose plan holds the case at the version of its row:
  the record that `train.test` wrote for the run's own result. It trains nothing and tests nothing. With no such test
  it is refused `skills.not_measured`, and says what to do. ONE PLAN FOR A CASE: where the campaign's tests asked it by
  two plans, the versions were not asked alike (`skills.several_plans`). THE FIRST TEST STANDS: a later one of the same
  version is not picked after it was seen. A run with a held-out row in its training part measures nothing.
- THE COST is the time the run's machine was taken, over every attempt (`occupied_ms`, as `train` names it), on the
  axis of that name. The loop's axes are parts of a million, the higher the better: an hour is half, and a dearer run
  never stands higher. An attempt whose end is not known leaves the axis with no value, so a floor on it says unknown.
- THE DIGEST IS THE LOOP'S. The records of a test are sealed: an act with a pack on its way is given none, this entry
  among them, so it answers the record's key and thirty-two zeros. The loop reads the record in the act of a person who
  may open it: whoever ran the test, or the Owner. Its own job may not, so a person confirms such a candidate by hand.
- WHO IS SHOWN A RUN: `train` shows it to whoever started it, and to the Owner inside another pack's act only when he
  turned on `train.owner_open.list` and `train.owner_open.read`. A resident who trained both versions measures them; the
  Owner who confirms turns the two on first.
- A run follows a version in use, so a person admits a resident's fork (it has a name of its own and replaces nothing)
  before it is trained. The verdict brings nothing into use: `skills.admit_on_verdict` is not built.
- The forms of `experiment-loop` are those of its crate `forms-experiment-loop` (`src/experiment_forms.rs`). Those of
  `train` are spelt again (`src/training_forms.rs`), as it has no forms crate, and are held to that pack's own bytes by
  tests (`src/body/training/tests.rs`). The whole way through the real
  packs, with a stand-in for the evaluator's worker: `hosts/home/tests/train_recipe_campaign.rs`.

## The owner's S44: code runs at once with a warning unless the Owner holds it
- A person's own save that brings code, a `scripts/` file or a callable's program, comes into use at once after the
  fit step, and its receipt ends in
  `skills.code_not_tested_yet`: the pack's word for the core's warning `pack.code_not_tested_yet` (a pack's words
  stand under its own name). The analysis kept with the version names the core's word and the key.
- The hold: the risky key `skills.hold_code_until_its_tests_pass` (boolean, off by default, true is stricter), the
  pack's own copy of the core's Setting `pack.hold_code_until_its_tests_pass` with its default and its risk. A body
  reads only its own pack's keys (`setting.unknown_key` for another's), so it cannot read the core's: need
  SKILLS-READ-CORE-HOLD. On, code waits as a candidate on a hit as before. It takes the place of
  `skills.fit.code_lands_in_use`, the same switch with the other sign. The declaration's version is 0.2.0: a
  changed key changes the declaration, and one name and version keep their first hash.
- Turned (red against the old body, green now): a_persons_save_that_carries_code_is_in_use_at_once_with_the_warning_and_a_candidate_on_a_hit_while_the_hold_is_on
  (was a_save_that_carries_code_lands_as_a_candidate_with_the_word_of_a_hit_whatever_the_sender_says_of_it);
  a_callable_in_use_is_resolved_by_exact_hash_to_its_program_with_the_calls_arguments_and_unfit_arguments_are_refused
  (its program is in use at once); code_alone_asks_only_while_the_hold_is_on (the fit rule);
  a_skill_file_a_pack_ships_in_its_own_job_needing_nothing_new_is_in_use_at_the_yes_and_a_candidate_while_the_hold_is_on (new;
  turned back by the mend below).
- TWO SWITCHES, as they are: until SKILLS-READ-CORE-HOLD lands, the Owner who turns on the core's
  `pack.hold_code_until_its_tests_pass` still gets this pack's code in use at once; only
  `skills.hold_code_until_its_tests_pass` holds it. Nothing runs a skill's tests: only a person's admit ends the hold.
- The mend after the second reading (red against the earlier body, green now). (1) A shipped file is no code by itself,
  and it lands in use only where its bytes are proved to be the file its pack's declaration pins; no call lets a body
  read another pack's declared files (need SKILLS-SHIPPED-PIN), so every shipped file is a candidate until a person
  admits it, and its origin is the pack's only when that pack's own act is the one its body called from
  (`CoreCalls::calling_pack`): bytes_a_packs_job_hands_in_other_than_its_declared_file_are_a_candidate_not_in_use,
  a_skill_file_a_pack_ships_in_its_own_job_is_a_candidate_until_a_person_admits_it_with_the_hold_on_or_off (turned).
  (2) Code that another pack's BODY hands in inside a person's act is bytes that body chose, not a person's import: a
  candidate with the hold off (code_another_packs_body_hands_in_inside_a_persons_act_is_a_candidate_with_the_hold_off).
  (3) Its twin: a clean save that body hands in over a name a person marked protected is a candidate, as an admit by
  no person would be refused (a_clean_save_another_packs_body_hands_in_over_a_protected_name_is_a_candidate_and_the_protected_version_stays).
  A fork is born by the same rule.
- Stand, not S44: an agent's save is a candidate (a_persons_save_is_in_use_after_the_fit_step_the_same_save_by_an_agent_is_a_candidate_and_each_receipt_names_the_writer_the_core_stamped,
  the_writing_agents_own_run_is_refused_at_admit_of_its_candidate_a_person_admits_it_and_revert_brings_the_earlier_version_back_and_the_later_one_is_a_candidate);
  a need no version in use names is a candidate (a_save_another_packs_body_hands_in_inside_a_persons_act_that_names_a_need_no_version_in_use_names_is_a_candidate_on_a_hit,
  the hook the_hook_before_an_admit_asks_only_for_a_candidate_that_names_more_needs_and_only_while_the_setting_is_on,
  and a_skill_file_a_pack_ships_in_its_own_job_is_a_candidate_of_that_pack_until_a_person_admits_it, whose file names
  two needs); two machines (when_two_machines_each_admitted_another_candidate_the_version_both_saw_stays_in_use_and_both_newcomers_are_candidates).
- Eight tests made a person's candidate by saving code; they now switch the hold on first, and their assertions are
  unchanged (`crate::gate::hold_code`).

## Choices, each marked in the code
- `CHOICE[skills-2]`: a person's direct save or fork is in use after the fit step.
- A skill a pack's own job ships, when it names a need no version in use names (the shipped file of the tests does),
  takes TWO words of a person: Check-in's yes to the job's held save, and the admit of the candidate it lands as
  (a new need is not the owner's S44: it stands). One that needs nothing new is a candidate too, until a body can
  check its bytes against its pack's pin (SKILLS-SHIPPED-PIN; the mend above).
- `CHOICE[skills-risky-keys]`: four keys are risky. Declared and read: `skills.fit.kind`,
  `skills.hold_code_until_its_tests_pass`, `skills.fit.advisory_ask`, `skills.protected.agent_or_verdict_admit`.
- `CHOICE[skills-line]`: a token of the index line is counted as four bytes (the old code names no measure).
- `CHOICE[skills-target]`: a skill marked protected is no target of a campaign, and an unmarked one is. The rule
  `life::is_optimizer_target` keeps an unmarked skill out too unless its birth shows an ordinary road, and today that
  is every skill: no verb writes the mark "standard" nor the two births it asks for. A campaign brings nothing into
  use, so that half is owed where a verdict would admit without a person (`skills.admit_on_verdict`).
- `CHOICE[skills-9]`: a name has one version in use at a place. When the rows hold more (two machines each brought
  another version into use before they met), every newcomer READS as a candidate and the version they all replaced
  reads as in use again; two first versions of a name are both candidates. The rule reads the rows alone, so every
  machine answers alike; the next admit or save in use writes it down (the rivals step back in the same batch).
  Proved on two paired machines:
  when_two_machines_each_admitted_another_candidate_the_version_both_saw_stays_in_use_and_both_newcomers_are_candidates.
  A hearer of `skills.state` reads the STORED state of one row; the settled state is what `skills.get` and
  `skills.list` answer.
- An agent that wrote a candidate does not admit it (`skills.writer_admits`); a person admits their own candidate (a
  vault with one person must work).
- An archive of a version in use that replaced another gives the name back to that one: so `skills.archive` is the
  true undo of `skills.save`.
- A filler of `skills.rank` never fails a find: not installed, off, held or refused, the find answers the search's order.
- A VERSION LABEL holds its bytes in every state (the design's install rule: a name and a version label stand for
  one set of bytes). So a rejected or archived candidate keeps its label: a later save of that label with other
  bytes is refused `skills.version_kept` until that version is erased; a new label saves at once. Wanted, not a gap.
- TWO MACHINES that load one run and version before they meet each put a Record at one key (its origin is
  `load/<version><run>`). Not tried in a test; what the core does at that merge is the core's.
- `skills.load` is class `checkin.class.reversible_work` (work inside the vault: no send, no spend) with
  `Undo::OneWay` (no verb takes back what a run was shown). Two axes, both honest: a one-way verb never goes with no
  ask in a pack's own job (the lead's ruling 1), so the pair is stricter than either alone.

## NOT done, each with its reason
- `skills.from_talk` (the REWRITE row) and with it sentences 6 (first half) and 7: it waits for the pack `talk`,
  whose message kinds are not published (`model-routing` is in the base now). THE STALE RULE IS WRITTEN, REACHED BY
  NO BIRTH, PROVED BY NO TEST THROUGH THE GATE, AND WAITS FOR THE PACK `talk`: every birth writes no source, so
  `sources_seen` never counts a gone one, `skills.mark_stale` always refuses, and the state `Stale`, the word
  `skills.source_gone`, the receipt word `skills.stale` and the stale branches of load and restore are reached by
  no verb. No input field was added for it. Built for it: the selection and neighbour rules (`talk_selection.rs`),
  the birth with an origin, the stale rule and its undo.
- A SAVE NESTED IN ANOTHER PACK'S VERB (the lead's ruling on the second mend). A mark (`protected: true`), an admit
  and the restore of a stale version count as a person's only when a person at the door calls that verb: a call that
  another pack's body makes inside a person's act for another verb (the core says so: `CoreCalls::called_by_a_body`)
  is a call of no person, so the mark marks nothing and the admit and the stale restore meet the refusal a caller who
  is no person meets. A SAVE so nested comes into use after the fit step when the fit finds nothing, as a take from a
  hub does, and the core stamps the person who started the act as its writer; but the fit's rules run on it as on a
  save by anyone who is no person: a need that the version in use of the name does not name makes it a candidate
  (`skills.candidate_on_hit`); code, or a name a person marked protected, makes it a candidate (`skills.candidate`).
  Proved through the base host: a_clean_save_another_packs_body_hands_in_inside_a_persons_act_lands_in_use_after_the_fit_step,
  a_save_another_packs_body_hands_in_inside_a_persons_act_that_names_a_need_no_version_in_use_names_is_a_candidate_on_a_hit,
  a_protected_mark_another_packs_body_hands_in_inside_the_owners_act_marks_nothing_and_the_owners_own_mark_does,
  an_admit_another_packs_body_makes_inside_the_owners_act_is_refused_as_a_call_of_no_person_and_the_owners_own_admit_lands.
  The stale restore reads the same `Act::by_a_person`; its test through the Gate waits for the pack `talk` (no birth
  reaches Stale). No scan of content runs on any save today (SKILL-N4, the Gate's).
- A FIND AT A PROJECT (SKILL-L5, NOT PASSED): a call at a project reads what the view gives the caller there and the
  body cuts its rows to the call's place, so a shipped skill kept at the vault's level is not found from a project.
  The core takes it as a designed piece (a kind declares that its rows kept at a place are shown to acts at the
  places under it); nothing is built round it here.
- The modules no verb calls yet stay, each waiting for the verb or the pack named: `answer_check.rs` (the check of a
  callable's answer in chunks: the runner of `code-mode` and `sandbox-runner`); `admission_rules.rs` (the held-out
  win and the tree-only edit: `skills.admit_on_verdict`; the ask's surface: the entry of `hubs.taker`, pack `hubs`);
  `talk_selection.rs` (`skills.from_talk`, pack `talk`); `site_folder.rs`'s `route_matches`, seeds and notes (the site
  seed of the browser's pack); `life::is_optimizer_target` (`skills.admit_on_verdict`). About 900 lines of code: count
  them apart when new lines are set against old ones.
- `skills.fit.kind` is declared not comparable; the brief has the stricter win (`owner_asked` over `rule_fit`). The
  key is kept at the vault alone today, so no second place can loosen it: the rule is owed the day a second kind of
  place is declared for it.
- The stricter steps for this pack, checked point by point: installing a skill is apart from running its code (no
  verb of this pack runs a program; `skills.call` resolves one for its runner); a clean skill with no code is in
  use after its fit with no test wait (a person's save; an agent's is a candidate, as the design has it); the same
  name and version with other bytes is refused (mended in this run, above); a matching one-line description
  refuses nothing. Code is in use at once with a warning unless the Owner holds it (the owner's S44, below).
- Nothing in the pack, its tests or its notes pins a wait of an erase, a final put-out or an end of a Delegate.
- `skills.admit_on_verdict` and the heard delete of a message: one hearing entry will do both (the guide allows one);
  no kind of `experiment-loop` or `talk` is published, so nothing is declared. `skills.admit.on_verdict` is not declared.
- The entry that fills `hubs.taker`: no form published. Built for it: the birth through the fit step.
- Of the board's section (`context_board/capabilities.rs`): "a loaded body stays for the session" is NOT kept. The
  request of `board.section.fill` names no run, so the entry cannot tell which loads are the session's; it answers
  the skills the turn's message finds, on the query part, and no row on the state part. A filter of the reader's
  layout by a class or a group shows no row here: a body is not told a writer's class or a group's members.
- Residents (an agent's own skills and lessons beside the shared ones) and the keys `skills.load.bodies_first`,
  `skills.call.cases_kept`, `skills.from_talk.*`: no code reads them yet, so they are not declared.
- The hook's ask through the base host: an agent's write is held by Check-in for a person, and the hook's ask is the
  same one ask, so a test through the host cannot tell them apart. The hook's own answer is proved on a bench
  (`hook_bench`); the first version of the hook read the input frame as the arguments and never asked.
- A member on a second machine (SKILL-N3): her role gives the pack's preset there once that machine was opened
  again after the copy that brought the pack in; the two-machine test does so and gives her only the admit by name.
  Without that reopen her `skills.get` there is still refused `grant.missing_power`.
- A run that loaded a newcomer while one machine held it in use is refused its next load once the rows settle it as a
  candidate (the life loads a replaced version for such a run, not a candidate).
- A person's mark "standard" on a hand-written skill, and a read of the fit's analysis: no verb yet.

## The names other packs lean on
In full, with every form in field order, in the lead's shared page of this pack's names. In short: a pack ships
`skills/<name>/SKILL.md`, declares it in `d.files`, and until the core serves one pack's file to another pack's body
(G14) hands the bytes to `skills.save`; the port `skills.rank` with one operation `skills.rank.score`, its filler
named by the Setting `skills.rank.filler`; the read verbs `skills.get`, `skills.list`, `skills.find`, `skills.loads`,
`skills.call`; the writes `skills.load`, `skills.save`, `skills.fork`, `skills.admit`, `skills.reject`,
`skills.revert`, `skills.archive`, `skills.restore`, `skills.mark_stale`; the kinds others hear, `skills.skill` and
the Record `skills.load` (`skills.state` and `skills.load_row` are no longer heard); the entry `skills.board_section`,
which only the core calls, through the board's port; and the entries `skills.target.make`, `skills.target.run` and
`skills.target.compare`, which the experiment loop alone calls, through its port, for a campaign whose target names the
filler `skills`. An outside crate: `url` at 2.5.9, brought by the first run for a site's origins (already in the
workspace's lock; no new build).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: An admit made by another pack's body inside a person's act is no person's decision and is refused. Guard: `tests/real_vault/main.rs::other_packs::an_admit_a_body_makes_inside_a_persons_act_is_no_persons_decision`. Break: in `src/body/mod.rs`, `by_a_person`, `self.in_a_persons_act() && !self.core.called_by_a_body()` becomes `self.in_a_persons_act()`.
- **read/write beyond grant**: A body save in a person's act lands in use only when clean, codeless and unprotected; otherwise it waits as a candidate. Guard: `tests/real_vault/main.rs::other_packs::a_body_save_with_code_over_a_protected_name_or_shipped_waits_as_a_candidate`. Break: in `src/body/write.rs`, `birth`, `let a_body_may = act.in_a_persons_act() && !shipped && !code && (protected != Some(true) || act.flag(&keys::PROTECTED_AGENT_ADMIT));` becomes `let a_body_may = act.in_a_persons_act();`.
- **read/write beyond grant**: An agent may not admit a candidate of a protected name while the agent-admit setting is off; only a person admits it. Guard: `tests/real_vault/main.rs::gate::an_agents_admit_of_a_protected_skill_is_refused`. Break: in `src/body/write.rs`, `life_move`, `if !by_a_person && version.tier == Some(true) && !act.flag(&keys::PROTECTED_AGENT_ADMIT) {` becomes `if false && !by_a_person && version.tier == Some(true) && !act.flag(&keys::PROTECTED_AGENT_ADMIT) {`.
