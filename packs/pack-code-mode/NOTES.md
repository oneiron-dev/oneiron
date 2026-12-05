# pack-code-mode: notes of the first build (core wave, run 1) and its mend runs (runs 2 and 3)

- MEND RUN 3 (two readings of run 2; the lead's seven rulings): a call row keeps the marker `AnswerWithheld` alone,
  no digest; the free lane is the Owner's own hand only (a human among `core.owners()`, `UserStated`, written from
  no other row); program bytes are always args, and only an import listed in `Execute::framed` hands the Gate a whole
  frame; a word under any core notion is the Gate's whatever verb was called; every guest outside the free lane is
  screened as Python before it starts, whatever the key (`codemode.script_refused`); sentence 4 is untested (G34).

- MEND RUN 2 (reading of run 1: 4 HIGH, 2 MED, 2 LOW): code runs with no review only when the call names a record of
  the vault's own that the body reads itself; a parked run stays parked when the key goes off; a call row keeps a
  digest of its answer, never its bytes; an agent starts a run; a Gate's refusal stops a replay; a whole input frame
  of the program goes to the Gate unchanged; `step_checkpoints` and `result_names` left the crate (PORTED.md).

- Lines of Rust: 585 lines of code (780 with comments) for the declaration, the forms and the bridge, beside the 1,005
  lines of code of the pure parts ported ahead (`PORTED.md`); tests: 433 lines (16 new: 8 through the Gate, 5 unit and
  property tests of the declaration and the keys; 44 earlier unit tests of the pure parts).
- Run 3: code +77 / -37 lines (body, journal, forms, words), tests +217 / -14 (one new file of seven doors, one unit
  test); `cargo check -p pack-code-mode` after a one-line edit 1.3 s warm; `tools/test_change.py`: 67 passed, the
  test binary in 10.4 s.
- Seconds on the builders' machine (loaded, load near 100): `cargo check -p pack-code-mode` after a one-line edit
  2.9 s; `python3 -I tools/test_change.py pack-code-mode`: 59 passed in 8.8 s after a one-line edit.
- HONEST MEASURE: every test through the Gate runs the program in the TEST'S OWN in-program interpreter (`Script` in
  `tests/code_mode/main.rs`: one call a line, each line asks its import in order and the next runs on its answer).
  The real interpreter is the pack `sandbox-runner`'s; a native fence is J5.

## What the Gate of today hands a program (G34, measured through the base host)

A program's import is a verb of the catalogue; the bridge calls it with `core.call_verb(import, frame)`, a real
nested act: the frame is `ActInput { args }` at the call's place, the program's bytes as the args whatever they look
like; only for an import the run lists in `Execute::framed` are the bytes the whole frame, handed to the Gate unread. Today the Gate judges that nested act under THE PACK'S OWN GRANT, and the
pack asks for none (CHOICE[CMODE-2]). So for a read the caller may make (`notes.note.list`, `notes.note.find` of the
test client, the Owner calling), for a write the caller may make (`notes.note.put`), and for a verb the caller lacks
(`pack.switch_off`), the program is handed the same answer: `ImportAnswer::Refused { word: grant.missing_power }`,
at that call; the program goes on, the run ends, each call is journalled `GateRefused { grant.missing_power }`, and
the write writes nothing (test `today_each_nested_call_is_refused_at_that_call_under_the_packs_empty_grant_and_journalled`).
The same holds for a member whose presets hold every one of those verbs. Sentence 1 waits on G34 (the owner's card
G34-CARRIED-CALLS): no carried call is built and no Grant is asked.

## The gate (brief code-mode, section 6)

sentence | state | test or need
--- | --- | ---
1. two reads and one write, three receipts naming the caller; a fourth call refused at that call | NOT PASSED (G34, c-carried-1) | today every call is refused at its call: `today_each_nested_call_is_refused_at_that_call_under_the_packs_empty_grant_and_journalled`
2. the same with the pack holding no power | NOT PASSED (G34) | the pack holds none; every call is refused
3. stop after the write, reopen, resume: not done again, reads from the journal, same output; a changed call stops `codemode.diverged` | PART: PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER: the order of the calls after a reopen and `codemode.diverged`. After a GUEST TRAP after the third call (no process stop), a reopen and a tick, a resume answers each journalled call FROM THE JOURNAL in its order (verb and the digest of its input must match; a miss is `codemode.diverged`, nothing written) with the marker that its answer is not at hand (`gate.runner_answer_withheld`): the rows keep no answer bytes, so the output is NOT that of a straight run; no journalled call is made again (the put, made under a Grant the Owner gave the pack with the core's verb, is not put twice); the call past the journal is live. A resume asks no journalled call again: a read would be asked again through the Gate under the resuming caller's view, but the body cannot tell a read from a write (CMODE-READ-OR-WRITE). NOT PASSED: a landed write is not done again after a process stop between the nested write's commit and the run's row (G34, CMODE-NESTED-ANSWER); the proofs' host has no stop between two commits, so no marker test pins today's second write | `sentence_3_part_after_a_guest_trap_and_a_reopen_resume_answers_the_journal_in_order_and_a_changed_call_stops_with_codemode_diverged`, `a_gate_refusal_is_journalled_as_the_gates_and_a_resume_stops_there`
4. a call that asks parks the run across a reopen; a yes wakes it once | UNTESTED: G34 | the body returns `Answer::waiting_on(held)` for a held call and the Gate resumes that act when the inner ask is decided (`core/core-gate/src/call/waiting.rs`), across a reopen; but no nested call of a program reaches an ask today: the nested chain holds this pack's empty Grant, and with a Grant given (`notes.note.archive`, probed in run 3) the nested view is shown none of the Owner's rows (`notes.no_such_note`), so no park, yes or no door can be written through the base host until G34
5. a reader who may not see gets `codemode.unknown_run` and nothing from `result.read`; a kept answer read through the reader's view | PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER (a member with the powers at another place: `unknown_run` from both; a person with no Grant: `grant.missing_power`; the same for an agent at another place; a long output kept as large bytes is read through the reader's view, and the second reader reads nothing) | `sentence_5_a_reader_who_may_not_see_a_run_gets_codemode_unknown_run_and_nothing_from_result_read`, `a_kept_long_output_is_read_through_the_readers_view_or_not_at_all`, `an_agent_starts_a_run_and_an_agent_elsewhere_is_not_shown_it`
6. erase a row a read returned: the journal entry goes; a task-only answer journalled withheld | NOT PASSED (G100) | until G100 a call row keeps no answer bytes and no digest of them (the marker `AnswerWithheld`: `a_call_row_keeps_no_answer_bytes_of_a_read`, `a_call_row_holds_neither_the_answer_nor_any_hash_of_it`), so nothing of a read's answer stays in the journal to erase
7. outside code does not run before a reviewer's yes while the key is on; the ask shows what it can reach; its writes come back as proposals | PART: PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER: code runs with no review only when the call names a record of the Owner's own hand that the body reads itself (the ported `lane_for`: a human among `core.owners()`, source `UserStated`, written from no other row; a member's record, an agent's, one written from rows, a run's own record never); bytes handed in are outside code whatever their label; every program outside that lane is screened as Python before it starts, whatever the key (`codemode.script_refused`); kept unrun (no guest started), status `AwaitingReview`, resume refused `codemode.review_needed`; the key turned off releases no parked run and bears on runs opened after it; a member holding `setting.set` cannot change the RISKY key (`setting.risky_needs_owner`); NOT PASSED: the release by a reviewer's yes stored on the run (G171: no ask of this pack's class can be raised today, so nothing releases a parked run; its starter may cancel it), the reach shown in the ask (G110), writes as proposals (NAMES[sandbox-runner]) | `sentence_7_outside_code_does_not_run_while_the_review_key_is_on_and_the_key_turned_off_releases_no_parked_run`, `bytes_labelled_as_the_vaults_own_are_kept_unrun_while_the_review_key_is_on`, `a_parked_run_stays_parked_after_the_review_key_goes_off_and_can_be_cancelled`, `a_members_change_of_the_risky_review_key_is_refused`, `a_program_named_by_the_owners_record_runs_and_a_runs_own_record_does_not_launder_handed_code`, `a_members_user_stated_record_is_parked_for_review_while_the_key_is_on`, `an_owners_record_written_from_a_row_is_parked_and_the_owners_plain_record_runs`, `an_agents_handed_code_stays_unrun_while_the_key_is_on_and_its_record_says_generated`, `a_foreign_script_with_exec_is_refused_before_start_with_the_key_on_and_off`
8. money, a secret, data with no copy reached only through a called verb | NOT PASSED (G34, c-carried-1) | PART of the pass-through: program bytes are always args (`seven_zero_bytes_reach_the_verb_as_args_never_as_an_empty_frame`); a whole frame the program wrote for an import listed in `Execute::framed` goes to the Gate unread and unchanged, judged as the same frame called directly (`a_whole_frame_the_program_wrote_is_judged_as_the_same_frame_called_directly`); NOT DONE: a verb of a test pack that declares a loss, held or refused exactly as the direct call (no such verb in the test client pack; the actor differs until G34)

The doors run code handed in with the call after the Owner turned the review key off (`vault_with`); the review's
doors turn it on again. Every handed program is screened, so the doors write each line of it as a Python comment
(`# list`), a Python program that clears the screen; the test's interpreter reads its ops from the comments (HONEST
MEASURE: what the doors prove of the bridge does not depend on the comments; the screen's own door hands `exec`). An agent's door: `an_agent_starts_a_run_and_an_agent_elsewhere_is_not_shown_it` (its execute
waits on the Owner's yes first, then runs; its record's source is `Generated`).

The four every pack owes: `installed_with_no_step_by_hand_a_program_runs_through_the_runner_port_to_its_end`,
`close_reopen_and_tick_give_the_same_status_once`, the second reader in sentence 5's test (same place without the
power, another place with it), `an_erase_with_the_body_switched_off_takes_the_run_its_calls_and_its_end`. Also
`a_cancelled_run_has_no_next_try`.

## Old lines each piece stands for

piece | new lines (code) | old lines it stands for
--- | --- | ---
declaration, keys, words (`declaration.rs`, `lib.rs`) | about 150 | `RN/tables.rs` (159), `RN/setting_keys.rs` (64)
the bridge: one pass-through to `call_verb`, the journal rows, resume (`body.rs`) | about 330 | `RN/run_verb_call.rs` (302), `RN/dispatcher/dispatch.rs` (163), the guest wire `code_sandbox/wasmtime_runtime/wire.rs` and `wire/` (1,107), `RN/storage/program_resume.rs` (525), the engine's recording host `engine_executor/host.rs` and `host/` (3,881) as cases
forms (`forms.rs`) | about 100 | the per-verb reply shapes of the wire (47 hand-listed verbs)
the pure parts | 1,005 | `PORTED.md`

## What stays after an erase, and why
An erase of the run's record (Memory's) takes its call rows and its end row (declared `erased_with`, and each names
the record as its source) and their large bytes; the test scans every stored row for the program's words, its input
(raw and as hex) and its output after the erase with the body switched off: none stays. The execute answer is not
kept by the Gate (`answer_not_kept`). The staged guest code is bound to no row. A run whose program was read from a record (`CodeSource::Record`) is
written from that record: an erase of the record takes the program's words from the run's copy too
(`an_erase_of_the_program_record_reaches_the_runs_copy_of_its_text`). A call row keeps neither its answer's bytes nor
any digest of them.

## Choices and departures, marked in the code
- CHOICE[CMODE-1]: execute and resume run the caller's own code; no model writes it.
- CHOICE[CMODE-2]: no Grant of its own (and so, today, every nested call is refused: G34).
- CHOICE[CMODE-3]: a resume answers EVERY journalled call from the journal, a read and a write alike, with the
  marker that its answer is not at hand (the row keeps only the marker). A resume is a new act, so the Gate's kept
  answers of the first act do not reach it; asking the Gate again for a write would do it again, and the body cannot
  tell a read from a write (CMODE-READ-OR-WRITE). Inside one act's re-run (after a hold) the Gate answers an applied inner act `DoneNotAtHand` by itself, and
  `runner::REPLAY_DIVERGED` ends the act as `codemode.diverged`.
- CHOICE[CMODE-4]: the yes before outside code runs is Check-in's ask, stored on that run; until G171 the run is kept
  `AwaitingReview` and nothing releases it (not the key turned off); its starter may cancel it.
- CHOICE[CMODE-LANE] (the lead's ruling 2 of run 3): a named record is the Owner's own when its writer is a human
  among `core.owners()` and it is not a run's record, and trusted only when its source is `UserStated` and
  `sources_of` names no row it was written from: only then the free lane. When the core tells of no Owners
  (`pack.owners_not_told`) every record takes the review lane.
- Every program outside the free lane is screened by `python_screen::screen_script` before its record is written,
  whatever the review key (the lead's ruling 5 of run 3; old `script_policy.rs`). The calls it may resolve are the
  run's imports; the closed profile resolves no call of a verb's dotted name today, so an outside program that calls
  an import is refused (`codemode.script_refused`) until the profile learns the imports.
- The run's record takes its source from the proved writer: `UserStated` for a human, `Generated` for an agent,
  `ToolOutput` for any other writer (Memory's classes).
- CHOICE[CMODE-7]: `codemode.status` is declared for #8194.
- CHOICE[CMODE-UNDO]: the brief names `codemode.cancel` as the undo of execute and resume; cancel takes back no
  call's effect and no finished run, so their undo is declared `Unstated`.
- A failed run (a trap, a budget, a refusal it did not handle) may be resumed; a finished or cancelled one may not.
- The journal's `CallAnswer` gained `NotAtHand { word }`: an inner act done whose answer is not at hand is replayed
  as that answer, never as a refusal.
- A word under any notion of the core (`CORE_PREFIXES`: grant, gate, pack, memory, scope, checkin, setting and the
  rest) is the Gate's whatever verb was called, journalled `GateRefused`, and a replay stops there (old
  `replay/cursor.rs` 206-214); a word of the called verb's own pack that is no core word is `VerbRefused` (replayed
  to the program); any other word is `GateRefused`. The inner call does not say whose a refusal is: the words'
  prefix stands in for it (CMODE-REFUSED-BY).
- The journal's `CallAnswer` gained `AnswerWithheld` at its end (run 2 with a digest; run 3: the marker alone).
- `Execute` gained `framed: Vec<Name>` at its end (run 3): the imports called with a whole frame.

## Not done, each with its reason
- `codemode.catalog`: no read of the core's catalogue for a body (CMODE-CATALOG); not declared.
- `codemode.program` (the saved program, OF-624): FOR THE MAP: the row is unsettled (R6: the brief gives it to
  `skills`, whose design does not hold it); not declared.
- FOR THE MAP: `tool-connectors` offers `tools.call` and its notes say `code-mode` calls it; this pack follows its
  brief (an import is a verb of the catalogue) and calls no `tools.call`: the lean is open (the map's disagreement 23).
- `codemode.typecheck` and `codemode.result.search_context_bytes` are declared as the lead ordered; no code reads
  them yet (the type check and the search of a kept result are not built).
- `python_screen` runs on every program outside the free lane (run 3); `script_program`'s budget and
  `reach_evidence` are not yet joined to the review of outside code: they wait on the ask (G171) and the runner's names.
- No call answer is kept any more (`CallAnswer::Kept` stays in the stored form, written by no code; its replay reads
  through the resuming reader's view).
- `step_checkpoints` and `result_names` left the crate until a caller needs them (PORTED.md keeps their rules).
- `CodeSource::Vault` stays in the form for the packs that lean on it; it buys no lane (outside code).

## Names others lean on
See `NAMES.md` in the job folder; the verbs `codemode.execute`, `codemode.resume`, `codemode.status` with the forms
`Execute`, `RunNamed`, `RunAnswer`, `RunStatus` in `src/forms.rs`. Run 2 added `CodeSource::Record { record: Id }`
(the only source that can run with no review) and `CallAnswer::AnswerWithheld`; run 3 made that a marker with no
digest, added `Execute::framed` and the word `codemode.script_refused`.
