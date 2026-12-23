# pack-typed-judgments (pack `judge`): notes after the follow-up run of landing 62 (the read `standq.labels`)

- Lines of Rust: 2,396 of code (src without `src/tests.rs`), 1,020 of tests; against 7,808 old lines of the pieces it
  stands for (5,288 of the map's rows that are carried, 1,974 of the rung bodies the design names, 546 of the fit's
  arithmetic). 3,854 old lines are dropped. The mend run of the first reading added 83 lines of code and 343 of tests;
  the follow-up run after landing 20 added 32 of code and 74 of tests (net).
- Seconds on the builders' machine (`tools/crate_seconds.sh`, median of 3, a shared machine at a load of about 50 to
  80, three measurements): check after a one-line edit 0.46 to 0.57 s, workspace check 0.66 to 0.75 s, tests 1.96 to
  3.42 s (build and run); `test_change.py`:
  41 tests, 0 failed, 0 ignored. After the follow-up run (a load of about 50): check after a one-line edit 0.55 s,
  workspace check 0.82 s, tests 2.12 s; `test_change.py`: 45 tests, 0 failed, 0 ignored.
- Gate's second half: 0 of 9 sentences passed; every one waits on a need the brief lists (G1, G9, G176, G15). The
  read verb of `standing-questions` has landed (landing 62) and the fit's job reads through it: sentences 5 to 7 now
  wait on G9 (no label row can exist before the core's typed decision), not on that verb. The pure rules behind each
  are proved as values.
- The four every pack owes: 1 of 4 passed (installed and used with no step by hand). The other three (close, reopen
  and tick; the second reader; the erase) need a fit row that exists, and no label row can exist yet: NOT PASSED, G9. No test of them stays that holds on an empty vault.
  The fit on rows that exist is proved as values (`tests::on_rows`).

## The gate (brief section 6)

| # | sentence (short) | state | need | what is proved now |
|---|---|---|---|---|
| 1 | rule rung alone: "when unsure" act goes ahead; pack off: asks | NOT PASSED | G1, G9 | `the_rule_rung_answers_by_name_version_and_input_and_abstains_on_one_it_does_not_know` |
| 2 | fast rung's answer when the slow one is late; receipt names rung and model | NOT PASSED | G1, G9, G176 | `a_cut_step_of_a_one_way_act_abstains_and_a_reversible_one_keeps_its_answer`, `the_last_quarter_of_the_time_is_the_answers` |
| 3 | an error and no answer read as unsure; no row but `judge.fit` | NOT PASSED | G1, G9 | `a_rung_that_abstains_passes_the_question_on_and_all_abstaining_is_unsure`, `a_rungs_error_with_time_left_ends_the_walk_as_refused_and_no_rung_above_is_read`, `a_malformed_label_read_and_a_rule_row_that_is_not_valid_are_failed_reads_not_abstentions` |
| 4 | 100 options at 64: a tournament, every read on the receipt | NOT PASSED | G1, G9 | `a_hundred_options_at_a_bound_of_sixty_four_run_as_a_tournament_with_every_read_pinned` |
| 5 | the job writes a fit; scores unchanged until `judge.fit.use`; reopen and tick run it once more | NOT PASSED | G9 (a label row; G15 below) | against the REAL `standing-questions` in the base host: the job reads `standq.labels` nested under its own Grant, the read is served, and with no label it writes no fit (`the_fit_job_reads_the_real_standq_labels_and_with_no_label_writes_no_fit`); the forms byte for byte (`the_forms_of_standq_labels_are_the_real_packs_byte_for_byte`). Waits: a fit written from real labels, and reopen and tick, need a label (G9). As values: `the_job_writes_each_fit_at_the_place_of_its_labels_and_a_read_is_cut_to_the_calls_place`, `enough_labelled_answers_is_counted_for_the_group_that_is_fitted_not_for_the_question`, `a_fit_changes_no_chance_until_its_use_is_switched_on`, `a_fit_switched_on_moves_an_overconfident_chance` |
| 6 | a rung is handed only what the caller's view served; `judge.fit.read` hides a fit of unreadable labels | NOT PASSED | G1, G9 | against the real pack: the fit's labels are only what the real `standq.labels` serves the job (its rows' reader rule is `ReadersOfSources`), the same host test. Waits: the rung's half on G1 and G9; a label to hide on G9. As values: `the_job_writes_each_fit_at_the_place_of_its_labels_and_a_read_is_cut_to_the_calls_place` (a fit sits at the place of its labels and is read by a call at that place only) |
| 7 | an erase of a label removes the fit (or, by the kept reading, the next run leaves it out) | NOT PASSED | G9 | against the real pack: the next run reads only the labels the real verb still serves (an erased label is not served), the same host test. Waits: a label to erase (G9). As values: `the_next_run_fits_without_an_erased_label_and_a_fit_keeps_no_byte_of_a_label`, `a_label_row_that_does_not_read_is_counted_and_keeps_its_places_fits_and_an_unanswered_read_deletes_none`, `an_erase_of_every_label_takes_every_fit_whatever_stands_at_another_place` |
| 8 | a paid rung at its cap abstains and the receipt says so; no verb declares money | NOT PASSED | G1, G9 | `the_declaration_names_only_the_keys_something_reads_and_marks_none_risky` (no verb declares money) |
| 9 | a fitted chance lets no guarded act through | NOT PASSED | G1, G9 | `fit::chance_in_use` changes a chance only; the guard is the core's |

No sentence has a stand-in shaped to fit and none is ignored.

## Old lines, piece by piece

| piece (brief section 3) | mark | old lines | new file(s) | new lines |
|---|---|---|---|---|
| the walk of the model rungs (`R/ladder/runner.rs`, `mod.rs`, `slots.rs`) | PORT | 1,480 | `walk.rs` | 264 |
| a rung as a provider (`R/ladder/providers.rs`, `D/adapters.rs`, `D/big_binding.rs`, `D/native_capture.rs`) and the bodies of the rungs (`R/rules.rs`, `R/local.rs`, `R/seat.rs`, `R/read.rs`, `R/generated.rs`) | PORT | 3,232 | `rung_read.rs`, `generated.rs`, `model_forms.rs` (model-routing's forms, spelt again) | 625 |
| the tournament (`R/ladder/tournament.rs`) | PORT | 139 | `tournament.rs` | 77 |
| the note beside an answer (`D/notes.rs`) | PORT | 271 | `note.rs` | 21 |
| the value types and the state's fitting (`T/types.rs`, `provider.rs`, `state.rs`, `codec.rs`, `mod.rs`, `questions/`) | COPY | 1,184 | `values.rs`, `state.rs` | 381 |
| the declaration, the seating of rungs, the kept fit (`D/mod.rs`) | REWRITE | 956 | `declaration.rs`, `body.rs`, `lib.rs`, `forms.rs` | 610 |
| the fit's arithmetic (`llm/decision/questions/route_calibration.rs` and its folder) | PORT | 546 | `fit.rs` | 304 |
| the rung of people, the question list, the callers' factories, the test doors | DROP | 3,854 | none | 0 |

What each port keeps is the module comment at the top of its file. Rules changed on purpose: the isotonic fit orders
whole points (chance, label, weight) before it sums, so the same rows give the same knots bit for bit whatever the
order they are read in (the old code sorted by the chance alone); a fit row keeps the count of its fit pairs, not their
ids (the old map named every pair); a fitted chance between two knots is held between them, so rounding cannot make
the map dip an ulp at a knot (a property test found the dip in the old interpolation). The head's two scores (yes,
no) reach `read_head` through `model.score`, so a head read there keeps the old head's rules.

## What stays after an erase, and why

- The pack writes one kind, `judge.fit`: numbers only (knots, counts, measures, its key: the question's name, version,
  route, a digest of the model pins, the policy revision, and the moment it was made). No label's text, no answer's
  words and no key of a labelled row are in it (`a_fit_needs_enough_labelled_answers_and_keeps_no_id_of_them`).
- It is a plain table and goes with no erase: a fitted calibration is a model made from rows (the reading the lead
  keeps). The next run of `judge.fit.run` reads the label rows that stand, writes each group's row again and deletes
  the row of a group it no longer fits. Proved as values on rows that exist
  (`the_next_run_fits_without_an_erased_label_and_a_fit_keeps_no_byte_of_a_label`); not through the Gate (no label row
  can exist before G9; the job's read is the real `standq.labels`).
- A fit sits at the place of the labels it was fitted on, and no fit mixes the labels of two places.
- A fit stays on the machine that fitted it (brief section 2; the kind is declared so since the mend run): the job
  runs on the home machine, and a row its run deletes would otherwise come back from another machine. On another
  machine `judge.fit.read` shows none.
- The verbs answer counts (`judge.fit.run`) or are reads; nothing the Gate keeps holds content.

## What is NOT done, and why

- The filler entry of `checkin.sure_model` (the walk called for one question, with its rungs read through
  `model.score` and `model.generate`): G1 and G9. Everything it needs is built and tested as values: `walk::walk`,
  `tournament::tournament`, `rung_read::{read_scores, read_rules, read_head, read_distribution, score_request}`,
  `generated::{generate_request, read_generated}`, `fit::chance_in_use`, `state::fit_reserve_state`, `note::note`.
  A next run writes the entry, a `Reader` over `core.call_verb(model.score | model.generate)`, and declares the port in
  `ports_filled`.
- The Settings the walk reads (`judge.band.*`, `judge.side.more_thought_permille`, `judge.options.max`,
  `judge.tournament.chunk_min`, `judge.question.text_max_bytes`, `judge.state.max_bytes`, `judge.score_level.max_bytes`,
  `judge.note.*`, `judge.fit.use`) are NOT declared: a key that nothing reads is not declared (the guide, part 3). Their names
  (`keys`) and today's numbers (`defaults`) stand in the crate, and the pure functions take them as values; the entry
  that reads them from `cx.settings` declares them (G1). Declared today: `judge.rungs`, `judge.head` (the body reads
  them), `judge.fit.every` (the core's Schedule reads it) and `judge.side.ask_up_permille`: the walk of a start's
  judgment weighs by it (`walk::ask_up_permille`; the home host hands it the value in force,
  `hosts/home/src/start_judgment.rs`). A value it cannot read is 0, the strictest: a person is asked at every reading.
- The clock: G176. `walk::Clock` keeps the old rule (the last quarter of the time is the answer's).
- The fit from real labels: the job reads them through `standq.labels` (landed); `standing-questions` writes a label
  only for an answer its ask got from the core's typed decision, so none exists until G9 lands, and the job fits
  nothing. G15 (the chance, route and model of a past answer): what this pack needed of it now comes in the label
  row (`LabelRow` carries them, copied from the decision by that pack); they are filled only when the typed decision
  hands them over (G9). G15 stays filed until the lead closes it.
- `judge.fit.read` narrowed to the readers of the labels (sentence 6): ruled by rule 4 of the core's five. A fit is
  fitted from the labels of ONE place and sits there; the read is cut to the call's place. No reader rule is declared
  on `judge.fit` (`ReadersOfSources` would also take the fit with an erase of a label, against the kept reading).
- The rules of the rule rung as a data file (`d.files`): no rule rows exist yet; `rung_read::RuleRow` is their form.
- The old seat's admission and settling (`R/seat.rs`) are Line's, inside `model-routing`; its answer check (a yes/no
  answer agrees with its P(yes)) is how `read_scores` makes the answer, so it cannot disagree.
- The old `R/tests.rs` cases beyond those in `src/tests.rs` (images, packs of several questions, the person question)
  belong to what was dropped or to the filler entry.

## The names other packs lean on

`NAMES.md` of the job (published by the lead): the kind `judge.fit`; the verbs `judge.rungs`, `judge.fit.read`,
`judge.fit.run` with their forms (`src/forms.rs`); the receipt words `judge.answered`, `judge.abstained`. No pack calls
this pack to score: it puts its typed question through the core's `checkin.decide` (G9), and the core asks the port
`checkin.sure_model`, which this pack will fill (G1). A new kind of judgment needs only its question's name, version
and labels in the asking pack; a fit is kept per question name, version, route, model and policy revision, from the
labelled answers of `standing-questions`.

## Outside crates

`serde_json` (1, at 1.0.154 in the workspace's lock file): the generating rung's reply and schema are JSON text, as
the old `R/generated.rs` read them. It was already built in the workspace; its recursion limit bounds a reply's depth.

## The stand-in

None: no test of this build talks to a service. `model.score` and `model.generate` are reached only through
`model-routing`, which fills nothing here yet.

## The mend run after the second reading (what changed, and the rulings it carries)

Old rules the port had changed, each carried as the old file has it, each with a named test that fails without it:

- The step up for an answer inside the band runs only when the band is enforced (old `llm/decision/ladder/mod.rs`,
  `step_cause`); today's policy is built in shadow mode (old `crates/oneiron-store/src/model_decision/policy.rs`), so
  `walk::Policy::band_enforced` is false at `defaults::BAND_ENFORCED` and an answer inside the band stands with no
  second read. At a cut an answer inside its band still abstains, enforced or in shadow, as the old runner had it.
  No key carries the mode yet: the entry declares one with today's value when it reads it (G1).
- A rung's failure with work time left ends the walk: `Read::Errored`, `AbstainWhy::RungRefused`,
  `StopCause::ProviderFailure` (old `take`: only a token cap and a cut are passed over). Once the work time is spent
  the failure is the cut. Twins found by reading the old files to the end: a label read that is no distribution of
  its width (old `read.rs`, "malformed decision read") and a rule row whose answer its contract does not accept or
  whose chance is over one (old `take`, `answer.validate(question)?`) were passed on as abstentions, and the row's
  chance was cut to one; both are failed reads now. No read starts once the work time is spent, the first included
  (old `runner.rs`, `read`): the walk holds that itself now.
- "Enough" labelled answers (50, CHOICE[fit-pairs]) is counted for the group that is fitted (one question, version,
  route, model, policy), not for the question over every route.
- The person question "ask a person?" is asked by the generating rung, last, as a yes/no question of its own, and its
  P(yes) is the answer's ask-up reading (old `ladder/mod.rs`, `asked`, `joined`, `asks_person`). So
  `AbstainWhy::AskUp` is reached by a real reading, at the threshold `judge.side.ask_up_permille` holds (900 until one
  is set; `tests/typed_judgments/ask_up.rs`).
- `judge.tournament.chunk_min` has the old floor of 2 in code (`tournament::CHUNK_FLOOR`, a ceiling of the fifth
  rule's kind: a round of chunks of one option never narrows the field, a loop a Setting could make endless).
- The label read's tolerance is the old 1e-6, and nothing is divided back to one. The wire's f32 scores do not force
  another: one f32 score is within 6e-8 of its value, so a true distribution of up to 16 labels always sums inside
  the tolerance. A wider read (up to `judge.options.max`, 64) can in the worst case sum 4e-6 off; if that is met in
  use, the tolerance is to be ruled then, not widened in silence (the first build had 1e-4 with a division).

The fit and its place:

- The job, judged for the whole vault, writes each fit at the place of its labels; a run by hand touches only the rows
  of the place it runs at (so it deletes no fit of another run's place); `judge.fit.read` is cut to the call's place
  (equality, not "inside": a fit of a project is read by a call at that project).
- A label row that does not read as its form is COUNTED (`FitsRun::unreadable`, a third field: the form of
  `judge.fit.run`'s output changed) and the place it sits at keeps its fits. So real rows landing in another form than
  `forms::LabelledAnswer` cost no fit and are said in the answer.
- A fit no longer fitted is deleted at every place the run reaches whenever the read of the labels ANSWERED, also when
  it answered no label (an erase of every label takes every fit; a run at a place whose labels are all gone takes that
  place's fit, whatever stands at another place). A read NOT SERVED (`LabelsRead::NotServed`: today every run where `standing-questions` is not installed; a read refused, held, done with its answer not at hand or whose answer does not decode) fits and
  deletes nothing, and the run's receipt ends in `judge.labels_not_served` (mend run 4).
- `judge.fit.run` stays `Undo::Unstated` against the brief's line (OneWay): it is the true word. No verb undoes it and
  the next run makes the fit again from its rows; one-way would ask a person at every firing. The lead ruled it.
- The Grant asks `judge.fit.run` and the hub's verbs the body calls (mend run 5, below): the core's read power is out
  (second reading; the body reads no row of another pack). Since landing 62 the Grant asks `standq.labels` AND the core's read power (the run after landing 62, below).

The fit reads the label rows of `standing-questions` only through its read verb `standq.labels` (the chief ruled on
2 Dec 2026: a pack reads another pack's rows only through a read verb that pack declares, or a port). Its forms are
that pack's names page; this pack's copies (`forms::LabelsAsked`, `forms::LabelsShown`, `forms::LabelledAnswer`) are
compared byte for byte with its crate. A row it cannot give in its form comes as `None` and is counted
(`FitsRun::unreadable`); the place it sits at keeps its fits.

Code no verb reaches today, and the need that brings its caller (it stays because the filler's entry calls it):

| code | called by the entry for | need |
|---|---|---|
| `walk::walk`, `walk::Clock` | the order of the rungs, the one step up, the cut | G1, G9; the clock G176 |
| `tournament::tournament`, `chunks` | a choice wider than `judge.options.max` | G1, G9 |
| `rung_read::{read_scores, read_head, read_distribution, read_rules, score_request}` | reading `model.score` and the rule rows | G1, G9 |
| `generated::{generate_request, read_generated}` | reading `model.generate` | G1, G9 |
| `note::{note, note_task}` | the note beside an answer | G1, G9; the time left G176 |
| `state::{fit_reserve_state, cut_text}` | the state cut to `judge.state.max_bytes` | G1, G9 |
| `fit::chance_in_use` | the fitted chance when `judge.fit.use` is true | G1, G9 |
| `values::*` validators | a question checked before any rung | G1, G9 |

For the entry, from the old `crates/oneiron-server/src/decision_host/adapters.rs`: a seat with nothing bound, a held
seat and a batch member with no answer ABSTAIN (`rung_read::abstained`); a call admitted after the work time, a
cancelled call and a failed call FAIL (`Read::Errored`); a stop at the token cap is `Read::TokenCap`.

Old files read to the end in the mend run: `ladder/runner.rs`, `ladder/mod.rs`, `decision_host/notes.rs` (its budget
rule is `note::note`; the bounds of a review's notes belong to the callers' prompts, not carried) and `seat.rs`.
Read by its failure and abstention lines and its seat provider only: `decision_host/adapters.rs`. Not compared: the
numbered fixes 12262, 1586, 1587 (`types.rs`) and 9526, 2181, 303 (`read.rs`).

The forms of `model-routing` (`src/model_forms.rs`) follow its names at its commit 4c5f5bd5: `Unable` ends in
`PaidNotCarried` and `AnswerKept`, `CooldownWhy` in `Cleared` and `Recovered`, `CallAnswered` in `partial` (a
`Failure`), `ServedBy` in `model_answered`; `CallAsked` ends in `voice` and `Part` in `ImageMask`. The forms of the
slot (`SlotRequest`, `Terminal`) are not this pack's: it calls no slot. `pack-model-routing` is a dev-dependency, and
`the_forms_of_model_routing_read_byte_for_byte_as_its_own_crate_writes_them` writes the requests of `model.score`,
`model.generate` and `model.offers` with this pack's forms and one answer of each with that crate's, reads each on
the other side and writes it again, byte for byte. A role bound to a paid offer only (`PaidNotCarried`) or to offers
that keep answers (`AnswerKept`) decodes, and `judge.rungs` reads the rung as not seated. A sentence that needs a
paid model call is NOT PASSED with MW-1 (model-routing's need).

## The follow-up run after landing 20 (the second reading's four MED lines and its half line)

- A generated reply that is not JSON FAILS the read (`Read::Errored`), as old `generated.rs` `answers` did (its line
  615), and the walk takes it as every rung's error: with work time left the walk ends refused and no rung after it
  is read; once the time is spent it is the cut. `a_generated_reply_that_is_not_json_fails_the_rung_as_every_rungs_error_does`.
- One label whose weight is missing, negative or not a number makes the generated read abstain (old `answers`, the
  weights collected into an `Option`); the person question is read by the same rule and a reply that weighs one of
  its labels only gives no reading (old `ladder/mod.rs` `joined`).
  `a_label_whose_weight_is_missing_or_negative_makes_the_generated_read_abstain_never_count_as_zero`. A weight that is
  not finite cannot be written in JSON; the reply then does not read and fails, as above.
- The fit's delete rule, above. `an_erase_of_every_label_takes_every_fit_whatever_stands_at_another_place`.
- The Grant, above. `the_grant_the_pack_asks_names_its_jobs_verb_and_the_hubs_verbs_it_calls_and_no_read_power_of_the_core` (renamed in mend run 5).
- Looked at for twins: the head's and the label read's scores already read a missing score as none (no reading, or
  a failed read for the label read); the decision wire's choice takes the highest of the scores given and was not
  compared again with its old file in this run.

NOT carried, found in `seat.rs` and waiting for a ruling: the old single-seat path (`decide_at_remote_seat`, a typed
decision at the decision wire's or the precision seat alone, apart from the ladder) asked a SECOND, fresh measurement
for a negative answer to an accept-type yes/no below the band's low end; a second answer that disagreed abstained, and
an unfinished second measurement never stood for a one-way act. The old ladder had no such rule (its seat provider
asked the seat once), so the walk is true to the ladder; `ReasoningCause::SecondMeasurement` stands in the copied
values and no code makes it. Only the head's reading carries the accept-type rule (it abstains). Whether the entry
carries the single-seat path's rule is a line for the lead.

## Mend run 4 (the third reading's three MED lines; model-routing's published forms at its commit b28203ca)

- THE COPY OF model-routing's FORMS (`src/model_forms.rs`) follows its published names at b28203ca: `Unable` holds
  ELEVEN variants and ends in `OutsideAgent` (index 10). `Offer` is a catalogue row and not copied: its
  `outside_agent` reaches a caller only as that reason. `judge.rungs` read the WHOLE answer of `model.offers` and
  called the rung unseated when it did not decode, so one passed-over offer with a reason the copy could not read hid
  an able offer; it now reads `role` and `able` only (`model_forms::able_offers`, the fields before `unable`), so a
  reason added after the copy hides nothing. Left: an ABLE offer whose `Locality` or `PaidBy` gains a variant still
  makes the able list unreadable (postcard cannot step over a value it cannot read).
  `an_offer_passed_over_for_a_reason_this_copy_cannot_read_hides_no_able_offer`; the forms test now compares an able
  offer, a `Usage`, `Finish::Length`, `Locality::ThirdParty` and `OwnServer` and `Bind::Purpose` byte for byte with
  the landed crate (whose forms are those from before the eleventh variant).
- A CALL ANSWERED IN PART is a failed rung at every rung (`Read::Errored`, which ends the walk with work time left and
  is the cut after it, as every rung's error): old `read.rs` failed a readout that was not of its width ("malformed
  decision read"); for the other rungs, where the old files were not found to say, the lead's ruling.
  `a_call_answered_in_part_fails_the_rung_never_answers_from_the_scores_given`.
- A REFUSED MODEL CALL (or one done with its answer not at hand, or whose answer does not decode) is a failed rung,
  never a decision and never an abstention; a held call is waited on (`rung_read::read_call`, for the entry; no entry
  calls it yet). `a_refused_model_call_fails_the_rung_never_decides`.
- THE FIT DELETES ONLY ON A SERVED READ (above). `a_read_of_the_labels_that_was_not_served_deletes_no_fit_and_says_so`.
  Through the host, the job's first firing ends its receipt in `judge.labels_not_served`
  (`installed_and_used_with_no_step_by_hand`).
- TWIN looked for, NOT mended: an answer of `model.score` or `model.generate` carries `served.passed_over`, a list of
  `PassedOver` in the MIDDLE of `CallAnswered` (before `cost`, `attempt`, `model_answered` and `partial`), so a reason
  added after this copy makes the whole answer unreadable, and `read_call` fails the rung. That fails closed (no
  decision, the walk ends refused), and the copy reads every reason published today; the fields after it cannot be
  read without it. Each new reason of `Unable` must reach this copy before model-routing gives it.

## Mend run 5 (after landing 43: the hub's inner powers, and the hub's forms page at 8fe32ced)

- THE PACK'S GRANT NAMES THE HUB'S VERBS IT CALLS. A call a pack's body makes runs with the pack in the chain of holders
  (`core/core-gate/src/call.rs`: the chain of a nested call is the outer act's holders and the calling pack), so the
  pack's own Grant must name every verb the body calls, and the hub's own verbs its walk calls inside them (the hub's
  names, part 2). Before this run `judge.rungs` in a vault with the REAL hub read every model rung as not seated: its
  inner `model.offers` was refused `grant.missing_power` ("no standing Grant gives model.offers here"), and the body
  reads every inner call that is not done as "not seated". The Grant now names `judge.fit.run`, `model.offers`,
  `model.score`, `model.generate`, `model.bind`, `model.attempt.free`; not `model.attempt.paid` (a walk passes a paid
  offer over until the core carries a paid request: MW-1) and no `.unkept` twin (no call of this pack is off the
  record). `model.score`, `model.generate`, `model.bind` and `model.attempt.free` are named for the rungs' calls, whose
  entry waits on G1 (the core's `checkin.sure_model` is a host port, not a verb a pack fills): no act of this pack
  calls them today, so no test proves them through a walk.
- ONE DOOR AGAINST THE REAL HUB (`tests/typed_judgments/real_hub.rs`): the landed crate `pack-model-routing`, one
  filler of its port `model.slot` set up as the hub's own tests set one up (`packs/pack-model-routing/tests/
  model_routing/fillers.rs`, cut to the kind `Score`), a free offer bound to the decision wire's role, a provider with
  a bare host. `judge_rungs_seats_the_rung_a_free_offer_of_the_real_hub_is_bound_to`: red before the Grant (the
  decision wire's rung not seated; inner word `grant.missing_power`), green after; it compares one request and one
  answer of `model.offers` byte for byte between this pack's copy and the hub's crate.
- THE COPY OF THE HUB'S FORMS follows its page with the forms at 8fe32ced. Nothing of what changed there is this
  pack's: it sends no `AttemptAsked` (with `rung_of_walk`), reads no `Bound`, names no retire job, verb or key, and
  matches no refusal word of a call (`model.failure.timeout`, `model.not_confirmed`, `model.offer_outside_agent` are
  each a rung's error). The landed crate's `Offer` has no `outside_agent` yet; this pack copies no `Offer`.
- TWIN looked for: every inner call of the body is `model.offers` in `judge.rungs`; the job `judge.fit.run` calls no
  verb today (the read verb of `standing-questions` asks its power when it is wired, as above).
- Lines of Rust (net): 13 of code (the Grant, two names, the copy's head comment), 143 of tests (the door, the renamed Grant test).

## The follow-up run after landing 62 (the read verb of `standing-questions`)

- `judge.fit.run` reads its labelled answers through `standq.labels` of the landed pack, nested, every question the
  caller may read, page by page (`LabelsRead::of`, `LabelsRead::paged`). A page refused, held, not at hand, not
  read as its form (strict: no byte left over), or whose cursor does not move on, ends the read NOT SERVED: nothing
  fitted, nothing deleted, the receipt ends `judge.labels_not_served`. A page past `LABELS_READ_CEILING` ends the
  read and the run is refused, as before.
  `a_read_of_the_labels_that_was_not_served_deletes_no_fit_and_says_so` (now also a cursor that does not move on).
- The Grant names `standq.labels` and the core's read power `memory.read` (the Gate asks the nested read's power of
  every holder on the way: without the line the host test runs red, the nested read refused).
  `the_grant_the_pack_asks_names_its_jobs_verb_the_labels_read_with_the_cores_read_and_the_hubs_verbs` (renamed).
  The read power's need is NOT proved through the host: without it the job's scope has no sight and the read is
  served EMPTY, which today looks the same as a vault with no label (G9). The first run that has a label must prove
  a fit WRITTEN by the job before any delete.
- The copies `forms::LabelsAsked` and `forms::LabelsShown` (`labels: Vec<(Place, Option<LabelledAnswer>)>`) are
  compared byte for byte with `pack-standing-questions`' own (`LabelsAsked`, `LabelsShown`, `PlacedLabel`,
  `LabelRow`), every one of the 25 routes, both ways (a dev-dependency, as `pack-model-routing` is).
- With `standing-questions` not installed (`installed.rs`), the job's read is refused and the firing still ends
  `judge.labels_not_served`.
- `ActInput::binds` (landing 61): NOT A FAULT here. No call of this pack can be held: `standq.labels` and
  `model.offers` are reads; `model.score` and `model.generate` are not called until the filler entry (G1). That entry,
  when built, names in `binds` every row its request is made from and the place's fill turn (the row of kind
  `model.fill` keyed by the postcard bytes of the act's place, as `pack-tagging` does in its `src/body.rs`); until the
  hub's run model-routing-12 lands a second ask can open in one walk (need FOLD-HUB-BOUND-ROW).
- Lines: +36 of code (66 added, 30 removed), +91 of tests (104 added, 13 removed). Measured on the builders'
  machine: `test_change.py` 52 tests, 0 failed, 0 ignored, 3.7 s (build 3.2 s, run 0.5 s).

