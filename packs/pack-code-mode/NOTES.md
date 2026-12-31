# pack-code-mode: notes of the first build (core wave, run 1) and its mend runs (runs 2 to 5)

- ROW two-programs-in-one-call-draw-different-random-bytes. A program of a `codemode.view` is told a seed made of the
  view's act and of its place among the sources (`seed_of` in `src/body.rs`), so no two of one view draw the same bytes.
  The place and not the handle: two sources may bear one handle.
  - A RUN'S SEED IS AS IT WAS, of its act alone: a `codemode.execute` runs one program. It is kept with the run and a
    resume reads it there (`shown_run`), so a run kept before this row goes on with its own.
  - TODAY'S LIMIT: a view keeps nothing and shows things as they stand. Its call told again is the same act, so each
    program is told the seed it was told before; the time it is told is that of the later asking.

- ROW a-native-reply-runs-as-one-program. `codemode.calls.read` (a read; `CallsRead` to `CallsSlice`) gives a stretch of
  a run's settled calls to whoever is shown the run: the number, the verb, the moments and how each was answered. The
  call rows are this pack's own, so no read of Memory's gives them. How long the stretch is, its caller says.
  - `CallAnswer::shown` says for each form of an answer how it is shown: one that holds the bytes as withheld, a kept
    one as its handle and length, unopened, every other as it is stored. Its match is full: a new form does not compile
    until it is said there.
  - TODAY'S LIMIT: the handle of a kept answer is the hash of its bytes, and a reader could try a guess on it. No code
    here keeps an answer so today; who first does gives it another handle, or has `shown` leave it out.

- ROW limits-not-set-in-compute-packs. `codemode.run_deadline_ms` is not set by default: a run ends by itself, and the
  fences have no time of their own for a step (`hosts/node`). `codemode.outside_code.review` is off by default: what
  the notes below say of the key holds while the Owner has it on. The text of a failed program's error is kept whole.

- ROW context-read-and-code-as-the-viewer. `codemode.view` (a read; `ViewArgs` to `Viewed`) answers sources for the one
  who looks: a `Question` (the `ReadDecl` of `forms-lens`) or a `Block` of Code Mode. `src/body/view.rs`.
  - A block goes the way of a run: `program_of` (its source and the review key), `prepare`, `run_program` (the staging,
    the runner's port, the deadline). It differs in `Attempt::View` alone: no run, journal or end is written, and each
    call goes through `CoreCalls::read_as_viewer`, under which the Gate refuses `gate.read_wrote` every act that writes,
    reaches an effect, spends or leaves the vault, in whatever body it starts. `codemode.execute` is as it was: it
    records a run, so it could not stand behind a view.
  - Each source ends by itself (`SourceState`). A block that would wait for a review answers `AwaitingReview` and leaves
    nothing to review: its caller runs the same program with `codemode.execute` for that.
  - A block is handed `help`, as a run is, and the functions of its imports alone (`Attempt::only`); a run is handed
    those of every verb its caller holds.
    A caller who holds a verb and one under its name (such as `tasks.cancel` and `tasks.cancel.force`, `tasks.ask`
    and `tasks.ask.withdraw`, or `talk.session.ingest` and `talk.session.ingest.keep`) is handed a frozen callable
    namespace (`Object.freeze(Object.defineProperties(fn, ...))`) and merged TypeScript `function` + `namespace`
    declarations, so both the parent verb and every sub-verb are callable by their dotted names.
  - TODAY'S LIMIT: a link is given for a row that this pack's own view is given: Memory's rows (records, claims and
    entities) and this pack's own. An answer made from another pack's own tables says no version of them.

- ROW code-run-has-help-as-a-function. A JavaScript or TypeScript program has a function `help(...)` that gives the
  text of the MCP server's own `help` tool. The text is worded in one place, `hosts/node/src/code_mode_help.rs`, for
  the forms' fields are known to the host alone; this pack answers the import `runner::HELP` with what the text is made
  of: the listing it had read already, as the caller, for the program's surface, and `codemode.setup_detail` in force
  (`help_answer` in `src/body.rs`). So a `help` costs no inner act, stands in no journal and is no call of the run; a
  resume words it anew from the listing it reads itself.
  - ONE VERB OF THE LIST IS MARKED BY WHO ASKS: the Gate shows `checkin.request_opening` as granted to a person's own
    call alone, which the tool's listing is and a run's is not. The run says whether its caller asked for it directly
    (`HelpFacts::direct`), and then the two texts are the same.
  - TODAY'S LIMIT, PINNED: a Python program has no `help`; its closed screen admits the calls of imports alone.
    Doors: `tests/help.rs`.

- ROW codemode-fills-the-place-of-a-called-verb. A program's call of a verb that reads its place from its input
  (`PlaceFrom::Input`, such as `talk.turn.post` and `memory.edit_document`) is handed to the Gate in a frame that names
  the run's place (`cx.place`), as the node's door names the call's. A verb that acts at the call's place is handed
  none, and a whole frame of the program's own (`Execute::framed`) goes on as the program wrote it: `frame_at` in
  `src/body.rs`, with its property test. Which verbs these are is read once, before the guest starts, from the caller's
  own `pack.list_verbs` (its field `place`). The JavaScript lane read that list already; the Python lane now reads it
  too when a program calls an import with args, so such a run has one more inner act and receipt.
  - TODAY'S LIMIT, PINNED: a caller whose Grant does not give `memory.read` is shown no list, so their program's call
    of such a verb is refused `pack.input_frame` as before. Door:
    `todays_limit_a_caller_shown_no_listing_is_refused_the_call_and_nothing_is_written` in `tests/input_place.rs`.

- MEND RUN 5, A SHORT ONE BEFORE THE FIRST LANDING (a reading of run 4: two MED lines).
  - A RESUME READS THE REVIEW KEY AS AN OPENING DOES: while `codemode.outside_code.review` is on, a resume parks the
    run for review (`AwaitingReview`) and starts no guest, also a run opened with the key off; the key is read at the
    call's place AND at the run's own place (`core.setting_at`; the key may be set at a project, and a resume called
    at the wider place no longer runs a run whose project turned the key on). A read the core refuses reads as on.
    Doors: `tests/code_mode/mend_four.rs`. A parked run's end row replaces its earlier failure; its journal stays.
  - TODAY'S LIMIT, PINNED: a replay matches the verb and the call's number only (an entry keeps no args), so the same
    verb with other args answers from the journal, not `codemode.diverged`. Harmless while the pack's Grant is empty;
    the pin `todays_limit_replay_matches_verb_and_number_only_so_other_args_answer_from_the_journal` must turn red
    the day a Grant is carried (c-carried-1b), and the run after it mends the match.

- MEND RUN 4, THE LAST (a reading of run 3: 2 HIGH, 3 MED, 2 LOW; the lead's five rulings). The pack stands READY with
  what is open said below.
  - THE FREE LANE IS CLOSED until the core stamps that no body chose a record's text (CMODE-BODY-WROTE): while
    `codemode.outside_code.review` is on, EVERY program is kept unrun for review, the Owner's own record included.
    THE COST, plainly: no reviewer's yes can be given today (G171), so while the key is on no program runs at all;
    the Owner runs a program by turning the key off. The lane opens again with CMODE-BODY-WROTE.
  - EVERY program is screened as Python before anything is written or started, whoever wrote it and whatever the
    key; the screen refuses a PEP 263 coding declaration on line 1 or 2 in any spelling (the interpreter would read
    other text than the screen parsed: `unicode_escape` turns a `\n` in a comment into a line) and a first line that
    names another interpreter. A guest starts only on text that cleared the screen, at the one start site, on
    execute and on resume (`Screened` in `src/body.rs`). The runner's fence names no language, so the pack cannot ask
    the runner to refuse a guest of another one (CMODE-FENCE-LANGUAGE).
  - THE SECOND COST, plainly: the closed profile of the screen resolves no call of an import's dotted name
    (`notes.note.list(...)`), so no Python program that calls an import clears it today, the Owner's own record
    included (before this run the Owner's record ran unscreened). The screen learns the import's call form with the
    runner's published names (NAMES[sandbox-runner]); until then the doors' programs are comments read by the test's
    interpreter (HONEST MEASURE).
  - When a body asked for the act (`core.called_by_a_body()`), `Execute::framed` is ignored: every import's bytes are
    args; such an act's record is never of the Owner's own hand.
  - A call row holds the verb, the call's number, its moments and its answer marker: NO digest of the args (a reader
    of the run could compute one again and confirm a guessed secret). A replay compares the verb and the number.
    THE COST, plainly: a resumed program that calls the same verb at the same number with OTHER args is not seen to
    diverge; it is handed the stored answer (for a read or a write: "done, not at hand"; a refusal as journalled),
    and a write is never done twice. The check of the args waits on CODEH-N9 (a salt the run's erase takes).
  - The reach walk, the ask's text and the admission left the crate until the ask exists (PORTED.md keeps their
    place); so did `request_identity`.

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
- Run 4: `src/` +217 / -570 lines, its unit tests included (the screen's two refusals, the body's one start site
  and closed lane, the journal without the digest; `request_identity` and the reach walk gone); `tests/` +154 / -24
  (one new file of four doors; three older doors brought to the closed lane); `cargo check -p pack-code-mode` after a
  one-line edit 4.2 s (load near 13); `tools/test_change.py`: 66 passed in 18.4 s.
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
7. outside code does not run before a reviewer's yes while the key is on; the ask shows what it can reach; its writes come back as proposals | PART: PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER: while the key is on EVERY program is kept unrun, the Owner's own record included (the free lane is closed until CMODE-BODY-WROTE); a run says it is the vault's own only when the call names a record of the Owner's own hand that the body reads itself and no body asked for the act (the ported `lane_for`: a human among `core.owners()`, source `UserStated`, written from no other row; a member's record, an agent's, one written from rows, a run's own record never); bytes handed in are outside code whatever their label; every program is screened as Python before it starts, whatever the key and whoever wrote it, a coding declaration and another interpreter's line refused (`codemode.script_refused`); kept unrun (no guest started), status `AwaitingReview`, resume refused `codemode.review_needed`; the key turned off releases no parked run and bears on runs opened after it; a member holding `setting.set` cannot change the RISKY key (`setting.risky_needs_owner`); NOT PASSED: the release by a reviewer's yes stored on the run (G171: no ask of this pack's class can be raised today, so nothing releases a parked run; its starter may cancel it), the reach shown in the ask (G110), writes as proposals (NAMES[sandbox-runner]) | `sentence_7_outside_code_does_not_run_while_the_review_key_is_on_and_the_key_turned_off_releases_no_parked_run`, `bytes_labelled_as_the_vaults_own_are_kept_unrun_while_the_review_key_is_on`, `a_parked_run_stays_parked_after_the_review_key_goes_off_and_can_be_cancelled`, `a_members_change_of_the_risky_review_key_is_refused`, `a_program_named_by_the_owners_record_is_the_vaults_own_and_a_runs_own_record_does_not_launder_handed_code`, `a_members_user_stated_record_is_parked_for_review_while_the_key_is_on`, `an_owners_record_written_from_a_row_is_parked_while_the_key_is_on`, `an_agents_handed_code_stays_unrun_while_the_key_is_on_and_its_record_says_generated`, `a_handed_script_with_a_literal_exec_call_is_refused_before_start_with_the_key_on_and_off`, `a_coding_cookie_hiding_exec_in_a_comment_is_refused_with_no_run_and_no_guest_key_on_and_off`, `a_body_that_names_another_interpreter_is_refused_under_the_python_name`, `the_owners_plain_record_is_parked_while_the_key_is_on_and_screened_while_it_is_off`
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
- CHOICE[CMODE-3] (CM-6, superseding the earlier replay notes): match number and verb first. A mismatch or
  `runner::REPLAY_DIVERGED` stops the act as `codemode.diverged`. A call row still holds `AnswerWithheld` alone
  for a success. Only a read identified by the current `pack.list_verbs` is called again, with today's arguments
  under the resuming caller's Grant. A failed run's end may keep a sealed blob of completed write answers by
  call number. Only the starter's resume opens it; a legacy write without one stays withheld. A finished end's
  blob holds only the program result. This does not close the gap between a nested commit and its journal row.
- An empty import list means all granted verbs available here, resolved at each start. Explicit lists still narrow
  the runner. Each block of `codemode.view` can request `model_ids` like `codemode.execute`. In a postcard list,
  a block with the optional true byte uses a distinct source tag so an old block never consumes the next tag.
- CHOICE[CMODE-4]: the yes before outside code runs is Check-in's ask, stored on that run; until G171 the run is kept
  `AwaitingReview` and nothing releases it (not the key turned off); its starter may cancel it.
- CHOICE[CMODE-LANE] (the lead's ruling 2 of run 3): a named record is the Owner's own when its writer is a human
  among `core.owners()`, it is not a run's record and no body asked for the act, and trusted only when its source is
  `UserStated` and `sources_of` names no row it was written from: only then the old free lane's tier, which the run's
  record (`source: vault`) and its status (`outside: false`) say. The lane itself is CLOSED (run 4, CMODE-BODY-WROTE):
  it buys no skip of the review or of the screen. When the core tells of no Owners (`pack.owners_not_told`) every
  record is outside code.
- Every program is screened by `python_screen::screen_script` before its record is written and again where its guest
  starts (resume included), whatever the review key (the lead's rulings 5 of run 3 and 1 of run 4; old
  `script_policy.rs`); an execute parses its program twice. The calls it may resolve are the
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
- `codemode.execute` reads `ExecuteInput` (row code-mode-uses-vault-ids-inside): the fields of `Execute`, then
  `model_ids`. In postcard the choice is one byte, 1, after the whole ordinary `Execute`; false writes nothing, so
  every older input reads as it did, with whole ids. The run's record holds the field `model_ids` only when the caller
  asked, and a resume reads the choice there. The generated calls of such a run hand `__callVerb` a third argument,
  `"model"`. The program, its input, its imports and all that a Python guest is handed are the same either way.

## Not done, each with its reason
- `codemode.catalog`: no read of the core's catalogue for a body (CMODE-CATALOG); not declared.
- `codemode.program` (the saved program, OF-624): FOR THE MAP: the row is unsettled (R6: the brief gives it to
  `skills`, whose design does not hold it); not declared.
- FOR THE MAP: `tool-connectors` offers `tools.call` and its notes say `code-mode` calls it; this pack follows its
  brief (an import is a verb of the catalogue) and calls no `tools.call`: the lean is open (the map's disagreement 23).
- `codemode.typecheck` and `codemode.result.search_context_bytes` are declared as the lead ordered; no code reads
  them yet (the type check and the search of a kept result are not built).
- `python_screen` runs on every program (run 4); `script_program`'s budget is not yet joined to the review: it waits
  on the ask (G171) and the runner's names. Of `reach_evidence` only `lane_for` stays (run 4).
- No call answer is kept in a call row (`CallAnswer::Kept` stays in the stored form, written by no code; its replay reads
  through the resuming reader's view).
- `step_checkpoints` and `result_names` left the crate until a caller needs them (PORTED.md keeps their rules).
- `CodeSource::Vault` stays in the form for the packs that lean on it; it buys no lane (outside code).

## Names others lean on
See `NAMES.md` in the job folder; the verbs `codemode.execute`, `codemode.resume`, `codemode.status` with the forms
`Execute`, `RunNamed`, `RunAnswer`, `RunStatus` in `src/forms.rs`. Run 2 added `CodeSource::Record { record: Id }`
(the only source that can run with no review) and `CallAnswer::AnswerWithheld`; run 3 made that a marker with no
digest, added `Execute::framed` and the word `codemode.script_refused`. Run 4 CHANGED THE CALL ROW'S FORM:
`JournalEntry { number, verb, started_at_ms, finished_at_ms, answer }` (the field `request` is gone),
`JournalEntry::record(number, verb, started_at_ms, finished_at_ms, answer)`, `JournalCursor::replay_next(verb)`,
`strict_replay_answer(entry, number, verb)`, `Divergence { NumberDrift, OtherVerb }`; the module `request_identity`
and the purpose `codemode.call_request` are gone, and of `reach_evidence` only `GuestTier`, `SourceTrust`, `Lane` and
`lane_for` stay.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A program a body asked for hands its imports args only; the guest never writes the framed list of a run. Guard: `tests::a_body_asked_run_never_writes_a_framed_import_list`. Break: in `src/body.rs`, `execute`, `args.framed.clear();` becomes `let _ = &args.framed;`.
- **read/write beyond grant**: Only an owner's own record written from no other row takes the free lane; a record written from a row parks for review while the review key is on. Guard: `tests/code_mode/main.rs::mend_two::an_owners_record_written_from_a_row_is_parked_while_the_key_is_on`. Break: in `src/body.rs`, `program_of_record`, `.is_none_or(|sources| sources.shown.is_empty() && sources.not_shown == 0);` becomes `.is_none_or(|sources| sources.shown.is_empty() && sources.not_shown == 0 || true);`.
- **read/write beyond grant**: only a run's starter resumes it. Guard: `tests/owner_key_held_id.rs::an_opening_changes_no_other_rule_of_a_run`. Break: in `src/body.rs`, `resume`, `_ if stored.starter != cx.actor.id => {` becomes `_ if false && stored.starter != cx.actor.id => {`.
- **read/write beyond grant**: A builtin name bound anywhere at module level makes a call to it inside a function refuse the screen as unverifiable. Guard: `python_screen::tests::a_builtin_shadowed_anywhere_in_the_module_refuses_inside_a_function`. Break: in `src/python_screen.rs`, `check_call_target`, `None if self.module_bindings.contains(&called) => Err("call outside the sandbox: shadowed builtin".into()),` becomes `None if false && self.module_bindings.contains(&called) => Err("call outside the sandbox: shadowed builtin".into()),`.
