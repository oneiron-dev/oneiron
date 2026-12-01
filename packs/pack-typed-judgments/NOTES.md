# pack-typed-judgments (pack `judge`): notes after the mend run of the second reading

- Lines of Rust: 2,365 of code (src without `src/tests.rs`), 946 of tests; against 7,808 old lines of the pieces it
  stands for (5,288 of the map's rows that are carried, 1,974 of the rung bodies the design names, 546 of the fit's
  arithmetic). 3,854 old lines are dropped. The mend run added 83 lines of code and 343 of tests.
- Seconds on the builders' machine (`tools/crate_seconds.sh`, median of 3, a shared machine at a load of about 50 to
  80, two measurements): check after a one-line edit 0.46 to 0.57 s, workspace check 0.66 to 0.70 s, tests 1.96 to
  2.66 s (build and run); `test_change.py`:
  41 tests, 0 failed, 0 ignored.
- Gate's second half: 0 of 9 sentences passed; every one waits on a need the brief lists (G1, G9, G176, G15) or on
  the read verb `standing-questions` will publish for its labels. The pure rules behind each are proved as values.
- The four every pack owes: 1 of 4 passed (installed and used with no step by hand). The other three (close, reopen
  and tick; the second reader; the erase) need a fit row that exists, and the fit takes in no labelled answer yet:
  NOT PASSED, "waits for the read verb of standing-questions". No test of them stays that holds on an empty vault.
  The fit on rows that exist is proved as values (`tests::on_rows`).

## The gate (brief section 6)

| # | sentence (short) | state | need | what is proved now |
|---|---|---|---|---|
| 1 | rule rung alone: "when unsure" act goes ahead; pack off: asks | NOT PASSED | G1, G9 | `the_rule_rung_answers_by_name_version_and_input_and_abstains_on_one_it_does_not_know` |
| 2 | fast rung's answer when the slow one is late; receipt names rung and model | NOT PASSED | G1, G9, G176 | `a_cut_step_of_a_one_way_act_abstains_and_a_reversible_one_keeps_its_answer`, `the_last_quarter_of_the_time_is_the_answers` |
| 3 | an error and no answer read as unsure; no row but `judge.fit` | NOT PASSED | G1, G9 | `a_rung_that_abstains_passes_the_question_on_and_all_abstaining_is_unsure`, `a_rungs_error_with_time_left_ends_the_walk_as_refused_and_no_rung_above_is_read`, `a_malformed_label_read_and_a_rule_row_that_is_not_valid_are_failed_reads_not_abstentions` |
| 4 | 100 options at 64: a tournament, every read on the receipt | NOT PASSED | G1, G9 | `a_hundred_options_at_a_bound_of_sixty_four_run_as_a_tournament_with_every_read_pinned` |
| 5 | the job writes a fit; scores unchanged until `judge.fit.use`; reopen and tick run it once more | NOT PASSED | G15, the read verb and the label rows of `standing-questions` | as values: `the_job_writes_each_fit_at_the_place_of_its_labels_and_a_read_is_cut_to_the_calls_place`, `enough_labelled_answers_is_counted_for_the_group_that_is_fitted_not_for_the_question`, `a_fit_changes_no_chance_until_its_use_is_switched_on`, `a_fit_switched_on_moves_an_overconfident_chance` |
| 6 | a rung is handed only what the caller's view served; `judge.fit.read` hides a fit of unreadable labels | NOT PASSED | G1, G9; G15, the read verb and the label rows | as values: `the_job_writes_each_fit_at_the_place_of_its_labels_and_a_read_is_cut_to_the_calls_place` (a fit sits at the place of its labels and is read by a call at that place only) |
| 7 | an erase of a label removes the fit (or, by the kept reading, the next run leaves it out) | NOT PASSED | G15, the read verb and the label rows | as values: `the_next_run_fits_without_an_erased_label_and_a_fit_keeps_no_byte_of_a_label`, `a_label_row_that_does_not_read_is_counted_and_a_run_that_read_no_row_deletes_no_fit` |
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
  (`the_next_run_fits_without_an_erased_label_and_a_fit_keeps_no_byte_of_a_label`); not through the Gate (it waits
  for the read verb of `standing-questions`).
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
- The Settings the walk reads (`judge.band.*`, `judge.side.*`, `judge.options.max`, `judge.tournament.chunk_min`,
  `judge.question.text_max_bytes`, `judge.state.max_bytes`, `judge.score_level.max_bytes`, `judge.note.*`,
  `judge.fit.use`) are NOT declared: a key that nothing reads is not declared (the guide, part 3). Their names
  (`keys`) and today's numbers (`defaults`) stand in the crate, and the pure functions take them as values; the entry
  that reads them from `cx.settings` declares them (G1). Declared today: `judge.rungs`, `judge.head` (the body reads
  them) and `judge.fit.every` (the core's Schedule reads it).
- The clock: G176. `walk::Clock` keeps the old rule (the last quarter of the time is the answer's).
- The fit from real labels: the label rows of `standing-questions` are read in the form its brief gives
  (`forms::LabelledAnswer`, marked `NAMES[standing-questions]`); the chance, route and model of a past answer are on
  the Gate's receipt (G15). Until both land the job fits nothing.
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
  `AbstainWhy::AskUp` is reached by a real reading. The key `judge.side.ask_up_permille` waits with the others (G1).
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
  `judge.fit.run`'s output changed), the place it sits at keeps its fits, and a run that read no label row deletes no
  fit. So real rows landing in another form than `forms::LabelledAnswer` cost no fit and are said in the answer.
- `judge.fit.run` stays `Undo::Unstated` against the brief's line (OneWay): it is the true word. No verb undoes it and
  the next run makes the fit again from its rows; one-way would ask a person at every firing. The lead ruled it.
- The Grant asked keeps the core's read power beside `judge.fit.run`: the job reads the label table. Narrow it to that
  table when the core can name one table in a Grant.
- The Grant's read power: the lead ruled it stays beside `judge.fit.run`. With no read of another pack's table left
  in the body, the job no longer leans on it; the power of the read verb of `standing-questions` is asked in its
  place when that verb is published (a line for the lead).

What the fit needs from the read verb of `standing-questions` (the chief ruled on 2 Dec 2026: a pack reads another
pack's rows only through a read verb that pack declares, or a port; the view is the wall between packs). The body
keeps no read of that pack's table; `judge.fit.run` hands the verb's answer to `JudgeBody::fit_from`. Until the verb
is published a run takes in no labelled answer and fits nothing. The verb is called by the pack's own job at the
vault's level under the pack's own Grant (which then asks that verb's power) and by a run by hand at one place. For
EVERY label row that stands and that the caller is shown (an erased label is not answered), it must answer:

| field | type | what it is |
|---|---|---|
| the place | `Place` | where the label row sits: a fit is fitted from the labels of one place and kept there |
| question, version | `String`, `u32` | the question's name and version |
| answer | `Id` | the answer's row: the case the split joins on (never stored in a fit) |
| fact | `Id` | the fact that labelled it; the answer's own id when labelled by silence |
| label | `bool` | the answer held (for yes/no: the outcome was yes) |
| weight_permille | `u16` | the label's weight in thousandths |
| chance_permille | `u16` | the raw chance the answer was given at (on the answer's receipt: need G15) |
| route | `AnswerRoute` | how the answer was returned: direct, stepped up, step unfinished, selection (each with its rung), rule |
| model | `Id` | the digest of the model pins that measured the chance |
| policy | `u32` | the revision of the bands and thresholds in force |
| yes_no | `Option<bool>` | the answer as given, when it is a yes/no |

All of them in one answer, or in pages with a cursor: one run takes in at most 1,048,576 (`LABELS_READ_CEILING`). A
row the verb cannot give in this form should be counted in its answer, so that the fit can say it
(`FitsRun::unreadable`) and keep the fits of that place. The form is `forms::LabelledAnswer` beside its place.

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

The forms of `model-routing` (`src/model_forms.rs`) follow its names at its commit 1d3e86e4: `CallAsked` ends in
`voice` and `Part` in the variant `ImageMask`. `the_forms_of_model_routing_are_spelt_byte_for_byte` compares the
request of each verb this pack calls and one answer with the published bytes, written out by hand from the names. The
same test against that pack's own crate (a dev-dependency) waits until it is in the tree.

NOT carried, found in `seat.rs` and waiting for a ruling: the old single-seat path (`decide_at_remote_seat`, a typed
decision at the decision wire's or the precision seat alone, apart from the ladder) asked a SECOND, fresh measurement
for a negative answer to an accept-type yes/no below the band's low end; a second answer that disagreed abstained, and
an unfinished second measurement never stood for a one-way act. The old ladder had no such rule (its seat provider
asked the seat once), so the walk is true to the ladder; `ReasoningCause::SecondMeasurement` stands in the copied
values and no code makes it. Only the head's reading carries the accept-type rule (it abstains). Whether the entry
carries the single-seat path's rule is a line for the lead.
