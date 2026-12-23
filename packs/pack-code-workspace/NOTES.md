# pack-code-workspace (`workspace`): notes of the first build and of the mend run

## The three numbers
- SMALL CODE: this build added 861 lines of Rust, tests apart (body 366, forms 195, declaration 85, leaned forms 53,
  the save's plan 49, names 113), for the old `crates/oneiron/src/store/checkout_lease.rs` (360),
  `crates/oneiron-verb-wire/src/code_view/` (45) and `crates/oneiron/src/code_view/fork.rs` (184): 589 old lines of
  the REWRITE rows built so far, and the lease of the DROP row (1,478 lines in `CK/lease/` and
  `task_verb/checkout_facts.rs`), whose invariant is now one inner call of `tasks.get`. The ported pure rules of
  PORTED.md (730 lines for 1,004) stay as they were. Tests: 408 lines (113 in `src/tests.rs`, 295 under `tests/`).
- GOOD FOR CI: on the builders' machine, `python3 -I tools/test_change.py pack-code-workspace`: 39 tests (26 of the
  crate, 13 under `tests/`), 8.7 s warm at the first mend run; at the third 78.4 s for the first build after a merge of the
  core (load near 75), then 5.6 s warm after a one-line edit (load near 66). `cargo check -p pack-code-workspace` after a one-line edit: 1.2 s, 1.16 s, 0.92 s (three runs,
  load near 93). `tools/crate_seconds.sh`: check 1.33 s, workspace 5.33 s, tests 9.86 s, 2,401 lines with its tests.
- UNTANGLED: the crate names `core-pack-api`, `serde` and `postcard`; its tests name `proofs-host`, `core-gate`,
  `core-secret`, `core-pack`, `core-vault`, `proptest` and the landed packs `tasks` and `code` (whose verbs it calls).
  `check_order`: 0 faults; `lint_boundaries`: no line for this crate; `check_budget`: within.

## What an area is (CHOICE[CWS-1])
An area is a row of the table `workspace.area`, written FROM its repository's Entity row (`ReaderRule::ReadersOfSources`):
a reader who is not shown the repository is not shown the area, and the repository's erase takes the row. The row
holds the repository, the commit it was opened at, its form (`files`, `git`), the TASK and the TRY that holds it, the
try it goes on from, its state (`Filling`, `Ready`, `Saving`, `Kept { why }`, `Closed`, `Dropped`), the ONE change its
saves write under, the paths saved, the paths a drop would lose, and the machine (`None` until G38/G13).
The pack keeps no holder, fence number or clock: who holds an area is the open try of its task, read from `tasks.get`
in every act that needs it (as `merge-queue` reads a hold's try). The act's context names no try (CWS-N2), so save,
close and adopt take the try the caller acts as (`acting_as`) as the CALLER'S WORD: refused unless it is the area's
try (for adopt: a NEW try), the open try of the task, and held by this caller. The word alone proves nothing: a run
that names ANOTHER of its own person's open tries is not told apart from that try until the core names the try.
An area is opened AT its repository's place (`workspace.outside_the_repository` or `workspace.not_there` otherwise;
the brief: the place from the input, the repository's project): the job reads a task's try at the row's place, and
the Gate refuses its act any other (`gate.outside_the_place`). The open
reads the commit's tree with `code.read` in the caller's own act: a commit not of the repository, or not readable
by the caller, is `workspace.not_there`. `code` offers no read of a commit alone, so this read carries the whole
tree map and reads every manifest of the commit: its cost grows with the repository's tree, at every open (a read of
a commit alone is a read `code` does not offer yet).
`LayRequest` names the holder; no door reads through their view yet, and the fill runs as the pack (NEED[G38]).

## The gate, sentence by sentence (the brief, section 6)
| sentence | state | test or need |
|---|---|---|
| 6.1 open at a commit of three files: the files in the folder, the row ready | NOT PASSED | G38 (no filler of plain files; the real port answers `gate.not_a_filler`) |
| 6.2 change one file, end the try: a fork under one change, the folder gone, no pointer moved | NOT PASSED | G38 (the folder), G37 of `code` (a file is no document: no fork), G89 (the save at the try's end) |
| 6.3 stop between save and delete: after a reopen and a tick the salvage deletes the folder, no second fork | NOT PASSED | G38 (the folder); the state logic as far as rows carry it: `sentence_6_an_area_whose_save_cannot_be_done_is_kept_with_the_reason_and_no_move_of_the_packs_own_deletes_it` (reopen, two salvages, the row unchanged) and the property `a_repeated_save_plans_no_second_fork_for_a_saved_path` (the plan's dedup only; the old FIX 3520, the erase of an actor from forks, is not carried) |
| 6.4 the fill lays only what the holder may see | NOT PASSED | G38 |
| 6.4 a reader who may not read the repository's project gets no area from `workspace.list` | PASSED | `sentence_4_a_reader_who_may_not_read_the_repositorys_project_gets_no_area_from_workspace_list` |
| 6.4 the open checks the commit against the repository and the holder's read | PASSED (the check) | `sentence_4_an_open_that_names_a_commit_of_a_repository_the_holder_may_not_read_is_refused_and_writes_no_area`, `sentence_4_an_open_that_names_a_commit_of_another_repository_the_holder_can_read_is_refused_and_writes_no_area`; the fill's own read through the holder's view: G38 |
| 6.4 a second try that saves an area it does not hold gets `workspace.held_by_another` | PART (CWS-N2) | proved for two persons, `sentence_4_a_second_try_that_calls_workspace_save_on_an_area_it_does_not_hold_gets_workspace_held_by_another`, and for one person's honest second try, `sentence_4_one_person_with_two_tries_whose_second_try_saves_naming_itself_gets_workspace_held_by_another`; a run that names another of its own person's tries is not told apart before CWS-N2; the gap itself is recorded by `need_cws_n2_one_persons_second_try_that_names_the_first_try_in_acting_as_saves_today` (Done today; it turns round with CWS-N2) |
| 6.5 erase one source file: its bytes gone from every folder | NOT PASSED | G38 |
| 6.6 a save that cannot be done keeps the area with the reason; no move of the pack's own deletes it | PASSED (rows) | `sentence_6_an_area_whose_save_cannot_be_done_is_kept_with_the_reason_and_no_move_of_the_packs_own_deletes_it`; the folder itself: G38 |
| 6.6 `workspace.drop` asks | PASSED | `sentence_6_a_members_workspace_drop_asks_and_the_area_goes_only_after_the_yes` (a member given the power by `Vault::give`: held for Check-in's ask of `delete_items`; after the no the area stays kept, after the yes it is dropped); the drop declares `Loss::DataWithNoCopy` (unit test) |
| 6.6 its receipt names the files that were lost | NOT PASSED | G38: no filler names a file, so the receipt answers `Lost::NotKnown` (`sentence_6_workspace_drop_is_given_by_name_and_its_receipt_names_what_would_be_lost_as_far_as_rows_can_name_it` proves only that) |
| 6.7 a blueprint's command and the language server behind the fence | NOT PASSED | G23 (and G179 for the server); `workspace.service.ask` and `workspace.blueprint.set` are not declared |
| 6.8 `workspace.adopt` names the try it goes on from; a late save of the old holder is refused | PART (CWS-N2) | proved for two persons, `sentence_8_workspace_adopt_a_new_try_takes_a_kept_area_and_names_the_try_it_goes_on_from_and_a_late_save_of_the_old_holder_is_refused`, and for one person's honest stale run, `sentence_8_after_one_persons_new_try_adopts_the_area_a_late_save_naming_the_old_try_is_refused`; a stale run that names its person's NEW try is not told apart before CWS-N2 |

The four every pack owes: installed and used with no step by hand (every test's set-up: `install` and ticks only);
close, reopen and tick (6.6's test); a second reader (6.4's list test: a member of another project at their place,
the same person at the repository's place without the power, a person with no Grant); the erase
(`an_erase_of_the_repository_takes_its_areas_with_the_body_switched_off`).

## The readings' mends (not sentences of the gate)
- A live area is never kept for a drop: `sentence_6_an_area_whose_task_is_outside_the_repositorys_project_is_never_opened_and_a_live_area_is_not_kept`.
- A save that stops with no fresh list leaves no older list of unsaved paths: `a_save_that_stops_with_no_fresh_list_leaves_no_older_list_of_unsaved_paths`.

## The save (CHOICE[CWS-3]), on values
The holder's `workspace.save` (and `workspace.close`, and the salvage for an area whose try ended) asks the filler
`workspace.form.changed` what changed since the commit the area was opened at. An uncertain answer keeps the area
(CWS-I1; FIX 8654). The plan (`save_plan.rs`) takes each path once, skips a path already saved under the area's change
(a repeat writes no second fork), refuses a path outside the repository (the one containment grammar of
`blueprint_values.rs`) by keeping the area. The FIRST save opens ONE change with `code.change.open` (the real call;
its text names no content) and keeps its id in the row; every later save goes on under it. It then reads the files
back (`workspace.form.read_back`) and would write each as a fork of its document: NEED[G37] of `code` (a file of a
repository is not a document yet), so it stops there, half done, and the area is kept with `workspace.save_failed`
and the unsaved paths. A refusal of the filler or of `code` keeps the area with that word (today
`gate.not_a_filler`). `workspace.save`'s undo is `code.change.withdraw`.

## Choices
- CHOICE[CWS-1], [CWS-3], [CWS-9]: as the brief. [CWS-5], [CWS-8]: not reached (G38, G23).
- CHOICE[CWS-10]: `workspace.salvage.every` is a cadence map, every 60,000 ms by default: the brief's "0: only when the
  machine starts" cannot be declared (a cadence of 0 is refused, `schedule.never_fires`; CWS-N1). The old code had no
  cadence; this number is the pack's and a key.
- The salvage reads `workspace.at_end` at the vault alone (only the job reads it). The brief offers it at a project too;
  the core can offer a key at a project (`workspace.form` is), but the job's one act reads Settings at the vault, so a
  project's value would be offered and never read: it stays at the vault until a job reads at an area's place.
- `workspace.disk.share` is NOT declared: no verb reads a disk until G38. The salvage's cadence stays 60 s (CWS-N1). `keep` keeps an area whose try ended
  with the reason `workspace.at_end`.
- An area whose task the salvage's own act cannot read (erased, out of reach) is kept with `workspace.no_open_try`:
  nobody could hold it again, and a drop or an adopt must reach it. A call of `workspace.salvage` by hand (its power
  is given by name) names no place to `tasks.get`, is cut to its place, and leaves an area whose task it cannot read
  as it is.
- The words `workspace.not_on_this_machine` (G13) and `workspace.disk_full` (G38) are named and not declared: no code
  answers them yet.
- The salvage skips an area whose row it cannot write and goes on: one area never stops the job for the others.
- `workspace.drop` acts only on a kept area (an area a live try holds is closed by its holder); its answer names
  paths, so it is not kept by the Gate (`answer_not_kept`).
- The pack's own acts (the job, the fill) reach an area wherever the view gives it (`cx.is_own_act_of`); a person's
  call is cut to the call's place. The job names the area's place in its call of `tasks.get` (a verb of `tasks` acts
  at the call's place).
- The fill is owed work of the pack's own (`workspace.fill`, keyed by the area): a refusal of the filler gives the
  work up with its word and leaves the area filling (a filler may have laid part of a version: uncertain, never
  assumed empty); the holder closes it, or the salvage keeps it when the try ends.

## Old lines
| piece | old file (lines) | here |
|---|---|---|
| the declaration, kinds, life of an area | `store/checkout_lease.rs` (360), `oneiron-verb-wire/src/code_view/` (45) | `declaration.rs`, `forms.rs`, `body.rs` |
| reading the changes back | `code_view/fork.rs` (184) | `save_plan.rs`, `body.rs` (`save`) |
| the lease (DROP) | `CK/lease/*` and `task_verb/checkout_facts.rs` (1,478) | the try of `tasks` (`leaned.rs`, `caller_holds`) |
| laying a version, the language server | `code_view/run.rs`, `mod.rs`, `language_server.rs` | not built: G38, G23, G179 |
| when a folder may go, the blueprint (PORT) | as PORTED.md | as PORTED.md (the blueprint's row is not declared yet) |
FIX 22391 (the holder of a kept area still saves and closes) holds: a kept area's holder is let through.

## What stays after an erase
Nothing of the pack's: an area's row is written from its repository's row and goes with its erase (tested with the
pack switched off). The Gate keeps the answers of `workspace.open`, `adopt`, `save` and `close` (ids and counts only).

## NOT done, and why
- The filler of plain files and every clause that needs bytes in a folder: G38. The save's forks: G37 of `code`. The
  save at the end of a try in that try's commit: G89 (the salvage stands in, at its cadence). A verb sent to the
  machine of the folder: G13 (`workspace.not_on_this_machine` is declared and not yet answered).
- `workspace.service.ask` (G23, G179), `workspace.blueprint.set` and the kind `workspace.blueprint` (its pure rules are
  ported; the row and the verb are the next run's), the kind `workspace.service`, the key `workspace.disk.share` (G38:
  no code reads a disk) and the word `workspace.disk_full`'s answer.
- A save after a failed outer batch can open a second change for one area, and a save after the change was
  withdrawn goes on under it: CWS-N3 (`code.change.open` takes no id, its record is made from the inner act,
  `InnerCall::DoneNotAtHand` carries no answer, and no verb reads a change's state). Marked NEED[CWS-N3] in `save`.
- The close's undo is the brief's `workspace.open`: it gives back a NEW area at the same commit, never the closed row;
  a close of an area whose save could not be done does not close it: it is kept with the reason, so a close loses nothing.

## A folder is a row (0.2.0, row m3-code-workspace-fill-and-save; check: `bash tools/m3/code_workspace.sh`)
Read first, on rebuild (this tree; no cw/ branch was needed): PACK.md, this page, PORTED.md, CORE-CHANGE-REQUESTS.md.
The filler of plain files (`files`, this pack's own) is `src/folder.rs`, pure: `lay` (each path once, inside the folder
by the one containment grammar of `blueprint_values.rs`), `changed` (certain: a row's files are known whole) and
`read_back`. Its row is `workspace.folder` (no reader rule: only the pack's verbs read it, each by the caller's Grant,
and no Grant of a pack skips the holders term). Three verbs: `workspace.folder.fill` (a new area, its holder the caller),
`workspace.folder.save` (the holder only; the row expected unchanged since the act read it) and `workspace.folder.read`
(one file, for whoever holds its power; the member's preset does). The program of hosts/home links the pack.
LEFT, one line a piece:
- `workspace.open`'s path (a commit of `code`, a task's try) still calls the port with no filler: the fill of an area
  from a commit is the same `lay` over `code.read`'s files once `code` is linked and a file is readable alone.
- The save's forks under ONE change of `code` (G37): a folder area's save writes its row, not forks.
- A folder area has no close, drop, salvage or adopt; the holder is the seat that filled it, not a task's try (CWS-N2).
- Bytes that are not UTF-8 text: a file is text in this form; large bytes staged in the act are the next form.

## Names other packs lean on
The port `workspace.form` and its three members, the verbs and the row: NAMES.md of this run (the job folder), the
same as `src/forms.rs` and `src/lib.rs`. `git-bridge` fills `workspace.form` for the form `git` as the pack `git`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **sole-copy data lost**: Only the holder of the open try an area is held by, acting as that try, may save or close the area. Guard: `tests/workspace/main.rs::gate::a_new_try_cannot_save_an_area_still_held_by_the_old_try_before_it_adopts_it`. Break: in `src/body.rs`, `caller_holds`, `Some(Some((holder, attempt))) if holder == self.cx.actor.id && attempt == area.held_by_try && acting_as == attempt => Ok(()),` becomes `Some(Some((holder, attempt))) if holder == self.cx.actor.id && acting_as == attempt => Ok(()),`.
