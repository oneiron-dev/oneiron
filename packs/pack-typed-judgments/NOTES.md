# pack-typed-judgments (pack `judge`): notes of the first build

- Lines of Rust: 2,282 of code (src without `src/tests.rs`), 603 of tests; against 7,808 old lines of the pieces it
  stands for (5,288 of the map's rows that are carried, 1,974 of the rung bodies the design names, 546 of the fit's
  arithmetic). 3,854 old lines are dropped.
- Seconds on the builders' machine (`tools/crate_seconds.sh`, median of 3, two measurements on a shared machine at a
  load of about 45): check after a one-line edit 0.87 to 0.97 s, workspace check 0.85 to 1.10 s, tests 3.38 to
  6.04 s (build and run); `test_change.py`: 32 tests, 0 failed.
- Gate's second half: 0 of 9 sentences passed; every one waits on a need the brief lists (G1, G9, G176, G15) or on the
  label rows of `standing-questions`. The pure rules behind each are proved; the four every pack owes pass.

## The gate (brief section 6)

| # | sentence (short) | state | need | what is proved now |
|---|---|---|---|---|
| 1 | rule rung alone: "when unsure" act goes ahead; pack off: asks | NOT PASSED | G1, G9 | `the_rule_rung_answers_by_name_version_and_input_and_abstains_on_one_it_does_not_know` |
| 2 | fast rung's answer when the slow one is late; receipt names rung and model | NOT PASSED | G1, G9, G176 | `a_cut_step_of_a_one_way_act_abstains_and_a_reversible_one_keeps_its_answer`, `the_last_quarter_of_the_time_is_the_answers` |
| 3 | an error and no answer read as unsure; no row but `judge.fit` | NOT PASSED | G1, G9 | `a_rung_that_abstains_passes_the_question_on_and_all_abstaining_is_unsure`, `the_pack_writes_no_row_but_its_fit_and_no_word_of_content` |
| 4 | 100 options at 64: a tournament, every read on the receipt | NOT PASSED | G1, G9 | `a_hundred_options_at_a_bound_of_sixty_four_run_as_a_tournament_with_every_read_pinned` |
| 5 | the job writes a fit; scores unchanged until `judge.fit.use`; reopen and tick run it once more | NOT PASSED | G15, label rows of `standing-questions` | `a_fit_changes_no_chance_until_its_use_is_switched_on`, `close_reopen_and_tick_give_the_same_result_once` (with no labels) |
| 6 | a rung is handed only what the caller's view served; `judge.fit.read` hides a fit of unreadable labels | NOT PASSED | G1, G9; G15 and the label rows | `a_second_reader_who_must_not_see_does_not_see` (the power and the place only) |
| 7 | an erase of a label removes the fit (or, by the kept reading, the next run leaves it out) | NOT PASSED | G15, label rows | `fit_run` deletes the row of a group no longer fitted (no test through the Gate yet) |
| 8 | a paid rung at its cap abstains and the receipt says so; no verb declares money | NOT PASSED | G1, G9 | `the_declaration_names_every_key_of_the_brief_and_marks_none_risky` (no verb declares money) |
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
  the row of a group it no longer fits. Not yet proved through the Gate (no label rows yet).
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
  `judge.fit.use`) are declared with today's numbers, and the pure functions take them as values; the code that reads
  them from `cx.settings` is the filler entry (G1). Today the body reads `judge.rungs` and `judge.head`.
- The clock: G176. `walk::Clock` keeps the old rule (the last quarter of the time is the answer's).
- The fit from real labels: the label rows of `standing-questions` are read in the form its brief gives
  (`forms::LabelledAnswer`, marked `NAMES[standing-questions]`); the chance, route and model of a past answer are on
  the Gate's receipt (G15). Until both land the job fits nothing.
- `judge.fit.read` narrowed to the readers of the labels (sentence 6): a reader rule `ReadersOfSources` would do it, but
  in today's core it also takes the fit with an erase of a label, which the kept reading says it should not. A line
  for the lead.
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
