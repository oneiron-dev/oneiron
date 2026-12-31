# pack-recall-ranking (`recall`): notes of the first build and its three mend runs (3 Dec 2026)

Ranked search: `recall.ask` answers a question with the rows of the vault that bear on it, best first, and says what
was left out and why; `recall.step` is one step of an agent's own loop over the same ranking. Both are READS.
`recall.plan.save` keeps a plan to search by and `recall.plan.get` reads the kept ones. The pack holds no state between
acts, calls no model and sends nothing.

- Lines of Rust (comments and blank lines apart): 1,028 of code added by the first build (body 525, forms 145,
  declaration 102, lib 49, `linear_blend` 136, `claim_decay` 71), on top of the pre-port's 2,923 lines of pure
  modules; 556 lines of tests added. The mend run of 3 Dec 2026: 212 lines of code added and 130 taken out (net
  82: the status gate, the turn fold, the cut to the reader's budget, the ceilings, the `json` form; the profile and
  deadline keys out), 346 lines of tests added and 25 taken out. The second mend run of 3 Dec 2026 (the closing
  reading's four MED and four LOW lines): about 160 lines of code added and 80 taken out in `src/body` and `forms.rs`
  (the fail-closed status gate, an entity served by its label, a Continue that offers budget cuts again, the budget's
  Why, the distinct-turn stop test, the bounded list depth, the core's hex), 120 lines of tests added. The third mend
  run of 3 Dec 2026 (the second reading of the second mend run: one HIGH, two MED, three LOW): the reply form back to
  its frozen shape, the run kind on one machine, `recall.capture.runs` off by default, a row cut twice by the budget
  passed over (63 lines of code added and 49 taken out, comments counted; 68 lines of tests added and 39 taken out).
- `cargo check -p pack-recall-ranking` after a one-line edit: 0.38 s; `cargo check --workspace` after one: 0.48 s;
  `cargo test -p pack-recall-ranking` after one (build and run): 1.91 s, for 114 tests (92 unit tests, 22 doors
  through the base host); 6,728 lines of Rust in the crate (`tools/crate_seconds.sh`, on the builders' machine, 3
  Dec 2026).
- Outside crates: `tiktoken-rs` 0.12.0 (the reader's budget in o200k_base tokens, as the old
  `oneiron-base/src/tokenizer.rs` counted it; its vocabularies are compiled in, it reads no clock or file at run time,
  opens no socket and starts no thread; first build 2.79 s on the builders' machine, with `bstr` and `fancy-regex`
  new), `rust-stemmers` 1.2.0 (the stemmer of the word index, `leaves/leaf-analyzer`, so in the lock before: a passage
  finds the other forms of a word by the stem the index found the row by) and `serde_json` of the workspace (the
  `json` form, as old `serialize/json_format.rs` wrote it).
  Dev-dependencies: `proofs-host`, `core-gate`, `core-memory`, `core-pack`, `core-vault`, `core-secret` (the base
  host's set-up and the core's own verbs that put the test rows), `proptest`.

## The gate (the brief's section 6)

| # | Sentence (short) | Result | Test |
|---|---|---|---|
| 1 | light effort: rows in order with key, version, sources, place, mark `full`; nothing found is an empty list with its mark | PASSED since the row `recall-reads-a-claims-occurred-clock` (its mark waited for G11): with no window the light plan's anchor of now is read on both clocks, and the rows nearest now follow the matches in the room they leave; a window on any clock is read | `reads::a_light_ask_with_every_read_made_is_full_and_the_rows_nearest_now_follow_its_matches` (the order, the mark, the empty list), `reads::a_claim_written_today_that_holds_for_2019_is_found_by_the_time_it_holds_and_carries_both_its_times` (the four clocks of a window) |
| 2 | a row a second reader may not read does not appear; their scores, counts, order equal a vault without it | PASSED (also for a named audience) | `gate::s2_a_row_a_second_reader_may_not_read_does_not_appear_and_her_scores_counts_and_order_equal_a_vault_without_it`, `gate::s2_a_row_a_named_audience_may_not_read_is_not_served_to_the_caller_who_named_her` |
| 3 | a time search narrowed by kind widens until the eligible row is found; a claim that does not decode fails no read | NOT PASSED: the widening by rounds is not built (a window is read on the clock it names, a claim's occurred clock too, to its two ends and no further). The second half holds against a stand-in of the core (a real vault through the base host holds no claim whose body does not decode): such a claim is not served, raises no error and is named nowhere | `body::stand_in_tests::a_claim_whose_body_does_not_decode_is_not_served_named_or_refused` (a stand-in, not the base host) |
| 4 | a deadline of 1 ms returns `partial` naming the deadline; `recall.reader_budget` = `none` returns `skipped`, no run row, no run id | PASSED since the row `an-acts-deadline-cuts-the-cores-reads`. First half PASSED (RANK-N2's other half): the ask hands its deadline on to the core (`CoreCalls::reads_end_by`; the act's frame may carry one too, `ActInput::deadline_ms`, and the sooner holds), and the read the core is making ends at its next look at the clock and gives what it found by then: no read after it is made, the reply is `partial` naming `Deadline`, the receipt ends in `recall.partial` and is `partial` itself. The door has ONE outcome: its steady clock moves a millisecond with each look at it, so 1 ms is met at the first look on any machine. Second half PASSED: with `recall.capture.runs` on, an ask that is not skipped has a run row and names its id, and a skipped one in the same vault has neither | `gate::s4_a_deadline_of_1_ms_returns_partial_and_a_reader_budget_of_none_returns_skipped_with_no_run` (both halves), `body::stand_in_tests::a_plan_past_its_deadline_makes_no_more_reads_and_is_partial` (a stand-in), and in `hosts/home/tests/act_deadline_cuts_reads.rs` `a_tight_deadline_ends_a_read_of_the_core_on_its_way_and_the_act_gives_what_it_found` (every look of a read) and `a_recall_with_a_deadline_of_5_ms_is_answered_in_time_over_ten_thousand_long_turns` (within 15 ms at p95) |
| 5 | after close, reopen, tick: one run row per ask, no word in it; prune drops only old run rows | PASSED with opt-in capture. `recall.keep_run` enqueues only the ask's act id. Runs and outcomes stay on one machine and contain neither question nor served text. `recall.prune` removes runs strictly older than the cutoff, their outcomes and orphaned outcomes in the same place. `CAPTURE_RUNS = false` remains the default: Decision D6 still forbids enqueuing work after a held-row read. | `gate::s5_first_half_after_close_reopen_and_tick_one_run_row_stands_for_each_ask_and_holds_no_word`, `telemetry::b11_s5_capture_runs_opt_in_and_prune_drops_only_old_runs_and_their_outcomes`, `telemetry::b11_capture_runs_default_off_and_opt_in_controls_run_capture` |
| 6 | an erase of a served row seals that reply's run row; `recall.explain` shows it to nobody | NOT PASSED: `recall.explain` hides sealed runs and `recall.outcome.put` refuses them. Sealing on erase still needs RANK-N4: `core-gate/src/call/hooks.rs` does not hand the hook the served keys in a form an erase follows. | `telemetry::b11_explain_and_outcome_put_enforce_place_isolation_and_hide_sealed_runs` (seeded seal only) |
| 7 | at effort high a model stage that would ask or has no line is not started; no held act, no ask, nothing spent; reply `degraded` with the reason | NOT PASSED, G41 and G83: the body has no model stage at all, so no stage that would ask or has no line to pay on is ever put to the test. The test pins the safe side: no stage starts, no nested act, no ask, the reply `degraded` naming G41 | `gate::pin_of_s7_at_effort_high_no_model_stage_starts_at_all_and_the_reply_names_g41` (a pin, not a pass) |
| 8 | a row the route does not admit goes to a model stage as empty text, or the stage is skipped and the reply says so | NOT PASSED, G41 and G109: the stage is skipped for every row, public or private, and the reply names G41, not a row the route does not admit. The test pins the safe side: no row reaches a model, the skipped stage is named, the row is served to its reader | `gate::pin_of_s8_at_effort_max_no_row_goes_to_a_model_stage_and_the_skipped_stage_is_named` (a pin, not a pass) |
| 9 | after `recall.run.drop`, a retract and a prune, no row but `recall.run` and `recall.outcome` changed | PASSED. A retraction appends an outcome to the same run. Drop and prune remove local history only, including sealed runs. All other rows are unchanged apart from Gate bookkeeping (calls, receipts, measurements and newly spent proof nonces). | `telemetry::b11_s9_run_drop_retract_and_prune_change_only_run_and_outcome_tables` |

The four every pack owes (`owed.rs`): installed and used with no step by hand; close, reopen and tick give the same
rows at the same versions (with `recall.capture.runs` on, each ask names its own run); a stranger without the power is refused and a member of
another place is served nothing of home and refused at home; an erase with the pack switched off leaves no word of
the row in any table and the row is not served again. Steps and refusals (`step.rs`): Continue, Widen, Drill, Stop,
Expand (degraded, NEW), each refusal's own word, and a malformed question that abstains. The read-side decay of a
claim through the base host: `gate::a_claim_of_an_ephemeral_class_ranks_below_a_durable_one_after_thirty_days`.
The rules of the mend run (3 Dec 2026), each with a door that was red before it: `reads.rs` (a replaced or
withdrawn claim is never served and the claim that replaced it is, by words and by time; a drill serves no
withdrawn source; a reply is cut to its reader's budget; `none` wins over a caller's number; a contact ages by the
half-life of a person), `step.rs` (Widen from the default rows, 0 stays 0; Stop's own mark; the `json` form),
`passages.rs` (the row `recall-packs-passages-and-spreads-by-time`: a passage and the step that opens the whole, the
budget that counts what is served, whole rows as before, the spread over time) and,
against a stand-in of the core for what no test vault holds (`src/body/stand_in_tests.rs`): a read doubled only to
the fold cap, the read by time's ceiling, the rows' ceiling, a message hit folded into its turn, the critical row
kept first by the reader's budget.

## An ask runs by a plan that is data (row an-ask-runs-by-a-plan-that-is-data)
`src/plan.rs` is the form of a plan and what makes one hold together (`Plan::check`): rounds, each of legs (reads) and a
process, whose decision is the operations on the set and what comes next. The five efforts are plans too
(`src/plans/*.json`, read once in the life of the process). `body/plan_of.rs` chooses: the caller's
(`AskArgs::plan`), else the saved one `recall.effort.plans` names ("A plan is saved and chosen", below), else at medium,
where no leg can read by a vector, the shipped `unicode_v3` (its own section, below), else the effort's own.
`body/run_plan.rs` is the one runner of every plan, with the operations in
`body/run_plan/operations.rs`; what follows under "What the body does" is what the legs (steps 3 and 4) and the
operations (5 to 7) of an effort's plan do, in its order.
- No part of a plan, and no word in it: the act's view, the status gate, each row once, the ceilings of the code, the
  rule that a message folds into its turn. Of each number the caller's word stands first, then the plan's, then the
  Setting's; a plan's tokens never pass the reader's budget in force. A plan that says no cut or no budget is cut to the
  rows asked, where a number is, and to that budget all the same.
- The spread over time a caller asks for is made in `Cut`, before the last one cuts, and a row too long is served as its
  passage in `Pack`, whatever plan is run; a passage bears on the question of the ask and on those its legs say of
  their own. A leg that says its own number of rows reads by it, however the rows are to be spread.
- A vector leg reads by the caller's vector, which is of the ask's own words and of no leg's; where the caller hands
  none, by the one the vault's own embedder makes (`CoreCalls::question_vector`) of the words the leg asks by, the same
  words once. So the vectors of one ask are of one space, and one set of floors judges them.
- A plan that does not hold together is refused `recall.plan_unfit` with the round and the reason before anything is
  read: `Plan::check`, and `check_leg` in `plan_of.rs` (the ceilings of an ask, and the words only one of this body's
  reads understands: `own_words_hold` in `arms.rs`).
- The deadline is asked before each leg after the first. Past it no leg starts, and what was gathered goes through the
  operations of the effort's own plan (`partial`). No number of rounds is refused; but the programs of one plan are
  asked 128 times at most (`PROGRAM_ROUNDS_AT_MOST`), for a search with no deadline has nothing else that ends one that
  always goes again. The next is not asked, and the effort's own plan answers.
- The reply says the plan its caller handed in or somebody named (`Reply::plan`: its name, how many rows each leg found,
  what was not run), and nothing of an effort's own.
- `body::replies_of_today` holds an effort's own plan to the body it took the place of: 490 asks, with spreads,
  passages, documents and the vault's own embedder among them, each with the hash of its reply and every read it asked
  of the core, recorded on that body, under the 20 rows that `recall.rows.default` was shipped with then.
- LEFT OUT by name, while the form keeps their places: learned weights (`Blend::weights` and `Leg::weight` say them by
  hand), the learned choice of the next read (`Next`), the rerank (`Rerank` is said and not started, G41), the second
  question (`Leg::question`).

## A cut names what replaced it, an ask names writers, a reply carries vectors (row recall-forms-replacer-writer-class-and-stored-vectors)
All three stand in the tails of the two forms: a field inside `Cut` or `Served`, which stand in lists, would move the bytes
after it. `Reply::replaced_by` goes beside `cut` and `Reply::vectors` beside `rows`; `replacer_of` and `stored_vector_of`
read them by a row's key.
- The status gate names the replacer by the word of the replaced claim itself (`ClaimBody::replaced_by`), which the reader
  was given. Whether the other claim stands, or is given to the asker, is not looked up and not said.
- `CoreCalls::row_writer_class` tells who wrote a row: by the writer a record, a claim or an edge holds, else by the person
  its stamp names. An ask that names writers holds each find to it in the read that found it (`Ask::wants_find`), before a
  row counts there; an ask that names none asks the core nothing. A message is held to it as its turn where the one rule
  of the fold (`turn_to_fold_into`) has it fold into that, else as itself: where its turn stands outside the places asked,
  only who wrote the message counts.
- A read passes over the rows of other writers, so for such an ask it goes on to as many rows as a read by time takes
  (`Ask::reads_at_most`: 8,192) in place of four times its first limit, and names that ceiling where it stops there. Another
  pack's arm is not told of the writers (`ArmAsked` has no field for them): it is asked again as far.
- A `Drill` and an `Expand` hold to the ask of their handle too, in both.
- A vector is read of a served row alone, after the last cut (`MemoryCalls::stored_vector`); the whole ranked search inside
  a leg reads none.

## A leg is any read, a step is a program (row a-leg-is-any-read-a-step-is-a-program)
`body/arms.rs` makes a leg. The pack's own six arms are functions over the view of the ask, and each is a verb too
(`arms::arm`, one leg over the view of its own act). Any other name is asked through `CoreCalls::read_as_viewer`, and
what it hands in is read again (`read_again`): through the act's own view, then what the leg asks (`Reading::admits`),
then the status gate. A key the view does not give, one of a table no search serves and one with no score above zero are
dropped with no word and no count. `body/program_step.rs` asks a program through `codemode.view` and checks what it ended
by; a step may also call a block the pack ships (`unicode_v3`, below).
- The forms of an arm (`ArmAsked`, `ArmRows`) and their two names stand in the crate `forms-recall-ranking`, which a pack
  that answers one names. Their fields are fixed from here on, as those of the reply are.
- A row of `.sources`, of `.ranked` or of another pack's arm counts as matched by the question, in the floors as in
  `matched`; what the walk alone came to does not, as before.
- Another pack's arm that says it stopped at the rows asked, and of whose rows too few are the asker's to be served, is
  asked again for twice as many, up to the fold cap, as an index is. It is handed a vector only where the caller gave
  one and the leg asks by the ask's own words, and in its frame what is left of a deadline the ask's caller named. One of
  the pack's own arms asked as a verb ends its reads by such a deadline, and says that there may be more.
- `.ranked` is the whole search, the rows nearest now among its rows. It is cut to no budget where its leg names no
  `tokens`. What it read, what kept it from being whole and the claims its gate kept out stand in the reply of the ask.
- `.time` with `take: first` goes by the time a row occurred, where it says one, else by its write; on the learned clock
  by the write alone. A claim says the time it holds, and a record the moment it was put with, where it was.
- The programs of a plan are told the place of each row in each list only where the plan holds one: no other plan pays
  for it.
- THE CAP. A step of a program has `machine.code_guest.budget` units of fuel (2,000,000,000 unless the Owner set another
  number), and a program and its input 1 MiB each. `Process::ProgramShown` cuts the text each row is shown with, not
  the row that is served. Proved over 960,000 bytes of text: whole texts run out of the fuel, 800 characters of each do
  not. It is a case of its own at the end of `Process`: a field added to `ProgramStep` would stand in the middle of a
  plan's bytes, and the plans sent before it would no longer read (`forms-recall-ranking`'s `kept_bytes.tsv`).
- THE PLAN `exact` (`src/plans/exact.json`, `PlanAsked::Shipped`) keeps no index and is no verb: its program looks at the
  texts of the rows its legs found, 200 by the words. So a row that holds the string and that no leg finds is not found
  (one whose string is of signs alone), and because it is shown whole texts, a set of more than 1 MiB of them makes it
  fail: the effort's own plan then answers and says the word. Measured beside the medium plan where fifty rows hold a
  path's words in other orders between the same signs, and one, the oldest, the path itself: `exact` serves that row
  first; the medium plan cut to twenty rows leaves it out, for the others all hold the words and are newer.
- That no row holds the string is a decision of the program (`Next::NoExactHit`), for the rows below would else stand as
  if they did. The effort's own plan answers whole, and its own mark stands: nothing was left out.
- A reply names a leg a program asked for by its read, never by the name the program gave it, which may hold what it
  read; an unknown read of such a leg it names `process`.
- ANOTHER PACK'S READ THROUGH THE WINDOW. `read_as_viewer` judges the read as everybody on the way of the ask but this
  pack: whoever asks, and each pack between. The window of a run is asked for by the agent, `dispatch` and `loop`, so a
  leg there that names `quotes.find` needs all three to hold `quotes.find`, and is named `grant.missing_power` until the
  Owner gives it to them. The Grants `dispatch`, `loop`, `voice` and `board` ask for themselves name `codemode.view`
  alone, for programs.
- THE UPDATE WAITS FOR A YES. This pack's update makes `recall.ask` and `recall.step` run their caller's programs, and
  those of the four packs ask for one more power: none of them lands by itself (`core-pack`'s `can_auto_land`), each
  waits for the Owner's `pack.accept_upgrade`. Where a pack on the way runs without `codemode.view` (whoever took its
  update could not give the power, or the Owner took it back) the effort's own plan answers and the reply names
  `grant.missing_power`. A machine whose build links the newer version of a pack runs nothing of that pack before the
  yes (`gate.not_available_here`), as with every update that asks for more.

## An ask fills the reader's budget (row an-ask-fills-the-readers-budget)
`recall.rows.default` is shipped as 0, no cut of rows: where neither the caller nor its plan says a number, the rows are
served best first until the reader's budget is full, their list ends, or the ceiling of the code (1,000) is met. A number
said, and one the Setting holds at a vault, a project or a person, cuts as it did.
- HOW DEEP IT READS (`Run::goes_deeper`). First as for 20 rows (`ROWS_AT_FIRST`), so where those fill the budget no leg
  reads more than it did. Where they leave it room, the legs that stopped with more to find are made again, and no
  others: as for 320 rows, then as for 1,000. Their decision is done anew over every row found. A window is read once, and
  its leg goes on from the rows it left. A walk made again starts from the rows that match alone: from those it brought
  itself it would go a link further than its plan says. A leg that says its own number of rows is not made again, and
  nothing is for a decision that orders the rows or cuts them to a number: it was made for the rows it was shown. Past
  the deadline nothing is made again either: the budget has room left and the reply is `partial`.
- As many rows are made ready to serve at a time as passages have room in what is left of the budget, and one more, until
  one finds no room and none is left for a passage either: a part said of a row ("A leg narrows by fields", below) may be
  longer than that. The rest go to `cut` unread (`ReaderBudget`), all but the rows nearest now: the question did not ask
  for them, and there may be hundreds. The first batch extends through the last critical candidate: an earlier batch
  must not spend its tokens. Whole rows (`recall.passage_tokens` 0) are all offered, for a later, shorter one may still fit.
- Such a reply names `RowsCeiling` only where it serves 1,000 rows.
- `Widen` doubles the number of rows in force. Where there is none, or where twice the number brings no more rows because
  the budget cuts them, it doubles the budget. An ask by a plan that is not its effort's own and says no number is
  widened from the rows it was served, 20 at the least: a cut inside a plan gives way only to a number the caller says.

## An ask cut by its budget does not pay for the ceiling (row an-ask-cut-by-budget-does-not-pay-for-the-ceiling)
An ask that no number of rows cuts, whether nobody says one or 0 is said, reads and packs no further than fills the
reader's budget. With no budget to fill it is read once.
- IN STEPS OR ONCE (`Ask::goes_in_steps`). Where some budget cuts the ask it is read in the steps told above. Where none
  does (`reader_tokens` 0, or a Setting of 0 and no tokens in the plan) it is read once, for 1,000 rows: a step before
  that would fill nothing. One that says 0 goes in steps only where a deeper one makes all of its legs again: by a plan
  of one round that ends by no program, no order and no number of its own. By any other plan its legs are made once, for
  1,000 rows, as they were, and what they find is packed until the budget is full. Where nobody says 0, a plan that ends
  by a program or an order is read as it was, budget or none: what a program is shown does not grow.
- WHOSE BUDGET, where 0 is said: one that the caller or the Setting names. The core hands every act a value of
  `recall.reader_budget` (`Keys::budget_named`), so every ask of a vault has one. An act that holds none, as only a
  stand-in of the core makes it, is cut to the 4,000 tokens of the code but read to the ceiling at once, as before: the
  test `the_rows_asked_have_a_ceiling_and_a_reply_that_meets_it_says_so` and the "rows 0" lines of
  `replies_of_today.tsv` ask for that one read of 1,000.
- An ask that says 0 names `RowsCeiling` where 1,000 rows were found for it, as before. One whose budget was full at an
  earlier step met no ceiling and names none.
- THE ROWS NEAREST NOW cost the most of all reads, for the core goes through its tables to their ends for them. They stand
  below every match; so where the matches may fill the budget by themselves (at 4,000 tokens, 16 to 19 of them) those are
  packed first, and this read is made only if they leave room. And no step is made for as many of these rows as the one
  before had read (320 after 320) when no leg goes on.
- WHAT IS GIVEN UP: a row after the first that finds no room, so short that it would still fit in what is left (less than a
  passage). It was served where it stood among the same 20, or anywhere where 0 was said; now it is cut. Over the short
  turns below that is 0.17 rows of 117 an ask.
- THE THREE RUNS (23 Dec 2026, `tools/vault_at_size.py --turns 10000 --asks 40 --rounds 3 [--recall-rows N]`, the tool's
  own turns and questions, one filled vault, effort `call`, 4,000 tokens; 120 asks a run). Both engines are release builds
  of `eb1d594835`, where this row began, one with its change and one without: what landed beside it is in neither.
  `N_served` is 15: every ask of every run was served 15 rows. The runs were made in turn, five times over, on a host that
  was building other things as well (load 6 to 23 on 32 processors). Medians of the five in ms, p50 / p95:

  | `recall.ask` | `rows` 20 | none said, the default | `rows` 15 | none said, the engine before (four times) |
  |---|---|---|---|---|
  | round trip | 14.03 / 15.92 | 13.13 / 14.49 | 13.03 / 14.35 | 13.61 / 15.12 |
  | the least and the most p95 of a run | 14.44, 26.87 | 13.57, 26.06 | 13.48, 46.99 | 14.59, 16.75 |
  | whole | 13.26 / 14.71 | 12.49 / 13.80 | 12.29 / 13.62 | 12.99 / 14.44 |
  | parse | 0.15 / 0.19 | 0.14 / 0.17 | 0.14 / 0.17 | 0.14 / 0.17 |
  | admission | 0.24 / 0.34 | 0.22 / 0.34 | 0.22 / 0.31 | 0.22 / 0.34 |
  | pack_body | 6.06 / 6.86 | 5.51 / 5.92 | 5.40 / 5.87 | 5.90 / 6.36 |
  | memory_reads | 3.52 / 4.57 | 3.56 / 4.58 | 3.49 / 4.40 | 3.52 / 4.46 |
  | of them words | 3.39 / 4.44 | 3.46 / 4.49 | 3.39 / 4.31 | 3.40 / 4.34 |
  | commit_prepare | 2.42 / 2.68 | 2.31 / 2.56 | 2.21 / 2.59 | 2.33 / 2.57 |
  | reply | 0.66 / 0.81 | 0.63 / 0.73 | 0.63 / 0.72 | 0.64 / 0.76 |
  | raw reads, a count | 2,380 | 2,336 | 2,325 | 2,380 |

  Both bars hold. The default's p95 is 14.49 ms, and 26.06 in its worst run, where Objective 50 allows 100. It costs 0.10
  ms at p50 and 0.14 at p95 more than `rows` 15: one row is made ready past the 15 that fit, where five were. It makes no
  further step here; one would read the words for 320 rows, 11.53 ms at p50 (one run of `--recall-rows 320`). The first
  ask after a start takes some 150 ms, before this row too (the tokenizer loads): 3 of the 120, so no p95 above shows it.
- OTHER ASKS of the same vault and tool, p50 of the round trip in ms, medians of one to five runs:

  | asks | before | after | `rows` said as many as were served |
  |---|---|---|---|
  | the same questions, 0 rows said | 190.78 | 13.53 | 13.03 |
  | 57 of one word that 16 to 19 turns hold | 38.78 | 7.74 | 7.44 |
  | 114 of one word that 1 to 15 turns hold | 37.86 | 37.87 | 28.30 |
  | the tool's questions, over a vault of turns of 70 to 130 characters | 31.33 | 31.44 | 13.14 (117 rows) |

  The last two are left as they were, within one further step. Few matches: the rows nearest now are read for 320 rows at
  once, some 10 ms more than for the few that have room, for where those are short a second read of whole tables would
  cost some 20 ms here and more in a larger vault. Short turns: the first step reads no more than the ask that says 117,
  but its 80 rows leave the budget room, and the one step after it reads the words for 320. A step sized by what the rows
  before it took of the budget would read less. It is not built.

## A leg narrows by fields and a find names its span (row a-leg-narrows-by-fields-and-a-find-names-its-span)
- `Leg::fields` is asked where a leg's kinds and places are (`Reading::admits`): by the six own arms before their cut to
  `rows`, and for another pack's when its keys are read again. `.ranked` searches under them as a whole (`Ask::fields`):
  each read of the effort's plan, the rows nearest now, and the turn a message would fold into. Any other leg answers for
  the row it found, as with `inside`: a message that holds the fields still comes back as its turn. A claim has no
  fields. No index is read by them: a read stops at the ceilings it always had, and names them.
- A leg never answers its seeds. Where it names none the ask's count as its own, but for `.words`, `.vector` and the
  nearest rows of `.time`: those look from no row, and an effort's own plan finds a seed by them as it always did.
- Nor does it hand on a message that would come back as a seed. The fold and a leg ask ONE rule for that
  (`turn_to_fold_into`; `Reading::answers_a_seed`), the leg before its cut to `rows`: by the kinds, the places, the
  fields and the writers of the ASK, whatever the leg names, and by what the reader is given. Where the message comes back
  as itself it is a row like any other. An arm of another pack is told the seeds and knows of no fold: what it names that
  would come back as one takes no place of the rows asked, nor of the fold cap. HOW FAR THAT GOES: `.ranked` passes over
  its seeds by their keys (`Ask::passed_over`), after its own fold. Where its leg names kinds, places or fields that the
  turn is out of, a message of the turn stands as itself in that search and takes one of its rows; the leg does not hand
  it on, and so hands on fewer.
- `.time` answers rows of one moment as the vault learned them, `first` and nearest alike. HOW FAR THAT GOES: a write is
  told to the millisecond (`Stamp::when`), and a narrowed view gives no finer order, on purpose (NI-12). So the first
  after a seed of its own millisecond is answered, for the seed is left out; which of two others of one millisecond came
  first no pack can know, and they stand by their keys (RANK-N5).
- A SPAN (`Span`, bytes of the text in UTF-8) is said by an arm (`ArmFinds`, a longer form of the same name: the bytes of
  an `ArmRows` are a whole one) and by an order (`Ranked::span`). An order's stands before an arm's; of the arms' that of
  the first list. `Span::of` alone makes a text of one: `str::get` gives no half character, and an empty part is none.
  `pack` cuts the words as the row is read for its reader, and counts what it cut; the passage rule is not asked, however
  long the part is. One longer than the reader's whole budget is cut, and no Continue offers it again. Past a deadline
  the caller named it counts by its bytes, as every row then does, and one that so finds no room is offered again.
- A span that is no part of its text: THE ROW falls back to the passage rule, and the rest of the step stands. The reply
  names the leg or `process` under `not_run` with `recall.span_unfit`, and is `degraded`. An arm's is looked at only after
  the view, the fields and the gate let its row through, so what is said of a row the asker is not given leaves no trace.
- THE BYTES. A leg and a ranked row stand in the middle of a plan and cannot end in a tail: what they took on stands in a
  third case of an option they hold (`Grown` in `forms-recall-ranking`). One that says nothing new is written as it was,
  and a build from before refuses the others. In JSON both are fields, and `deny_unknown_fields` holds.
- NOT HERE: a `label`, or any other word of a program in the reply; an estimate of what a reply's frame costs in `Pack`.

## A plan is saved and chosen (row a-plan-is-saved-and-chosen-under-a-grant)
`recall.plan.save` keeps a plan at the place of the call, `recall.plan.get` reads the kept ones, and the Setting
`recall.effort.plans` names, for an effort, the saved plan its asks run by (`body/plan_versions.rs`, `Keys::saved_plan`,
`plan_of`). Both verbs are in the presets of the two roles that hold `recall.ask`.
- One record of the kind `recall.plan` is one version: its text is the plan as JSON, written once and held by no index of
  words. Its id is made from its plan's id and that text, so it names one record on every machine, and `find` holds the
  record to that id again. The id is the version's name: in the Setting (`<plan id>/<version id>`), in a call
  (`PlanAsked::Saved`, whose `plan` takes a plan's id for its newest or a version's for that one) and in a reply
  (`Reply::plan_version`). The number beside it is what people call it by; two machines apart may give one number to two
  versions, so a call that names a version by a number is refused.
- Memory makes the id of a row from an origin outside its content, so that the mark an erase leaves tells nobody who
  knows the words that the vault held them. The origin here is a hash of the plan's id and the text together, as the
  persona pack's `seat.rs` makes that of a probe: who would try a text against the mark must know the plan's id too,
  which is made from the act that first saved it. What it costs: the text of an erased version can not be saved again
  under the same plan (`memory.row_erased`); under a new one it can.
- The table `recall.plan_index` holds ids and numbers and no word of a plan: a row at a version's id, which goes with its
  record, and a row at the plan's id, which says the newest. Where a plan is named an ask reads one row there and one
  record, that one through the act's own view.
- Of two versions saved apart on two machines both stand, and of the two writes of the plan's row the later one stands on
  both; in one and the same millisecond the core's own order of two such writes decides (the machine's id, then the
  row's version), the same on both. So neither kind says `both_stand`: a record is never changed, and a row of ids holds
  nothing that anybody wrote.
- No row of a kind of this pack's own is a candidate of an ask, whatever leg or arm comes to it (`is_own`, in the one
  filter of every leg, `Reading::admits`). The reads by time leave them out before they are cut to their number
  (`read_past_own`): a read that comes back full with some of them in it is asked again, twice as deep.
- What a caller names and is not given is refused `recall.no_such_plan`. The Setting stops nobody: the effort's own plan
  answers, `degraded`, and `Reply::plan` holds the entry and the word (`not_run`, round 0, the step `recall.effort.plans`).
  So it is after an erase of a plan's newest version, until another version of it is saved or named.
- A saved plan is held to what one handed in with the call is held to, and runs as the asker: its programs and the reads
  of other packs it names have the powers of whoever asks, never those of who saved it. `.ranked` goes on searching by an
  effort's own plan, whatever the Setting names: so a saved plan may have the whole search of its effort as a leg.
- A step of a loop stays on the version its search ran by: the handle holds that version's id (`Handle::plan`, or
  `of_setting` where the Setting chose it), and says so where the effort's own plan answered.
- The update that brings this asks for more (two powers in the presets, an effect), so it waits for the Owner's yes, as
  the one before it does (above). Until then the vault has no kind `recall.plan`: a program that links this version is
  refused a save (`gate.not_available_here`, as is all else of the pack), and one that links the version in force answers
  every ask as before.

## Two plans answer, and one verdict says which is better (row two-plans-answer-and-the-better-is-kept)
`recall.question.put` keeps a question with the rows that bear on it, and three entries fill the port
`experiment.target` of the pack `experiment` for a saved plan: `recall.plan.make`, `recall.plan.run` and
`recall.plan.compare` (`body/two_plans.rs`). The campaign, the cases, the exposure and the verdict are that pack's, and
no form of it changed.
- A kept question is a record of the kind `recall.question` written from its rows. So an erase of one of them takes it,
  and nobody is given it who is not given them all; one that names a row its writer is not given is refused, for nobody
  would be given it. What a version served for it is a record of the kind `recall.question.answer` written from the
  question: the keys of the rows, one a line, each as the reference of a passage names it. No index holds either kind.
- A version is named to the loop by the hash of its text (`VersionNamed::hash`). The thing of a campaign is the record
  of the plan's first version. A plan has one: every later version is saved under the plan's id, whose row in the index
  gives it a higher number, while two of those may share one (above).
- A run is an ask at medium effort, with the version as its plan, at the place the question is kept and under the
  Settings in force there. WHAT STAYS AT THE CAMPAIGN'S PLACE: the programs of the plan, and another pack's read that
  takes its place from its frame, for the core makes both at the place of the act. The core reads no Setting outside
  that place, so a run on a question kept elsewhere is refused (`setting.outside_the_judged_place`).
- THE MEASURES come from the run (`AxisFrom::Run`), in parts of a million, and fixed code takes them: `found`, the
  share of the question's rows among the rows served, and `speed`, `100 / (100 + ms)` of the time the ask took. The
  loop's one scorer, a digest that must equal a label, is not used: many answers are right, and some are right in part.
  A row counts by the key a reply serves it under, so a message counts as its turn.
- HALF A PLAN IS NOT MEASURED. `measure` and `confirm` are handed the measures of a `Whole` alone, and there is none of
  a reply that names a step that did not run, that says a model stage was not started (`Rerank`, G41: a plan that asks
  for one waits for it), or that made no search (`recall.reader_budget` is `none`). `recall.no_exact_hit` and
  `recall.span_unfit` name steps that ran. A leg with nothing to read by (a vector and no embedder, a walk and no row
  to start from) is not made and not named, as in every ask.
- WHO HOLDS WHAT. A run is judged for whoever measures or confirms, for `experiment` and for this pack, as its filler.
  So both ask for `codemode.view`, and this pack for the core's read power beside its three entries. Another pack's
  read that a leg names, and each read a program calls itself, the Owner gives to both packs; until then the refusal
  names it.
- The update asks for more in both packs, so in a vault from before each waits for the Owner's yes, as the ones above
  do.

## A space nobody measured gets no floor (row a-space-nobody-measured-gets-no-floor)
`recall.floor` ships empty. The pair it shipped with, 0.30 and 0.50, was measured for the old engine's own embedder. In
the space of a home embedder, which nobody had measured, it withheld 45.9% of the rows the vector found, and the gap
test left a reply with no row though the words had found the right turn.
- A score's floors are the pair of its kind in its space, else of its space, else of `default`, else none
  (`evidence_floors::NoMatchFloors`, whose `pair` is an `Option`, so no pair stands that nobody set). The old pair stays
  in the pack for a vault that reads by that embedder: `FLOOR_WEAK`, `FLOOR_STRONG`, `EvidenceFloors::default`.
- Without floors no row is withheld and neither vector test abstains; a malformed question abstains as ever. With a pair
  for every score both tests are what they were: `body::replies_of_today` names the old pair and its 490 replies stand
  to the byte. Where only some kinds of a space have a pair, each row is judged by its own, and a space that holds a
  score with no floors is never the poor one.
- An entry that does not read refuses the ask before anything is searched, and so every search of `recall.step`: the
  word is `recall.input_refused`, and each such entry is named. The reply could not say it: its form is frozen and has
  no such place. What needs no floors is answered: a drill, an expand, the arms that hand on raw scores, an ask whose
  reader is given no search.
  - Not at `setting.set`: the core holds a value to its key's type and reads no entry of it, may name no pack
    (`core-gate-tests/tests/core_names_no_pack.rs`), and a hook of this pack's would ask for more than it holds. RANK-N6
    asks for it.
  - What it costs: `agent-loop` takes a refused ask for no memories and says nothing (`body/window.rs`), so its agents
    answer without them until the entry is mended.
  - An entry is not held to name a space that stands: a mistyped id, or a kind written alone, reads as a space and
    judges nothing.
- A vault that has this pack already keeps the pair it accepted. A key's default is a stored row, written when the key
  is new to the vault and taken as it is afterwards (`core-setting/src/row.rs`, `keys_new_in_build` and `read_default`),
  and nothing outside the core's tests proposes a new one yet (`propose_default`). Every space of such a vault is judged
  by 30 and 50 until somebody sets `recall.floor`: to the empty map for no floors at all. Read in the code, not tried.

## `unicode_v3` answers at medium where no vector is read by (row unicode-v3-meets-speed-bar-and-flips-medium-default)
`plan::shipped` knows three names: `exact`, `unicode_v3` (`src/plans/unicode_v3.json`) and `medium`, that effort's own
plan. Asked by its name `medium` answers as its plan written out does, and the reply says which plan it was.
- THE PLAN is one round: 80 rows by the words, 20 by time where the ask has a window, and a step that is shown the first
  1,200 characters of each. It ranks them by the question's words, in scripts without spaces too, places at most 80 (48
  where the question holds Japanese or Chinese), and serves of a longer row the 512 characters (256) they stand in.
- ITS STEP IS A BLOCK, `recall.block.terms` (`src/blocks.rs`, `Process::Block`): logic the pack ships under a name, which
  any plan may call in place of a program. It is told what a program is told and ends by a decision as one does. Every
  number and stop word it goes by stands in the `values` of the plan that calls it, and the code names no plan. So the
  plan is data as before: `recall.plan.get` reads it by its name (`Effort("unicode_v3")`), and a copy with another value
  is written out in an ask or saved like any plan. A value the block does not know, or that is not said, refuses the plan
  with its round before anything is read (`recall.plan_unfit`). A vault without Code Mode runs it too.
- WHY A BLOCK. The plan shipped first with the tested JavaScript for its step. Of the 46.14 ms it took (p50 in release, the
  first machine below) 32.96 were the call of Code Mode, and 23.75 of those the program itself. Beside `medium`'s 18.04 ms
  the bar, 10 ms more, left the program 5.6: it had to run four times as fast in the same guest. With the block all of
  this pack's own work for such an ask is 3.60 ms (`pack_body`, the second machine).
- IT DECIDES AS THE TESTED PROGRAM DOES. It counts characters as JavaScript does (UTF-16 units), tells words, names, white
  space and lower case as the program's expressions do, and adds its numbers up in the same order.
  `hosts/home/tests/medium_default_plan_unicode_v3.rs` runs both, over the 24 questions of a talk and 150 put together of
  pieces of many scripts: the same operations, to the last bit of a score, for every budget, and whole replies to the byte.
- THE BUDGET is the one the caller said (`ProgramAsked::reader_tokens`; 0: no cut), else the value `tokens`, 4,000. The
  step is not told what `recall.reader_budget` says: a larger budget of the Owner's is filled by this plan only where the
  caller says it.
- THE FUEL: none. A block runs in no guest, and its work is bounded by what it is shown.
- THE DEFAULT. Where nobody names a plan, an ask at medium runs by `unicode_v3`, and its reply names it, if the caller
  hands in no vector, no embedder is bound at home (`CoreCalls::has_embedder`, which asks the embedder nothing) and Code
  Mode is there for the asker, whose read is asked once, for no source (`body/plan_of.rs`, `by_default`). Else the
  effort's own plan answers, to the byte as before, and so at every other effort. The last of the three is the row's
  word: the plan itself no longer needs Code Mode, but whoever changes it may put a program there.
  - `recall.effort.plans` stands before the default. An entry `medium` that names a saved copy of `medium`'s own plan
    brings the old answers back.
  - The steps after a search that ran by the default stay on the plan by its name (`body/step.rs`).
  - What it leaves out of such an ask: `unicode_v3` walks no link, from the ask's seeds or from what it found, and serves
    no row for being nearest now. Whoever wants these asks for `medium` by its name.
  - `recall.arm.ranked`, a leg that is a whole search, goes by the plan of its effort as before.
- THE SPEED. An ask by `unicode_v3` was 28 ms slower than one by `medium` and is now 4 ms faster. 240 rows, half of them
  Japanese, 48 asks of each plan in turn after 8 to warm up, timed at the door by the test named above, on 24 Dec 2026.
  p50 / p95 in ms:

  | | `medium` | `unicode_v3` |
  |---|---|---|
  | before, release, 8 cores (Ryzen 7 3800X): the step is the tested program | 18.04 / 20.09 | 46.14 / 52.21 |
  | after, release, 32 processors (Xeon, 2.80 GHz): the step is the block | 15.57 / 17.01 | 11.27 / 12.71 |
  | the same run, by the plan with the tested program in it | | 40.04 / 45.79 |
  | after, the test profile, the same 32 | 31.24 / 33.83 | 29.14 / 31.48 |

  The builder's place moved between the two runs, so the third line is the one to hold the second against: one machine,
  one vault, one run. Where the time of that run goes (`host.steps`; what is left out is under 0.05 at the middle):

  | | `medium` | `unicode_v3` |
  |---|---|---|
  | whole | 15.09 / 16.53 | 10.81 / 12.26 |
  | pack_body | 7.38 / 8.24 | 3.60 / 3.82 |
  | memory_reads | 3.98 / 5.03 | 3.82 / 5.26 |
  | commit_prepare | 2.35 / 2.52 | 2.33 / 2.46 |
  | reply | 0.64 / 0.69 | 0.71 / 0.81 |
  | admission | 0.23 / 0.27 | 0.22 / 0.27 |
  | parse | 0.12 / 0.13 | 0.12 / 0.14 |

  The block runs in no guest, so there is no `host.guest` of it. That of the tested program: view_call 28.10 / 33.16, in it
  wasm_run 20.17 / 24.61, runner 1.96 / 2.17, pack_input 1.37 / 1.44, prepare 0.20 / 0.23, surface 0.11 / 0.15, wasm_drop
  0.10 / 0.15 and wasm_start 0.06 / 0.07.
- `PACK.md` does not tell of the block and of the default yet: its bytes are part of the pack's pin, which is the
  landing's to set.

## A program is shown more where its step names it (row a-plan-names-what-more-its-program-is-shown)
A new way to pack or to walk links is to be a change of a plan's JavaScript and no build: so a program can see how alike
the rows are and how they are linked. `Process::ProgramShownMore` names it: `vectors`, `similarities`, `links`
(`forms_recall_ranking::More`, a closed list), each once and each of all rows shown or of the first so many. The three
shapes and the arithmetic stand in `src/shown_more.rs`; `body/program_step.rs` fills them.
- A STEP THAT NAMES NOTHING is what it was: its bytes, its input to the byte, its cost. So the new case stands at the end
  of `Process` and not a field in `ProgramStep`, for the reason given above of `ProgramShown`.
- THE VIEW. A program is told of the rows it is shown and of no other. Every number is looked up among the keys of those
  rows (`Run::links`), so a link to a row the asker is not given, or that was not found, is left out, with no word and no
  count. A subject is no row the program is shown: it takes a number only where the asker is given it in the places
  asked, else two claims would tell by an equal number of something withheld.
- `supersedes` says something only where both claims stand. The status gate keeps a claim that was replaced out of every
  read, so on one machine a program is shown no replaced claim and the link is null. Both stand where a machine that had
  not heard of the replacement stated the old claim once more: the later write is the one at its key, and it is approved.
- A COSINE is what the core reckons one to be (0 where a vector points nowhere or two widths differ), told in whole
  ten-thousandths with that `unit` beside them: over eighty rows a program's runtime reads them about a millisecond
  sooner than decimals. A caller's vector with no `vector_space` is compared with no row: nobody said that it lies in the
  vault's.
- THE QUESTION'S VECTOR is the one a leg reads by, made once in an ask. A plan that names `vectors` or `similarities` and
  has no leg by the vector has it made for the step, within half of what the deadline leaves.
- THE LIMIT is a program's own: 1 MiB of input, past which the effort's own plan answers and the reply says the word. Eighty
  vectors of 1,024 numbers come to about as much; a matrix over eighty rows is some 16 KB.
- WHAT IT COSTS in a release build, `similarities` of eighty rows with vectors of 1,024 numbers: some 3.3 ms beside the
  same step with nothing named (6.5 ms) on the builder's machine, and 1.3 of the first forty rows. Of the 3.3 about 1.4 is
  the vault reading the vectors, each only where the asker is given its row, 0.6 the 3,160 cosines, 0.8 the program's
  runtime reading them and 0.4 their way to it. OPEN: the landing's machine measured 5.9 beside 10.55 ms on 24 December
  2026, over the row's bar of 5.
- NOT TOLD: how many rows a leg's index holds for the asker in the places asked. The core has no answer to it short of
  reading them (`memory.vector_status` counts the caller's whole view, and only rows with a vector).

## What the body does (the design's 3.8, as far as `MemoryCalls` reads today)
1. Reads the frame (place from the input), the args (ceilings in code: 1 MiB of question, 65,536 dimensions, 1,024
   kinds, 1,024 seeds, 1,024 places, 2 MiB of handle), the keys in force (a value it cannot take leaves today's value, but for an
   entry of `recall.floor`, which refuses the ask: above).
2. `recall.reader_budget` = `none`: `skipped`, no read, no run id. Effort and deadline resolved (`call` is light
   with `recall.deadline_ms.call`; zero refused; no upper bound, CHOICE[RANK-2]).
3. The word read and the vector read through `plain_search`, apart, so each keeps its own raw score; each asked again
   with twice the limit while it came back full and the kinds asked for left too few (#10363: a row of another kind
   never fills the list), up to the old fold cap (the first limit times 4); stopped there still short, the reply
   names `ReadCeiling`. The list depth is `recall.fusion.list_depth`. The caller's rows have the ceiling of the old
   `MAX_SEARCH_LIMIT` (`scoped_word_read_limit`: 0 and a number past 1,000 serve at most 1,000, named
   `RowsCeiling`). The status gate (old `filters.rs`, `claim_surfaceable`) keeps out of every read a claim replaced,
   withdrawn or not approved, before it counts: it goes to `cut` with its reason. A claim whose body does not decode
   is kept out too, fail-closed as the old gate: not served, no error, its key named nowhere and NOT counted (also
   in a drill): the frozen reply form has no field for the count (a line for a later form version, below). A read stops asking again when it holds enough DISTINCT RESULTS once its
   messages fold into their turns (`turn_fold::rows_holding_distinct_results`, each message's turn from its field
   `turn`, old `text.rs` 501 to 505), counting the rows a step passes over as wanted too. The list depth past 1,000
   leaves today's 80 (it would lift the ceiling of every read).
4. A window by time, on the clock it names. Every row has the learned clock, its write: `read_rows` with
   `Filter::written` over records, entities and claims. Only a claim that names a time it holds and a record put with
   the moment it `occurred` have the occurred clock: `read_by_clocks` (the core's answer to G11) gives the claims whose
   `holds` meets the window and the records whose moment lies in it, whenever they were written. `Learned` is the first
   read, `Occurred` the second, `Both` the second with the write in the window too, `Either` what the two find. A window
   is a read of its own beside the words and the vector, not a filter over them.
   Each read takes the kinds asked for and up to 8,192 rows (old `MAX_TEMPORAL_SEEK_BUFFER`) in key order; one past it
   names `ReadCeiling`. Each row is scored as the old read by time scores it (`alpha × proximity + (1 − alpha) ×
   recency`, alpha by the age of the window's end) on the window's clock, a row with no occurred clock on the learned
   one, the best at the list's depth kept. Where the window reads the occurred clock, a claim whose time is over is
   what was asked for: its access factor (step 6) is its age's, not zero.
   Where a window on `Occurred` is the only read that found a row, nothing ranks the records of it but when each was
   written, which for a conversation replayed is the order of the replay. So the records that say when they occurred
   take the places they hold among themselves in that order, the first of them first and those of one moment as the
   vault learned them (`as_they_occurred`); a claim keeps its place. It is done before the rows of the window are cut to
   the list, and once more after the blend, before the cut to the rows asked and the reader's budget: a short reply holds
   the beginning of a conversation longer than the list too, and a Continue goes on from there. Where the words, a vector
   or the walk found a row, the order is by the match, as in every ask.
   Then, from medium effort up, the walk of the graph (`body/walk.rs` over the core's `MemoryCalls::graph_walk`; row
   recall-walks-the-graph-from-seeds), as many links deep as its leg's `links` says (in the efforts' own plans 1, 2, 4,
   10; light has no such leg). A link is one stored edge between two entities, of a kind that indexes its edges for the
   graph. The walk starts from the caller's `seeds` that the reader is given, or, when the caller names none, from the
   word read's best rows, as many as the rows asked (where none are, 20 at first). An entity's row seeds itself and a
   claim its subject; a row with no entity (a record) seeds nothing. Its finds are the row of each entity reached (the
   seeds' own over no link) and the claims about it, each with the entity's weight; a seed row is no find of its own
   walk. At most the reads' limit is kept, and the rows it reads end at four times that (`ReadCeiling`). An edge is
   crossed only where the reader's view gives the edge's own row and the entity at its other end, so a withheld row is
   never crossed, and the weights are those of a vault without it.
   With no window named, the effort's anchor of now is read last, once the floors (step 5) are past, where the matches
   and the rows linked to them leave room in the rows asked (where none are, 20 at first); not for a question that
   nothing (more) matches, whatever the walk finds. It reads the rows written in the last seven days (`window_radius`)
   and the claims that say they hold within seven days of now, of each read the last written, as many as the rows asked
   (where none are, 320 at first: a second such read would cost more than the rows); at max effort, whose anchor both
   clocks must meet, those claims and the records that occurred within them, and no other row. They are of the worlds
   the matches stand in (an ask that names no question and no seed to walk from: of every world the asker reads), so
   that, as with every other read here, the rows do not hang on the place the ask is made from. Each is scored by its
   time, a claim's times its access factor (zero for one whose time is over: it is left out), and the best take the
   room, below every row found, with `Matched` 0; of equal scores the last written. They are not in the blend: no
   score or place of a row found changes, and none of them scores above one. For this one read the core goes through
   the tables of records and claims to their ends, once for each of those worlds (entities it finds by the order
   Memory keeps of a world), so an ask whose matches fill its rows costs nothing more.
   Then a message hit folds into its turn (`turn_fold`; NAMES[talk]: `talk.message` with its field `turn`,
   `talk.turn`): the turn takes its place with the better score on each read, when the reader is given the turn and
   the kinds asked admit it.
   THE PLACES ASKED (`AskArgs::inside`; the row `recall-and-search-narrow-inside-places-on-the-callers-word`). Every read
   above is told of them before it counts or scores (`Query::inside`, `Filter::inside`, `graph_walk_inside`), so a reply
   is, row for row and score for score, that of a vault that holds only the rows inside them. A row outside is named
   nowhere, `cut` included, and a message whose turn stands outside stands as itself. The asker's Grant is judged first
   and stays the boundary: a place he may not read is as an empty one, and nothing says more of it. An ask that names no
   place looks wherever its asker reads, or, with the Setting `recall.inside_default` at `frame_place`, inside the place of
   its act (`places_asked`): the one thing that makes a reply hang on where the ask is made from. A step is held to the
   places of its ask, a `Drill`'s sources too; an `Expand` opens the row it names wherever that stands, and a saved plan
   is found wherever it is kept, for it is no row of the answer. The places of a plan's leg are a choice among what the
   leg finds inside the ask's (`Ask::counts_inside`), and move no score of the index. An arm asked as a verb, by a caller
   or by the program of a plan, looks inside the places it is told and does not read the Setting.
5. The floors before the blend, by the old `reply_abstains` whole: a malformed question, or vector scores all under
   their space's and kind's floors with no word hit (or a uniformly mediocre list), abstain (`abstained`, no row). A row found only by the vector
   under its weak floor is withheld and counted in `withheld_by_floor`; one the walk came to as well stays by its links,
   as a row the question did not match. Links are no evidence for `reply_abstains`: as in the old code, they keep no
   reply it withholds. A space no entry of `recall.floor` is for has no floors: only the malformed question abstains
   there.
   A reply that abstains by the floors counts every row the reads had found in `withheld_by_floor` (but for one an earlier
   step served), so that its caller can tell it from the reply of a vault that holds nothing on the question. One that
   abstains because the question is malformed counts none: no floor held a row back.
6. The blend: the old linear-log blend (`linear_blend`, ported in this run from `oneiron-retrieval/src/fusion.rs`):
   each read's list z-scored against its own top `recall.fusion.list_depth` rows, a row a list missed at that list's
   lowest z, summed as the channel relevance; recency `2^(-age/half_life)` by the kind's `recall.decay.half_life`
   as one of four modulators; the weights of `recall.blend.w`; `exp`, then the access factor once: a claim's
   read-side decay by the aging class of its predicate's root (`claim_decay`, `recall.decay.access`; zero for a
   claim replaced, withdrawn or held until now; a reaction at its standalone weight). Salience, confidence and
   gravity stay neutral: the old ones read fields of a record's body that the core's rows do not carry.
   Rows the question did not match go below those it did (FIX 22182). Each row once (`check_rows_distinct`).
   A CHOICE: the walk's list holds only the rows the question did not match, so the walk orders those among themselves
   and never the matches. In a list of every row it came to, a match with no links (a record has no entity) would take
   the lowest z and sink below a weaker match that has some.
7. The cut to the rows asked, where a number is (the rest named in `cut`), each served row with its key, version,
   kind, place, sources (`sources_of`: shown keys and a count of the rest), score, the parts of its score and its
   words as the view gives them (a record's text; a claim's predicate and value; an entity's label and visible document).
   `Step::Expand` opens `doc-text:<entity>` or `doc-section:<entity>:<number>` by the full hex id or the entity's
   `memory.entity/<hex>` reference. Both re-read the entity and document as the caller. A section follows the importer:
   blocks separated by blank lines, 0 before the first `#` block, then one section per heading. Its `whole` opens the
   full text without the label.
   Then the cut to the reader's budget in o200k_base tokens of the rows' words (`reader_tokens`, else
   `recall.reader_budget`, whose `none` wins; 0 is no cut): critical rows offered first
   (`budget_cut::select_critical_first`), a row past what is left goes to `cut` (`ReaderBudget`). Kept rows stay in
   rank order. A record or entity can set `critical`, `pinned` or `high_importance` to `true`, `yes` or `1`, or
   `importance` to `high` or `critical`. A claim can name a flag in its dotted predicate (e.g. `critical.allergy`),
   unless negated by `false`, `no` or `0`, or state a high or critical `importance`. These are explicit markers, not
   an inference from free text or from the write-time stake (RANK-N3).
   A budget that cut every row: `degraded`, the empty reply's reason
   `filter_matched_none` with the ported hint for a budget cut, each row named in `cut` (`ReaderBudget`); no Why
   value is added (the frozen form has none for it). A `Continue` passes over the rows SERVED (the handle keeps their
   keys) and the rows each longer than the reader's WHOLE budget on its own (no step under it can serve them); every
   other row the budget cut, for want of room only, is offered again in its rank order, so over the steps each row is
   served once and none is dropped (the fourth mend run; a row was dropped before when cut on two steps running).
   PASSAGES (the row `recall-packs-passages-and-spreads-by-time`): a row whose words are longer than
   `recall.passage_tokens` (default 256; 0: whole rows, and all of this step as it was), or than the whole budget, is
   served as the piece of them that bears on the question (`src/passage.rs`), and the budget counts what is served. The
   piece is made here, of the rows this step serves and of no other candidate, from the words the view gave; it is
   stored nowhere and moves no rank and no score. The index says which rows hold the words asked for, not where, so the
   place is looked for in the words by the index's rule: a word itself, another form of it by the English stem,
   characters two and two in a script without spaces; a word that merely looks alike is no match; a row that holds none
   of them (found by the vector, or by a stem of another language) shows its beginning. `Reply::served_as` names each
   text as whole or a passage, with the reference (`<table>/<key in hex>`) that a step's `Expand` opens whole, read
   again through the view and cut to no budget. A row is passed over for good only where not one word of it fits the
   whole budget. An act handed no value of the key (a stand-in of the core: a vault hands one of every declared key)
   serves whole rows.
   THE SPREAD, where the caller names `spread_stretches` (`src/time_spread.rs`), before the cut to the rows asked: the
   rows that match give their best in turn, one for each stretch of time. A window is cut into equal parts, rows outside
   it last; with none, the stretches are made around the times farthest from each other, as equal parts of the whole
   span would put a year's sessions in one stretch beside a row of long ago. The reads go up to four times as deep, or
   one crowded day fills them alone. The rows that match nothing stay below, as they stood.
   Text in `txt`, `md`, `json`, `toon`, `yaml`, `openai-compat`, `anthropic-messages` or `gemini`. The last three
   wrap the numbered text as a user message. A passage is marked as one; `json`, `toon` and `yaml` name what opens
   the whole. `run` is None
   unless `recall.capture.runs` is on (off by default). With it on, a run id may name
   NO row: the Gate lands an act without its work when the hook fails, cannot start or its enqueue is not taken
   (core-gate's `HookWork`); a caller treats a run with no row as never recorded.
- The mark: `full` when every read of the plan was made; `degraded` when one was not (an unsupported `Expand`
  reference), a model stage was not started (G41) or a read met a ceiling; `abstained`; `skipped`; `stopped` (`Step::Stop`). A receipt
  ends in the mark's word (none for `full` and `stopped`).

## Old lines
| Piece | Old lines it stands for | New lines |
|---|---|---|
| Declaration and forms (REWRITE) | `oneiron-verb-wire/src/memory/recall/` 394; `context_pack/builder/` 2,804, `context_pack/mod.rs` 65, `types.rs` 63 (the input and reply forms: the cases) | 247 (forms 145, declaration 102) |
| The body of `recall.ask` (PORT, partial) | the parts it runs of `pipeline/builder/` 1,137, `builder_effort.rs` 98, `execution/pack.rs` 880, the collectors of `pipeline/channels.rs` 1,031 and `scoped_channels.rs` 795, `blend.rs` 416, `budget.rs` 627; `memory/recall/mod.rs` 879, `selection.rs` 311, `call_mode.rs` 75 | 460 (ask 260, render 22, keys and dispatch 178) |
| The linear-log blend (PORT, whole) | `oneiron-retrieval/src/fusion.rs` lines 40 to 175, 226 to 300, 340 to 430 (about 310), the seed weights of `retrieval_telemetry.rs` (19); cases `fusion/tests.rs` 1 to 158 | 136 |
| The read-side decay of a claim (PORT, whole) | `claim/decay.rs` 175, the constants of `oneiron-verb-wire/src/claim/decay.rs` (60) and `aging_profiles.rs` 49 to 61, `predicate_root` (6), the reaction weight (5) | 71 |
| `recall.step` (PORT, partial) | `pipeline/retrieval_loop.rs` 585 | 65 |
| The status gate (PORT, the mend runs) | `pipeline/filters.rs` lines 23 to 156 and `claim/source_trust.rs` `claim_surfaceable` (about 140) | 40 (`status_gate`, `passes_status_gate`, `cut_of_the_gate`) |
| The turn fold and the reader's budget, wired (the mend runs) | the callers in `pipeline/execution/channels/text.rs` (with its distinct-turn stop, 501 to 505 and 555 to 566) and `pipeline/budget.rs` of the two pre-ported modules; `serialize/token_budget.rs`; `context_pack/empty_pack.rs` 92 to 101 | about 115 (`fold_into_turns`, `holds_enough`, `turn_of`, `cut_to_reader_budget`) |
| The `json` form (PORT) | `serialize/json_format.rs` 41 | 16 |
| Pure modules (the pre-port, `PORTED.md`) | about 4,250 | 2,923 |
A clean count of the old lines behind the body is not possible: it runs the rules of the pure modules over the core's
reads, and the old files it stands for are only partly carried (the rest is listed below as not done).

## What stays after an erase
A run holds its id, the ask's act id, the recording time and a seal, never text. Outcomes may still name
row keys until drop or prune. Erase does not yet seal their run (RANK-N4). A read keeps no answer.
An erased version of a saved plan takes its row of the index with it; the plan's own row
stays, ids and numbers alone. A kept question goes with any row it was written from, and what a version served for it
goes with the question. The erase test scans every stored
row for the erased row's words, after the pack was switched off. A `recall.step` handle is the caller's own data (it
holds the caller's question and the keys of the rows served to it); it is never stored by the pack.

## Local run history

Set `recall.capture.runs` to `true` to record runs. After an ask that is not skipped, `recall.keep_run`
enqueues `recall.run.record`. An ask that serves a held row cannot enqueue this work (Decision D6).
`recall.outcome.put` reports up to 128 used and 128 ignored keys, all distinct. A retraction or correction
can reference an earlier outcome of that run. `recall.explain` returns the run and those reports in outcome id order, never the
question or the rows. Both verbs treat a sealed run or one in another place as absent.

`recall.run.drop` removes one run and its reports. An Owner or Steward calls `recall.prune` directly at
each place, using `recall.runs.keep_for` (default 30 days) or overriding it for one call. `recall.prune.every`
is the cadence in hours for callers (default 24, minimum 1), not a scheduled job: Schedule reads an integer
as milliseconds. No machine prunes another's rows.

## NOT done, each with its reason

- `recall.step` still names no run and writes no run row: the hook is on `recall.ask` only.
- FOR A LATER VERSION OF THE REPLY FORM (`recall.form.reply` is FROZEN for its callers, the brief's section 8): the
  count of claims withheld because their body does not decode, and a Why value of its own for a budget that cut
  every row. The run: `Reply::run` was in the frozen form and stays; a caller finds the run row later through
  `recall.explain` with that id, as the row stays the pack's own.
- The deadline cut is BUILT: before each read after the first, on the time the act has spent (second mend run); and one
  the caller names, in the question or in the act's frame, binds the act to its end (the row
  `an-acts-deadline-cuts-the-cores-reads`). Past it the core ends the read it is making, and a word or vector read is not
  asked again for more rows. From then on no row is counted in tokens, as to count the long rows of one reply takes longer
  than the reads: a row of more bytes than `recall.passage_tokens` is served as a passage of so many bytes. A reply that
  would abstain is `partial`, as nobody knows what the reads it cut would have found. The last look leaves the 4 ms the
  core and the door need to write the act down and to send the rows (`TO_ANSWER_MS`, measured over 10,000 long turns): a
  reply made later is not with its caller in time, and is `partial` though its reads were all made. An ask that names no
  deadline is what it was: the 100 ms of call mode and the 5,000 of light effort keep a further read from being made and
  cut nothing else, so the first ask after a start, which waits some 100 ms for the tokenizer to load, is whole.
  `recall.partial` is declared. What waits: the keys `recall.deadline_ms.call` and `recall.deadline_ms.default`, still NOT
  DECLARED (today's 100 and 5,000 ms stand in code); a caller's zero is still refused.
- The key `recall.effort.profiles` is NOT DECLARED: what it was to hold is an effort's plan, which is data in the code
  (`src/plans/*.json`: the walk's links, the rerank's rows). Its two numbers no plan says wait beside what will read
  them: `time_score::TIME_ROUNDS` for the widening of a window by rounds (not built), `next_read_policy::POLICY_STEPS`
  for the loop of reads (RANK-N1, G141). The old table (`EffortProfile::today`) is read by tests alone.
- The walk has no edge to cross in real use yet: `code.edge` (`pack-code-history`), the one kind of edges a shipped
  pack declares, is not indexed for the graph, and no verb writes Memory's own `memory.edge`. Until a pack's edges
  are, a walk adds only the seeds' own entities and what is said about them. It has no ceiling of its own on the edges
  it crosses, a hub's included (the core's `index/NOTES.md`); the deadline ends it on its way.
- Sounds: G11. The widening of a time window by rounds: not built. BUILT by the row
  `recall-reads-a-claims-occurred-clock` (step 4): a window on a claim's occurred clock, and the anchor of now as the
  old one was, the rows nearest now served below the matched ones; and by `a-record-carries-the-time-it-occurred`, the
  same clock of a record, whose writer says it. So a default ask (an agent's window, a call) is
  served rows it did not match where its matches leave room; the text forms do not yet write a row's two times.
- The rerank in two passes, the model-written second question: G41 (and G113 for pass 2, G83 for the line). No call
  of `model-routing` is made, so it is no dev-dependency yet.
- The affect signal through `affect.read` (`recall.signal.affect.on`): not built. Affect has landed and its names are
  published, but in the old code every affect stage is OFF by default (`affect_scores::AffectPolicy::default`: no
  arousal stretch, no availability floor, no congruence weight), so on by default it would change no rank; turned
  on, availability shaping needs whether a claim is critical (old `criticality.rs` reads the policy manifest, not
  reachable from a pack's seat) and congruence needs the caller's mood as a rating, a field `AskArgs` does not carry
  (a new field would change a frozen form). The community signal, the blend weights learned over the seeds of
  `recall.blend.w` and `recall.fit.*` (G141), the learned choice of the next read (`recall.policy.*`),
  `recall.rows.ask_above` (G9).
- Salience, confidence and gravity, the other three modulators of the blend, stay neutral: the old ones read fields
  of a record's body (`decode_msgpack_float`) that the core's rows do not carry.
- `match_rank` is called with `named_entity` false for every row: harmless today (with no rerank the order is the
  blend's, so every unmatched row moves); it matters once the rerank lands (a person, an organisation or a
  relationship then still moves).
- RANK-N3: the stake of a claim is an input of `state_claim` and is not stored. The world share (`budget_cut`'s
  share rules), the per-kind caps, the capability budget and document lane fusion are ported and not called.
- A passage says nothing of who spoke or when beside what the row itself says, and a stem of a language other than
  English is not looked for in it (the index stems every language it detects): such a row shows the passage where a word
  stands itself, else its beginning.
- The keys `recall.floor` for the one measured profile (0.15 and 0.25): which space it is was not found in this run.
- `RankingNumbers::shipped()` (the anomalous repeat run 32, the gap ratio 0.1) are read as constants, not keys yet.
- `PACK.md` and the skill "tune ranked search": not written.
- A second reading of the pre-port's modules against the old files: made for `match_rank` and `evidence_floors` (both hold); not made for the other 14.

## Names other packs lean on
`recall.ask`, with its forms field by field: the crate `forms-recall-ranking` (`packs/forms-recall-ranking/src/lib.rs`),
which every pack that asks names: `voice` and `agent-loop` spell none of them, and a field added there stops the build
of each. `recall.step`: `src/forms.rs`.
The reply form `recall.form.reply` (`Reply`, `Why`) is FROZEN, as before the CHANGED (2) lines: eleven fields, seven
Why values; a caller built with those alone reads every reply (`tests::an_older_callers_copy_of_the_reply`). After them,
as after the twelve fields of an ask, comes a TAIL: the fields added since, in the order their rows landed, written up to
the last that says something (`forms_recall_ranking::ends_in_a_tail`) and each read as saying nothing where the bytes end
before it (`forms_recall_ranking::read_tail`). An ask's: `spread_stretches`, `plan`, `inside`, then `writer_classes` and
`include_vectors`. A reply's: `served_as` (the row `recall-packs-passages-and-spreads-by-time`), said only where a text is
a passage or the rows are spread, then `plan`, said only where the caller handed one in or a saved one was named, then
`plan_version`, said only of a saved one, then `replaced_by`, said only where a row of `cut` names the claim that replaced
it, then `vectors`, said only where they were asked for and a row is served. A caller of eleven fields reads such a reply
by `postcard::from_bytes`, which leaves the rest. A tail is read only at the end of all, so a step's handle, which holds an
ask before other fields, ends in the ask's tail itself.
A served row (`Served`) has eleven fields: `occurred` and `learned` came at its end with the row
`recall-reads-a-claims-occurred-clock`. A caller of nine fields misreads a reply that holds a row; no reply is stored.
`Signal`, inside a served row, has a sixth value since the walk (`Walk`, added at the end): a caller without it cannot
read a reply that serves a walked row.
The names of its kinds stand in `forms_recall_ranking::kinds`. It offers no port, and fills one for a saved plan:
`experiment.target` of the pack `experiment` (its names in `src/lib.rs`, its forms from the crate
`forms-experiment-loop`). The pack READS two kinds by name: `talk.message` (its field `turn`) and `talk.turn`
(NAMES[talk], as `tagging`'s published names read them).

## Caller-supplied retrieval sets (`recall.op.*`)

The four reads in `src/body/operators.rs` have the search frame, require read sight and are in the Member, Steward
and Delegate presets. No plan runs and no hook captures them. `MemoryCalls::read_row` on the act's view and the claim
status gate come before scoring. Text uses the search's record, claim and entity/document readers, plus title and body
fields and a turn's own words and visible messages (up to 128, in message order). Edge keys are links, not text inputs.
The operators accept the first 512 inputs in a frame of up to 256 KiB of arguments; a ranked result has at most 256 rows.

- Rerank uses lowercased alphanumeric terms on the first 64 KiB: 70% unique term coverage, 20% for an exact phrase,
  10% prior. No terms means prior alone. MMR compares sets from the first 512 words of that text, updating each
  remaining row's maximum Jaccard overlap only against the new selection.
- Diffusion adds each damped wave to the seeds' heat and normalizes the total to parts per million. The key prefix
  of `memory.edge` selects outgoing links (128 per source, 4,096 per call). Each distinct destination must itself
  read before the split. Neither hidden seeds nor unshown destinations get a share. No neighbor affects the drop count.
- Expansion uses the same bounded outgoing links. It charges each whole text (at most 1 MiB) and each neighbor label
  (first 160 characters) separately against one budget. No part of a row that would exceed the budget is served.

## Corpus telemetry (`recall.stats`)

The Gate requires read sight as for a search. The reply has no row keys. Memory's `word_corpus_stats` returns
visible documents and DF but not length. `WordLengths` observes the same word documents in that one read through
the act's narrowed view. It sums the channel lengths as `WordDocument::total` does, applies the same place union,
and divides in integers after scaling by 1,000. There is no separate read of the index or a shared vault total.
The table counts use `read_rows_after` with a place filter, weighing rows instead of handing them out. A row inside
several requested places counts only at the first. The frame deadline applies to both reads.

## Five-Loss Guard List (break-to-prove)

- **secret leaves**: Hidden rows contribute to neither the visible counts nor term DF, even when their place is requested. Guard: `tests/recall_ranking/main.rs::stats::hidden_rows_change_neither_counts_nor_df_nor_any_reply_byte`. Break: in `src/body/stats.rs`, `&asked.tables, &asked.places, &asked.terms` becomes `&asked.tables, &[], &asked.terms`.
- **secret leaves**: A document expansion with a handle narrowed to one place does not serve a document outside that place, even to a reader who can read both. Guard: `tests/recall_ranking/main.rs::passages::recall_step_expand_returns_document_ladder_sections_and_text`. Break: in `src/body/step.rs`, `open_reference`, `document || !h.required_places.is_empty()` becomes `!h.required_places.is_empty()`.
- **secret leaves**: A neighbor summary is the visible destination’s own label; no link opens an unreadable target. Guard: `tests/recall_ranking/main.rs::operators::op_expand_returns_full_text_respects_token_budget_and_skips_unreadable`. Break: in `src/body/operators.rs`, `neighbors`, `self.row(&key)?` becomes `self.row(source)?`.
