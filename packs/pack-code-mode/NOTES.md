# pack-code-mode: notes of the first build (core wave, run 1)

- Lines of Rust: 585 lines of code (780 with comments) for the declaration, the forms and the bridge, beside the 1,005
  lines of code of the pure parts ported ahead (`PORTED.md`); tests: 433 lines (16 new: 8 through the Gate, 5 unit and
  property tests of the declaration and the keys; 44 earlier unit tests of the pure parts).
- Seconds on the builders' machine (loaded, load near 100): `cargo check -p pack-code-mode` after a one-line edit
  2.9 s; `python3 -I tools/test_change.py pack-code-mode`: 59 passed in 8.8 s after a one-line edit.
- HONEST MEASURE: every test through the Gate runs the program in the TEST'S OWN in-program interpreter (`Script` in
  `tests/code_mode/main.rs`: one call a line, each line asks its import in order and the next runs on its answer).
  The real interpreter is the pack `sandbox-runner`'s; a native fence is J5.

## What the Gate of today hands a program (G34, measured through the base host)

A program's import is a verb of the catalogue; the bridge calls it with `core.call_verb(import, ActInput { args })`
at the call's place, a real nested act. Today the Gate judges that nested act under THE PACK'S OWN GRANT, and the
pack asks for none (CHOICE[CMODE-2]). So for a read the caller may make (`notes.note.list`, `notes.note.find` of the
test client, the Owner calling), for a write the caller may make (`notes.note.put`), and for a verb the caller lacks
(`pack.switch_off`), the program is handed the same answer: `ImportAnswer::Refused { word: grant.missing_power }`,
at that call; the program goes on, the run ends, each call is journalled `VerbRefused { grant.missing_power }`, and
the write writes nothing (test `today_each_nested_call_is_refused_at_that_call_under_the_packs_empty_grant_and_journalled`).
The same holds for a member whose presets hold every one of those verbs. Sentence 1 waits on G34 (the owner's card
G34-CARRIED-CALLS): no carried call is built and no Grant is asked.

## The gate (brief code-mode, section 6)

sentence | state | test or need
--- | --- | ---
1. two reads and one write, three receipts naming the caller; a fourth call refused at that call | NOT PASSED (G34) | today every call is refused at its call: `today_each_nested_call_is_refused_at_that_call_under_the_packs_empty_grant_and_journalled`
2. the same with the pack holding no power | NOT PASSED (G34) | the pack holds none; every call is refused
3. stop after the write, reopen, resume: not done again, reads from the journal, same output; a changed call stops `codemode.diverged` | PART: PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER for the stop (a trap after the third call), the reopen and tick, the resume answered from the journal (its rows unchanged, one new entry past it), the same output as a straight run, and `codemode.diverged` with nothing written; NOT PASSED: a landed write not done again (G34: no write lands today) and a stop between a nested write's commit and the run's row (CMODE-NESTED-ANSWER) | `sentence_3_resume_after_a_reopen_answers_the_journal_and_a_changed_second_call_stops_with_codemode_diverged`
4. a call that asks parks the run across a reopen; a yes wakes it once | NOT PASSED (G40) | a held call answers `Answer::waiting_on`; nothing parks across a reopen
5. a reader who may not see gets `codemode.unknown_run` and nothing from `result.read`; a kept answer read through the reader's view | PART: PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER (a member with the powers at another place: `unknown_run` from both; a person with no Grant: `grant.missing_power`); the kept output is read with `read_blob` through the reader's view, but no test drives an output over `codemode.result.inline_bytes` | `sentence_5_a_reader_who_may_not_see_a_run_gets_codemode_unknown_run_and_nothing_from_result_read`
6. erase a row a read returned: the journal entry goes; a task-only answer journalled withheld | NOT PASSED (G100) | a withheld inner answer is journalled `NotAtHand { gate.runner_answer_withheld }`, untested
7. outside code does not run before a reviewer's yes while the key is on; the ask shows what it can reach; its writes come back as proposals | PART: PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER: kept unrun (no guest started), status `AwaitingReview`, resume refused `codemode.review_needed`, runs once the Owner turns the key off; the key is RISKY (unit test); NOT PASSED: the ask (G171, G110), the reach shown in it, writes as proposals (the runner's proposal form has no published name: NAMES[sandbox-runner]) | `sentence_7_outside_code_does_not_run_while_the_review_key_is_on`
8. money, a secret, data with no copy reached only through a called verb | NOT PASSED (G34) | and the pass-through carries no payer, amount or recipient: a verb that reads one refuses the frame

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
kept by the Gate (`answer_not_kept`). The staged guest code is bound to no row.

## Choices and departures, marked in the code
- CHOICE[CMODE-1]: execute and resume run the caller's own code; no model writes it.
- CHOICE[CMODE-2]: no Grant of its own (and so, today, every nested call is refused: G34).
- CHOICE[CMODE-3]: a resume answers EVERY journalled call from the journal, a read and a write alike. A resume is a
  new act, so the Gate's kept answers of the first act do not reach it; asking the Gate again for a write would do it
  again. Inside one act's re-run (after a hold) the Gate answers an applied inner act `DoneNotAtHand` by itself, and
  `runner::REPLAY_DIVERGED` ends the act as `codemode.diverged`.
- CHOICE[CMODE-4]: the ask before outside code runs is Check-in's; until G171 the run is kept `AwaitingReview`.
- CHOICE[CMODE-7]: `codemode.status` is declared for #8194.
- CHOICE[CMODE-UNDO]: the brief names `codemode.cancel` as the undo of execute and resume; cancel takes back no
  call's effect and no finished run, so their undo is declared `Unstated`.
- A failed run (a trap, a budget, a refusal it did not handle) may be resumed; a finished or cancelled one may not.
- The journal's `CallAnswer` gained `NotAtHand { word }`: an inner act done whose answer is not at hand is replayed
  as that answer, never as a refusal.
- A verb's refusal and the Gate's are both journalled `VerbRefused` (the inner call does not say whose it is); the
  ported rule "a Gate's refusal replays as a stop" has no input today.

## Not done, each with its reason
- `codemode.catalog`: no read of the core's catalogue for a body (CMODE-CATALOG); not declared.
- `codemode.program` (the saved program, OF-624): FOR THE MAP: the row is unsettled (R6: the brief gives it to
  `skills`, whose design does not hold it); not declared.
- FOR THE MAP: `tool-connectors` offers `tools.call` and its notes say `code-mode` calls it; this pack follows its
  brief (an import is a verb of the catalogue) and calls no `tools.call`: the lean is open (the map's disagreement 23).
- `codemode.typecheck` and `codemode.result.search_context_bytes` are declared as the lead ordered; no code reads
  them yet (the type check and the search of a kept result are not built).
- The grammar of a foreign pack's script (`python_screen`, `script_program`, `reach_evidence`) is not yet joined to
  the review of outside code: it waits on the ask (G171) and the runner's names.
- A long call answer is kept as large bytes bound to its call row (`CallAnswer::Kept`), read back on a resume through
  the view; G3's "a long answer kept as a body of the run" is not otherwise needed today. Untested.

## Names others lean on
See `NAMES.md` in the job folder; the verbs `codemode.execute`, `codemode.resume`, `codemode.status` with the forms
`Execute`, `RunNamed`, `RunAnswer`, `RunStatus` in `src/forms.rs`.
