# pack-skills: notes after the first build

Three numbers (`tools/crate_seconds.sh pack-skills`, JOBS=4, three runs, each the median of 3 checks, on the builders'
machine shared with other builders, its load between 35 and 50, after the merge of the landed base): check after a
one-line edit 0.63 s (0.61 to 0.63; before the merge, under a load of 25, 0.42 s); tests, build and run, 3.84 s (3.69
to 3.94; the 20 tests through the base host run in 1.8 to 2.4 s); lines of Rust 5,435 (code 3,571, tests 1,864, by
`tools/check_budget.py`). The estimate of the brief was 8,500 lines for the whole pack; what is built stands for
about 6,120 old lines (table below). 82 tests: 62 in `src/` (named cases and properties of the pure rules, 18 of the
skill file's reader, the declaration, the life, the board section's window, the hook and the settle rule on a
bench) and 20 through the Gate in ONE binary (`tests/real_vault/`).

## The gate (the brief, section 6)
| # | sentence | state | test, or the need |
|---|----------|-------|-------------------|
| 1 | a person's save is in use after the fit step; an agent's is a candidate; each receipt names the writer the core stamped | PASSED | a_persons_save_is_in_use_after_the_fit_step_the_same_save_by_an_agent_is_a_candidate_and_each_receipt_names_the_writer_the_core_stamped |
| 2 | a run loads the exact hash; after a changed byte that run still reads the old hash and a new run loads the new one | PASSED | a_run_loads_the_exact_hash_it_names_and_after_a_changed_byte_is_saved_that_run_still_reads_the_old_hash_and_a_new_run_loads_the_new_one |
| 3 | the writing agent's own run, and a child run it started, are refused at admit; a person admits; revert brings the earlier back | PASSED without the child run; the child run NOT PASSED, G76 (a body is handed no lineage of the act) | the_writing_agents_own_run_is_refused_at_admit_of_its_candidate_a_person_admits_it_and_revert_brings_the_earlier_version_back_and_the_later_one_is_a_candidate |
| 4 | after a close and a reopen one tick does the owed admit on a heard verdict once; stale when the version in use moved | NOT PASSED | waits for the pack `experiment-loop` (its kind `experiment.verdict` and its forms are not published); no entry is declared |
| 5 | a second reader with no Grant at the skill's place gets nothing from list, find or load | PASSED | a_second_reader_with_no_grant_at_the_skills_place_gets_nothing_from_list_find_or_load_for_it |
| 6 | a skill made from talk names its messages; the delete of one makes it stale and the next load is refused; an erase reaches its load rows and its lineage | the erase PASSED; the first half NOT PASSED | an_erase_of_the_skill_reaches_its_load_rows_its_state_and_its_lineage_with_the_body_switched_off; the first half waits for the packs `talk` (not published) and `model-routing` (not in this branch's base): `skills.from_talk` is not built |
| 7 | money leaving: `skills.from_talk` takes its hold through `model.generate` on the caller's line | NOT PASSED | MW-1 (a paid model call), and `skills.from_talk` is not built |
| 8 | a callable's program that calls a verb its caller may not call is refused at that verb; the receipt names the caller | NOT PASSED | G34, and waits for the packs `code-mode` and `sandbox-runner` (the runner). What this pack owes it is built and proved: a_callable_in_use_is_resolved_by_exact_hash_to_its_program_with_the_calls_arguments_and_unfit_arguments_are_refused (the answer holds a program, a tier and a shape: no secret, no file) |
| 9 | bytes taken from a hub with a rule hit land as a candidate with `skills.candidate_on_hit`; what the sender says changes nothing | NOT PASSED | waits for the pack `hubs` (`hubs.taker` and the scan's forms). The fit step's own hit is proved with no hub: a_save_that_carries_code_lands_as_a_candidate_with_the_word_of_a_hit_whatever_the_sender_says_of_it |

The four every pack owes. Installed and used with no step by hand: every test installs with the core's verb and one
tick. Close, reopen and tick: after_a_close_a_reopen_and_a_tick_the_same_versions_stand_once_and_a_repeated_save_writes_nothing.
A second reader: sentence 5's test (no Grant at the place; a member of another place with the powers there). An erase
with the body switched off: sentence 6's test, by a scan of every stored row for the text, the name, the description,
a file's path and the content hash, after asserting where they sat; and the same for a version an agent saved
through a held act (an_erase_of_a_version_an_agent_saved_through_a_held_act_leaves_no_word_of_it).

Other doors proved through the base host: THE BOARD'S SECTION OF FOUND SKILLS AGAINST THE REAL BOARD
(the_real_board_builds_a_frame_whose_skills_section_shows_the_skill_in_use_that_the_turns_message_finds, with the
board's forms compared byte for byte: the_forms_of_the_boards_port_spelt_in_this_pack_are_the_boards_own_byte_for_byte);
every move of the life in one walk, one version in use at most after each
(after_every_move_of_a_walk_through_the_life_the_name_has_one_version_in_use_at_most); design choice 9 on two machines
(below); the fork law (a_fork_takes_its_own_name_names_its_parent_keeps_the_text_the_needs_and_the_tier_and_the_parent_stands);
the declared undos (archive_and_restore_undo_each_other_and_a_rejected_candidate_is_kept_as_evidence); the risky key of
the protected tier (an_agents_admit_of_a_protected_skill_is_refused_naming_the_setting_that_would_let_it_through); site
skills (find_for_a_page_gives_only_the_site_skill_whose_site_json_names_the_exact_origin); and, with two stand-in packs
that spell this pack's published forms again, the shipped skill file by both roads and the port `skills.rank`
(`tests/real_vault/other_packs.rs`).

## What a version is, in rows
- ONE VERSION is one Entity of Memory (`skills.skill`) with a text document: the whole `SKILL.md`. It is written once
  and never again; a changed byte is a new version beside it. Its id is made from the act that saved it, never from
  the text or its hash. Its one field holds, as JSON read by name, the version label, the one-line description, the
  content hash, the parent, the role, the needs, the origin, the tier mark, a callable's contract and the fit's analysis.
- WHERE IT STANDS is one row of `skills.state`, keyed `<the version's stored id>/state`: a state, moments, ids. The six
  states and every move are one table (`src/life.rs`); the old code kept two fields (a lifecycle and an approval).
- A LOAD is one row of `skills.load_row`, keyed `<id>/load/<the run's stored id>`: the run, the version, the hash,
  line or whole body, the moment of the first load.
- A FILE beside `SKILL.md` is one row of `skills.file`, keyed `<id>/file/<its number in path order>`, with its large
  bytes. The path is in the row, not in the key: a key outlives its row (the erase test found the path in the Gate's
  receipts and in the erase mark while it sat in the key).
- The three tables are read by anyone in the row's place. A state and a load are so that another pack can hear them
  (a hearer is told only such a table). A file's row is so because of SKILL-N1. They hold no word of the text.

## What stays after an erase, and why
Nothing of the pack's. The version's kind names the three tables as erased with it and each key starts with the
version's stored id, so the Owner's erase takes the Entity, its document, its index entries, its lineage, its state, its
loads, its files and their large bytes, with the body switched off. What the core keeps: Memory's erase mark (the
version's id and the keys of its rows: ids and numbers) and the Gate's receipts (keys, no content). The answers of
`skills.save`, `skills.fork` and `skills.load` name the content hash, a fingerprint of the text, so the three verbs
say `answer_not_kept`: the first erase test found the hash in the Gate's kept answers. A read's answer is not kept.
NOT COVERED: a run's id in a load row is the caller's statement (G15: no read of a run's record); a load row goes with
the version's erase and not with the run's.

## Old lines (the old repository at fc850abbb26)
| piece | new (code) | old it stands for |
|-------|-----------|-------------------|
| the pure rules of the first run (`PORTED.md`: answer_check, callable, fit_rule, needs, talk_selection, fork_identity, site_folder, admission_rules) | 1,449 | the line ranges named there, module by module: 621 + 89 + 303 + 28 + 167 + 102 + 390 + 107 = 1,807 |
| the reader of a skill file (`skill_file.rs`) | 366 | `store/skill_package/folder.rs` lines 11-21, 77-397, 410-436: 359 |
| the declaration, the names, the forms, the life (`declaration.rs`, `lib.rs`, `forms.rs`, `life.rs`) | 695 | the REWRITE row: `skill/tables.rs` 81, `skill/mod.rs` 99, `skill_convert/tables.rs` 8, `skill_convert/mod.rs` 90, `oneiron-store/src/write_envelope/skill_record/` 1,577, `oneiron-verb-wire/src/skill/` 150, `oneiron-records/src/skill/` 112: 2,117 |
| save, fork, the state after the fit, the life moves, the settle of two versions in use, the load, the hook (`body/mod.rs`, `body/write.rs`) | 700 | `skill/doors.rs` 622, `skill_hub/install_transition.rs` 269, and of the load `skill/loaded_revision.rs` 136 and the exact-load door of `skill/pack_load.rs` (about 150 of 729): about 1,180 |
| get, list, find with the site filter and the port, loads, call (`body/read.rs`) | 191 | the read doors of `skill_hub/site.rs` (about 250 of 385) and of `skill/call.rs` (about 250 of 487, the resolve; the run is the runner's): about 500 |
| the board's section of found skills: the port's forms spelt again, the window, the entry (`board_section.rs` 114 of code, and 38 lines of `body/read.rs`) | 152 | `context_board/capabilities.rs` 161 |
| total | about 3,580 (the files' lines; the budget tool counts 3,571 as code) | about 6,120 |

## Rules of the old files, and where they stand
- `skill/doors.rs`. Kept: a fork is a new version that names its parent, takes a name of its own (refused
  `skills.fork_keeps_name`), keeps its parent's tier, role and call, and its parent must be a skill the caller is shown;
  the same fork again writes nothing (the old "fork source content is already resident"); a version that replaces
  another carries a version label of its own (the old `SkillVersionKept`, refused `skills.version_kept` at a birth and
  at an admit); only a version in use is replaced, only by one that is admitted, in the same batch; no caller asks for
  "replaced" by name; a replaced version takes no move but the come-back of a revert. CHANGED ON PURPOSE:
  `// CHOICE[skills-2]`, a person's save or fork is in use after the fit step (the old code bore every skill a
  candidate). NOT KEPT: the explicit supersede of a parent by its admitted fork (FIX 4463): a fork stands beside its
  parent, and the person archives the parent; the confidence cache (ONE-1738: `outcome-attribution`'s); the resident
  of a fork (an agent's own skills, below).
- `skill_hub/install_transition.rs`. Kept as the order of a birth: a version already held keeps its state (an exact
  duplicate writes nothing); a rule hit, then code that waits while `skills.fit.code_lands_in_use` is off, then the
  fit: ready lands it, an ask and a no-fit leave a candidate. The old four hold reasons are one count (`hits`) and the
  analysis text kept in the version.
- The fit step (`fit_rule.rs`, called by a birth). The scan of taken bytes is the hub's (`// NAMES[hubs]`): a save by
  hand hands the fit a clean scan. What the caller holds: a person states the needs of what they save themselves; for
  every other writer a need the version in use does not name is not held.
- The load (`skill/pack_load.rs`, `loaded_revision.rs`, `pack_load/measured.rs`). Kept: a run loads exactly the hash
  it names; a hash that moved and a version that is not in use refuse; the first load is the record, once per run and
  version (FIX 10110 holds by build: a version's text is never rewritten). NOT KEPT, each for its reason: the load of a
  candidate as a measured arm (FIX 7549, FIX 10306, FIX 10677) is the entry of `experiment.target` that runs a
  candidate on one case (waits for `experiment-loop`); the resident-bound fork that loads in place of the shared skill
  (FIX 10153) and an agent's own lessons beside its skills (`pack_load/actor_claim.rs`, FIX 9073, FIX 8643) are not
  built; the read set of a load (FIX 7017) is the Gate's; the witness of a delivered body (`skill/delivery.rs`,
  FIX 3608) is the runner's, and `whole` in a load row is the caller's statement; the links of saved text
  (`skill/saved_prose.rs`, FIX 1230) are the Gate's link finder.
- The protected tier (`skill_optimize/mod.rs` lines 64 to 91): `life::is_optimizer_target`, tested as in
  `experiment-loop`: marked protected is never a target, marked standard is, an unmarked version only when its birth
  shows an ordinary road (made from talk, taken from a hub); a missing mark is never read as standard. A save marks a
  name protected and no save clears the mark; the mark "standard" has no verb yet.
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
to hold `memory.read` itself, since the entry reads under the filler's own Grant. No job, no hearing entry yet.

## Choices, each marked in the code
- `CHOICE[skills-2]`: a person's direct save or fork is in use after the fit step.
- `CHOICE[skills-risky-keys]`: four keys are risky. Declared and read: `skills.fit.kind`,
  `skills.fit.code_lands_in_use`, `skills.fit.advisory_ask`, `skills.protected.agent_or_verdict_admit`.
- `CHOICE[skills-line]`: a token of the index line is counted as four bytes (the old code names no measure).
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

## NOT done, each with its reason
- `skills.from_talk` (the REWRITE row) and with it sentences 6 (first half) and 7: it needs a nested `model.generate`
  (the pack `model-routing` is not in this branch's base, so no request can be compared byte for byte) and the kinds
  of `talk`. Built for it: the selection and neighbour rules (`talk_selection.rs`), the birth with an origin, the stale
  rule (a version whose source is gone does not load and is marked stale only on that proof, never on a caller's word).
- `skills.admit_on_verdict` and the heard delete of a message: one hearing entry will do both (the guide allows one);
  no kind of `experiment-loop` or `talk` is published, so nothing is declared. `skills.admit.on_verdict` is not declared.
- The entries that fill `experiment.target` and `hubs.taker`: no form published. Built for them: the fork, the two
  texts of two versions (`skills.get`), the target rule, the birth through the fit step.
- Of the board's section (`context_board/capabilities.rs`): "a loaded body stays for the session" is NOT kept. The
  request of `board.section.fill` names no run, so the entry cannot tell which loads are the session's; it answers
  the skills the turn's message finds, on the query part, and no row on the state part. A filter of the reader's
  layout by a class or a group shows no row here: a body is not told a writer's class or a group's members.
- Residents (an agent's own skills and lessons beside the shared ones) and the keys `skills.load.bodies_first`,
  `skills.call.cases_kept`, `skills.from_talk.*`: no code reads them yet, so they are not declared.
- The hook's ask through the base host: an agent's write is held by Check-in for a person, and the hook's ask is the
  same one ask, so a test through the host cannot tell them apart. The hook's own answer is proved on a bench
  (`hook_bench`); the first version of the hook read the input frame as the arguments and never asked.
- A member on a second machine: there the pack's preset for her role was not in force (`skills.list` refused
  `grant.missing_power`); the two-machine test gives her powers by name (SKILL-N3, cause not chased).
- A run that loaded a newcomer while one machine held it in use is refused its next load once the rows settle it as a
  candidate (the life loads a replaced version for such a run, not a candidate).
- A person's mark "standard" on a hand-written skill, and a read of the fit's analysis: no verb yet.
- The place: a call at a project does not see a skill kept at the vault's level (a body cuts its rows to the call's
  place). A line for the lead; nothing was built around it.

## The names other packs lean on
In full, with every form in field order, in the lead's shared page of this pack's names. In short: a pack ships
`skills/<name>/SKILL.md`, declares it in `d.files`, and until the core serves one pack's file to another pack's body
(G14) hands the bytes to `skills.save`; the port `skills.rank` with one operation `skills.rank.score`, its filler
named by the Setting `skills.rank.filler`; the read verbs `skills.get`, `skills.list`, `skills.find`, `skills.loads`,
`skills.call`; the writes `skills.load`, `skills.save`, `skills.fork`, `skills.admit`, `skills.reject`,
`skills.revert`, `skills.archive`, `skills.restore`, `skills.mark_stale`; the kinds others hear, `skills.state` and
`skills.load_row`; and the entry `skills.board_section`, which only the core calls, through the board's port. An outside crate: `url` at 2.5.9, brought by the first run for a site's origins (already in the
workspace's lock; no new build).
