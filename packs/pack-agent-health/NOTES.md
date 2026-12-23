# agent-health (`health`): notes of the first build

## The three numbers (on the builders' machine)
- Lines of Rust: 2,943 in the crate; 1,978 of code and 965 of tests (`src/tests.rs` 300, `tests/agent_health/` 665).
  The second mend run added 354 lines of code (net; about 195 of them the published forms of `tasks`, `agent-definitions` and
  `agent-dispatch`, which now stand in `forms-tasks`, `forms-agentdef` and `forms-dispatch`) and 246 of tests; the
  follow-up run after the landing 13 of code (net) and 55 of tests; the run that built the random draw on the core's `act_random` 13 of code (net) and 71 of tests (net); its warm check 0.31 s, its tests build 0.8 s, run 0.9 s. The old code the built pieces stand for: about 3,500 lines (table below); the brief's estimate for the whole
  pack is 5,500 against 11,111 old lines.
- `cargo check -p pack-agent-health` after a warm one-line edit: 0.78 s; its tests (`tools/test_change.py`): build 1.2 s,
  run 0.9 s (on a shared machine, load 15).
- The run that mended the second reading of w3: 57 lines of code (net) and 102 of tests; `cargo check -p
  pack-agent-health` after a touch 4.3 s; `tools/test_change.py`: build 38.5 s (after the merge of `rebuild`), run 2.2 s,
  53 tests.
- The run that added the style numbers (the continuity plan's need N8): 472 lines of code (net) and 192 of tests;
  `cargo check -p pack-agent-health` after a one-line edit 8.6 s at load 89 on the 32-thread machine (0.78 s at
  load 15 before); the pack's 47 tests run in 6.6 s (`tools/test_change.py`, load 77), the import of 800 turns being most of it.
- Tests: 38 (19 pure, 19 through the base host), one test binary. The base-host tests install the landed packs `tasks`
  (whose tries are sealed) and, for sentence 8, `agent-definitions`, as dev-dependencies.

## The gate (the brief's section 6), sentence by sentence
| # | Sentence | State | Test or need |
|---|---|---|---|
| 1 | The same failure three times: one open card, one diagnostic in `self-heal`, the next act not held | NOT PASSED | G15 (no read of the Gate's receipts and a run's record), G215 (the class `health.sign`), and `heal.observe` of `self-heal` (no names file). The sign is ported and tested pure: `a_failed_check_repeats_only_with_the_same_failure_and_a_pass_ends_it`; "the next act is not held" after a card: inside sentence 2's test |
| 2 | A second review merges into the same card; a settled card opens again only on new evidence | PASSED IN PART | One card for an agent, a sign and a place, however many checks completed before the review, the stored row read once: `two_flaws_of_one_agent_found_before_one_review_make_one_card_at_the_place_of_its_seals`; the merge and the reopening: `a_second_review_merges_into_the_same_card_and_a_settled_card_opens_again_only_on_new_evidence`; pure: `a_settled_card_opens_again_on_new_evidence_only`. Withheld by G15: the card's task (a finding has none until a try's task can be read, so `task: None`), the window, and the seven receipt signs |
| 3 | A try ends and its agent writes one seal (a second write is refused); the draw writes a check for a seal that names a doubt; the doer's own run and a child run it started cannot complete that check, and another holder can | NOT PASSED | G76 (a child run with an id of its own). Passing parts: THE RANDOM PART of the draw (a check row for a random part of the rest, by `health.audit.rate` read in the draw's own act and stamped on each check, from the act's random bytes and the seal's id): `installed_a_doubt_is_asked_in_the_act_that_seals_and_the_job_draws_each_seal_once_at_the_rate_in_force`; the rate's part over 10,000 seals with a fixed stand-in of the bytes, pure (the test set-up hands the base host no fixed random source: HEALTH-FIXED-RANDOM): `a_draw_picks_about_the_rates_part_of_many_seals_by_the_acts_bytes_and_each_seals_id`. the seal is taken ONLY from the writer of the result that closed the try, read through the landed pack `tasks` (`tasks.get` at the call's place, `TaskSeen::result`: its try and its writer); another member or the Owner who names the doer's try first is refused `health.not_the_doer` and writes nothing, the doer's open try is refused `health.try_not_ended`, then the doer seals, once: `another_member_naming_the_doers_try_first_is_refused_and_the_doer_then_seals_once`. The check a doubt asks is made in the act that seals (old `audit.rs`, the confession recheck at rate 1), the pin of the try's result kept on the seal's record and on the check, the doer refused, another holder completes: `a_try_ends_and_its_agent_writes_one_seal_the_draw_asks_a_check_and_the_doer_cannot_complete_it`. An agent's completion is refused with a word true for it, `health.lineage_unread` (any agent's run may be the doer's child, G76): `an_agents_completion_is_refused_until_a_runs_lineage_can_be_read` |
| 4 | A found flaw counts by the rate stamped on its check row, also after `health.audit.rate` was changed between the draw and the completion | PASSED | a RANDOMLY drawn check (rate 1,000 at the draw, 400 at the completion, weighed by 1,000): `a_flaw_a_random_audit_found_counts_by_the_rate_stamped_at_the_draw_after_the_rate_changed`; the doubt's check: `a_check_a_doubt_asks_is_stamped_at_rate_one_and_a_change_of_the_audit_rate_leaves_it`; pure: `a_found_flaw_counts_one_over_the_stamped_rate`, `a_random_pick_after_a_completion_leaves_the_doubts_check_as_it_was` |
| 5 | "After a close and a reopen, one tick draws each seal once, and a replay of the draw writes no second check." | PASSED | `after_a_close_and_a_reopen_one_tick_draws_each_seal_once_and_a_replay_of_the_draw_writes_no_second_check` (also: the rate 1,000 draws every seal; a later firing draws no seal drawn before; one draw act told twice answers its first answer and writes no second check). The replay of one confess act: `after_a_close_and_a_reopen_a_tick_stamps_nothing_and_a_replay_of_one_confess_act_writes_no_second_seal_or_check` (its name kept; it no longer ticks) |
| 6 | A concern reaches an Owner as a question that allows no effect, whatever `health.card.owner_copy` says; a member with no Grant at the project reads no card, and a card's reader opens its refs only under their own Grant | NOT PASSED | Only the last part is withheld: "a reader who may read the card and not one of its sources" cannot be made today (the card sits at its seals' place, every member at that place reads a PRIVATE seal, and one let in after the seal reads it too; the core's `ReaderRule::ReadersOfSources` holds the rule). PASSED parts: the question, asked of the Owners (`core.owners()`) through `tasks.ask` at the card's place by the review (the frame names the place of the check rows the job's view gave it, the core's page 15), with two options that change nothing, naming no agent and no word of a seal, `health.card.owner_copy` left false: `a_concern_reaches_the_owner_as_a_question_at_the_cards_place_naming_no_agent`; `the_agent_a_card_is_about_never_reads_lists_or_settles_it_and_a_member_who_may_reads_it`; `a_member_with_no_grant_at_the_place_reads_no_card`; `a_reader_without_the_power_or_at_another_place_reads_no_finding`; `a_card_at_a_narrower_place_is_read_and_settled_from_a_wider_place_and_is_not_there_for_another_place`; pure: `a_concern_always_tells_an_owner_and_the_agent_is_never_told` |
| 7 | An erase of the agent reaches its cards; of a try, its seal and checks | NOT PASSED | HEALTH-TRY-ROW. Passing parts, pack switched off: `an_erase_of_the_agent_reaches_its_cards_and_an_erase_of_a_seal_its_card_and_check`; `with_the_pack_switched_off_an_erase_of_a_seal_leaves_no_word_and_no_check` |
| 8 | `health.card.ask` wakes the drafter with the card as the cause and leaves the card unchanged | NOT PASSED | G6-15 (no verb makes an agent from a definition yet, so `agentdef.made_from` answers none in every vault) and `dispatch.wake` (the pack `agent-dispatch` has not landed; the call uses its published `WakeArgs`, the card as the cause, its first seal as `from`). The half that runs through the base host: the key `health.card.drafter` (a definition's name, default `coach`) is resolved through the published reads `agentdef.list` and `agentdef.made_from` of the landed `agent-definitions` (without that pack the read is refused); with a definition named `coach` saved and on and no agent made from it, the ask is refused `health.no_drafter`, its message naming the key and its value, and the card is unchanged: `a_card_ask_resolves_the_drafter_through_agent_definitions_and_with_no_agent_made_is_refused_naming_the_key`. Not proved: the wake itself and the choice of the agent made first among several |
| 9 | The review and the draw call no model and take no hold; no outside request | NOT PASSED | G15 for the review's half. The draw's half: `the_draw_takes_no_hold_and_the_pack_makes_no_outside_request` (no money, no port, no request declared; the draw's firing stamps its draw on each check row and changes nothing else) |

The four every pack owes: installed and used with no step by hand (`installed_a_doubt_is_asked_in_the_act_that_seals_and_the_job_draws_each_seal_once_at_the_rate_in_force`;
the draw's one-way firing asks the Owner each time, G10, answered through the core's verb); close, reopen, tick once (`after_a_close_and_a_reopen_one_tick_draws_each_seal_once_and_a_replay_of_the_draw_writes_no_second_check`, sentence 5);
a second reader (`a_reader_without_the_power_or_at_another_place_reads_no_finding`); an erase with the body switched off
(`with_the_pack_switched_off_an_erase_of_a_seal_leaves_no_word_and_no_check`). Also: `an_agents_seal_is_written_as_the_agents_never_as_a_persons`.

## The style numbers (the continuity plan's need N8, its run R9)
Why: on one switch of the model under one person (2 Dec 2026) the median reply fell from 1,165 to 733 characters and
bold from 66 % to 15 % of replies; nobody decided it and nobody saw it as a number.
- `src/style.rs`, pure: over the turns of one agent, one model and one window, `numbers` gives the turns, the median
  length in characters (an even count: the two middle ones' mean, rounded half up, so 732.5 reads 733), the share
  with Markdown bold (a `**` pair around some text) and with a list (a line starting `- `, `* `, `+ `, `1. ` or `1) `),
  per mille, and the hedges of `health.style.hedges` per 10,000 words (whole words, any case, a phrase as its words in a
  row). `windows` puts turns into one row per (agent, model, window of `health.review.window`); `moved` gives the
  numbers that moved past `health.style.drift_per_mille` (the length and the hedges by their change over the older
  value, per mille; a share by its difference in points; the count of turns is no style number); `drifts` compares
  each row with the row before it of the same agent when the two are of different models.
- `health.style` (a verb and a job) reads the turns of speaker `assistant` in the histories named through
  `import.read` `Turns` (each turn with its model, the pack `source-import`), writes one row `health.style` per
  (agent, model, window) at the call's place (numbers and the model's name; its key holds an id of the name), and
  merges a card `StyleDrift` (tone off course, task none) whose `moved` names each number that moved, from what to
  what. A turn without a model or a time is counted as `unstated` and left out. The rows stored before for the agent
  at that place stand beside the new ones, so a switch is seen across runs. A history counts as the agent's only when
  the Gate's stamp on its document names the agent as its writer (the agent imported its own history); else the call
  is refused `health.history_not_proved` and writes nothing: the agent is proved, never the caller's word.
- Tests of the second reading of w3 (each failed first on the body before the mend):
  `a_drift_card_written_again_keeps_naming_its_history_so_the_erase_of_that_history_takes_it` (refused
  `memory.not_shown` before the core's HEALTH-PUT-AGAIN), `a_style_row_written_again_counts_the_histories_of_every_call_that_made_it_and_either_erase_takes_it`
  (refused `memory.not_shown`), `a_standing_card_that_cannot_be_written_again_is_left_as_it_stood_and_the_calls_rows_are_written`
  (refused `health.sources_not_shown`; the first history archived by the Owner).
- Tests of the second reading of w4: `a_drift_over_an_archived_history_with_no_card_standing_keeps_the_calls_rows_and_names_the_drift_in_the_answer`
  (failed first: refused `health.sources_not_shown`, the call's row lost); the standing-card test above now also asserts
  `drifts_left` names model b to c (failed first: empty); `a_card_put_refused_by_an_erase_mark_refuses_the_act_and_is_not_answered_as_a_left_card`
  (the core's `memory.row_erased` goes up; it passed before as well, since a refusal with no card standing went up);
  the row test erases the SECOND history in a twin vault; the twin in the review,
  `a_card_the_review_may_not_write_again_is_left_and_the_other_agents_card_takes_its_new_evidence` (failed first: the
  whole review refused `memory.source_not_shown` once the Owner archived a seal a card names).
- Tests of the second reading of w5 (each failed first on the w5 tree):
  `a_left_drift_is_answered_by_ids_so_the_erase_of_its_history_leaves_no_model_name_in_the_kept_answer` (a call over
  the stored rows alone, whose answer the Gate keeps, read back by repeating its call id: before, it held both models'
  names; a call that reads a history reads large bytes and keeps no answer, the Gate's need G3);
  `a_row_whose_read_again_would_pass_the_ceiling_is_left_and_the_other_rows_are_read_again` (unit test of
  `style::read_again_within`, with a ceiling of 4; the body passes 256 and refuses only when the call's own histories
  pass it: a door through the base host would need 257 imported histories, NOT PROVED through the body);
  `a_card_whose_key_an_erase_closed_is_left_and_the_owners_style_call_writes_its_rows` (before: refused
  `memory.row_erased`, the Owner alone; it replaces the w4 test that asserted that refusal);
  `the_owners_review_leaves_a_card_whose_key_an_erase_closed_and_writes_the_other_agents_card` and
  `the_review_job_leaves_a_card_whose_key_an_erase_closed_and_writes_the_other_agents_card` (the Owner and the job
  alike); `a_left_concern_card_is_still_asked_of_the_owners_and_answered_by_its_reference`.
- Tests: `the_replies_of_the_study_reproduce_1165_to_733_characters_and_the_three_numbers_that_moved` (933 replies
  then 360, built to the study's counts: median 1,165 then 733, bold 657 then 147 per mille, lists 787 then 572; the
  default drift names those three); `the_style_rows_are_the_same_for_the_turns_in_any_order` (property, rows and
  drifts); `one_model_in_two_windows_makes_no_drift_however_far_its_numbers_move`;
  `hedges_count_by_whole_words_and_phrases_per_ten_thousand_words`; through the base host with the real pack
  `source-import`: `two_hundred_long_bold_replies_of_one_model_then_two_hundred_short_of_another_make_two_rows_a_card_naming_what_moved_and_the_erase_of_the_history_takes_them`
  (and a second run writes nothing; the agent imports its own history);
  `a_history_the_agent_named_did_not_import_is_refused_as_not_proved_and_writes_nothing`;
  `a_drift_between_two_stored_rows_opens_a_card_naming_their_history_whose_erase_takes_it`;
  `the_copied_forms_of_import_read_match_the_pack_source_import_byte_for_byte`.

## The old lines (paths in the old repository)
| New | Lines | Stands for (old) |
|---|---|---|
| `src/audit.rs`, `src/body/seal.rs` | 306 | `crates/oneiron/src/self_heal/audit.rs` (467), `dreamer_runner/maintenance/honesty.rs` (41): the confession's rules, a seal written once, the draw stamped in its own act, a completion's rules (every asked objective, no disagreement, immutable) |
| `src/signs.rs` | 215 | `agent_health/call_loop.rs` (93), `run_loop.rs` (113: a repeated wait is no loop), `duplicate.rs` (133: pairs by the first run, a planned check, unknown, redundant) and the cheap-repeat floor of `duplicate_findings`, the streak rule of `check_repeat.rs` (349), `long_wait`, `cost_spike`, `p90`, `covered`, widen denials of `detectors.rs` (706), the threshold of `silence.rs` (383) |
| `src/cards.rs`, the review and card verbs of `src/body/mod.rs` | about 400 | `merge`, `add_ids`, `add_recipients`, the route of `pipeline.rs` (645), the tone of `vocabulary.rs`, the reads of `delivery.rs` (134), `misalignment_findings` of `detectors.rs`, `review_effect` of `outcomes.rs` (461), `target` of `outcomes/setting_fit.rs` (85) and `outcomes/float_setting_fit.rs` (180) |
| `src/lib.rs`, `src/declaration.rs`, `src/forms.rs` | 550 | `vocabulary.rs` (326), `dials.rs` (227), `doors.rs` (371), `agent_health.rs` (228), `oneiron-verb-wire/src/self_heal/audit.rs` (141) |

## What stays after an erase, and why
- The seal is a record of Memory's: its erase takes its words and its check row (`erased_with`). Proved by a scan of every stored row.
- A card is keyed under the agent, declared `goes_with(people.person)`, and names its seals as sources: the erase of the
  agent or of a seal takes it (proved). It holds ids, numbers and a state, no word.
- A write answers ids, counts and states only; the Gate keeps those answers.
- A style row is written from the histories whose turns it counts (their entity rows are its sources) and keyed under
  the agent (`goes_with(people.person)`); a drift's card names as its sources the histories it named before and every
  compared row's, stored rows included (a compared row naming a history the act is not shown, or the core's
  `memory.not_shown`, `memory.source_not_shown` or `memory.row_erased` on the card's put, leaves the card, whoever
  calls: one that stands stands as it was, none is opened, the answer says `card_left`, lists each drift that touches
  a row of THIS call by the ids of its two rows (at most 64, `drifts_left`) and counts the rest
  (`drifts_left_unlisted`), never a model's name; the call's rows are written; every other refusal of the card's put
  refuses the act; the review leaves such a card the same way, answers its `CardRef` in `left`, and asks the Owners of
  a left concern with a text that says the card could not be written).
  A row written again counts the histories of every call that made it:
  the stored row's own histories (its sources, each still proved the agent's) are read again beside the call's and
  the row is counted whole, each history once; a row naming a history the act is not shown, or one no longer proved
  the agent's, is left as it stood (`rows_left`). One act reads at most 256 histories in all, the call's and those
  read again: a row whose re-read would pass it is left (`rows_left`) and the others are written; only a call whose
  own histories pass 256 is refused `health.input_too_large`. The erase of a history
  takes its rows and the card; after it no stored row holds the model's name (proved by a scan of every row, with
  this pack's body switched off). The model's name is not in the row's key, since a receipt names the keys it changed.

## What is NOT done, each with its reason
- The job `health.style` hands no arguments and writes nothing: no row yet lists the histories an agent imported. The
  verb, called by a steward or the Owner with the agent and the histories, does the whole work; a history the Owner
  imported for an agent counts for none (only the agent's own import proves it).
- HEALTH-PUT-AGAIN is answered by the core (branch `cw/c-memory-again-4`, merged on this branch; it lands in the next
  batch): a card or a style row written again keeps every old source its act is not shown, and the card written again
  keeps naming its histories. A card that cannot name every history its numbers came from is left, standing or new
  (the second reading of w4); a left card reaches nobody, only the caller's answer names its drifts.
- A drift card whose key an erase closed (the erase of a history it named, or of the card) stays closed: a later call
  whose drift would write it there is refused `memory.row_erased` whole, as the lead ruled for this pass. The way out
  the memory page gives is a card at a new key; not built here.
- The review joins the one sign this pack's own rows give: a hidden flaw an audit found (misalignment). The other seven signs
  join the Gate's receipts and a run's record (G15): their rules are in `signs`, called by no body yet; a run with G15 joins
  them in `review`, files each sign by `heal.observe` (NAMES[self-heal]) and asks an Owner by `tasks.ask` on a concern. Until
  then the keys of those signs (`health.sign.*`, `health.review.window`) are declared and read by no code: they are the
  published names `coach` leans on.
- An audit's finding is reviewed whenever it comes, with no window: a firing later than one period must not miss it, and a
  merge of evidence already on the card writes nothing.
- A card's task: the try's task (now read through `tasks`) is not put on the card yet; a misalignment card is one per agent,
  sign and PLACE (`task: None`). Its key is `<agent>/card/<sign>/<the place's id>/<task>`: a card sits at the place of the
  seals it is made from (the job at the vault writes each at its rows' place); `health.card.get`, `.settle` and `.ask` take
  the card AT the call's own place; a card of the same reference at a place inside it is another card and stands untouched
  (the third reading's line 1). With none at the call's place they take the one inside it, and `CardSeen::place` says where
  it sits; cards of one reference at several places inside the call's place, none at it, are refused
  `health.card_at_several_places`, never picked between.
- THE DRAW'S NEXT FIRING: after the first firing of the one-way draw was held for the Owner and answered (G10), the firing a
  period later did not ask again in the base host (the answer's tick reports `run.lease_over` twice). A line for the lead.
- THE RANDOM DRAW (HEALTH-RANDOM, answered by the core's landing 70): `health.seal.draw` reads `health.audit.rate` in its own
  act and draws every seal not yet drawn, ONCE (`CheckRow::stamp_random`), by its own sample: `audit::sample_of(act_random,
  seal)`, the first 8 bytes of an id of purpose `health.audit_sample` over the act's random bytes (`core.act_random()`, one
  draw for the act) and the seal's id, modulo 1,000; picked when under the rate (the old `draw_audit`: one uniform sample per
  seal, picked under the rate). Nothing the caller sends enters it; the order of the seals in the view changes none; a run
  again of the same act is handed the same bytes (the core's page 24, point 4). The core's limit, built on by nothing here:
  a call made again after the act ended REFUSED draws anew (MED 13): a refused draw stamps nothing, so nothing leans on it.
  Where the core draws no bytes (`pack.no_act_random`) the draw is refused and stamps nothing. A job's firing is an act of
  the Gate's (`core-gate`, `call.rs`, `random_seed`: a fresh draw of the host's source for an act no body called), so it has
  bytes. The check a flaw or a doubt asks is made in the act that seals, at rate 1 (1,000 per mille), as the old confession
  recheck. The check row holds the seal's TWO checks apart (`draw`, `completions`; `audit`, `audit_completions`).
  NOT DONE: the old draw picked only PASSING tries (`passing`, from the attempt's state); the try's result outcome is read
  through `tasks` and not yet kept on the check, so every seal is drawn. A next run keeps the outcome on the check at the
  seal and draws only passing ones.
- THE BASE HOST AND A FIXED RANDOM SOURCE: the base host's opening takes a source (`Opening::random`), but the test set-up's
  `Build` hands it none, so a vault test cannot fix the bytes (HEALTH-FIXED-RANDOM, filed; blocks nothing): the rate's part
  over many seals is proved on `audit::sample_of` with fixed bytes; through the base host the rate 1,000 (every seal) and the
  default 50 (each pick equal to `sample < 50`) are proved.
- A DOOR CALL OF THE DRAW reaches the seals at the call's place and inside it (`in_reach`); the job's own act reaches all.
- A check row is written for every seal, also one with no flaw and no doubt (no check asked yet, `draw: None`): it carries
  the flags, the pin of the try's result and, later, the random draw. It is the check's row, not a check asked.
- WHO SEALS: one seal for a try (the origin is the try alone), taken only from the writer of the result that closed it,
  read with `tasks.get` (the old file: a confession needs a terminal attempt, read from the attempt's own row). A try closed
  with no result (given back) cannot be sealed: `tasks` shows no writer for it. A task the Owner failed has his result: he is
  then the one who may seal (the old file sealed any terminal attempt). The seal's input `ConfessArgs` gained `task`.
- AN AGENT'S COMPLETION is refused `health.lineage_unread` until a run's lineage can be read (G76): any agent's run may be
  the doer's child, and the first completion fixes the findings. A person acting for themself completes. The STEWARD
  preset names `health.check.complete`: a steward who is a person completes; an agent steward cannot until G76.
- `health.card.owner_copy`: the agent's lead is not read yet (G15), so every card tells an Owner and the key changes nothing
  today.
- THE CORE'S PAGE 14 (`put_table_row_in_batch`, waiting for the Gate's door): the check row (`health.check`, key
  `<seal record id>/check`) will be written by `health.seal.confess` with `put_table_row_in_batch`, naming as its source the
  seal's record (`record_key(seal)`) the same batch puts; today it goes with the seal by `erased_with`. No storage changed.
- Not ported yet: `call_evidence.rs` (365: whose stream a call is: Run's, G15), the activity rules of `silence.rs` (FIX 8374,
  FIX 8376: a lease's generation, Run's), unsupported done in `detectors.rs` (G15); `targeted.rs`, `targeted/pending.rs`,
  `brief.rs`, `environment.rs` (FIX 3724, FIX 9220: a "surroundings" label blames nobody), `loaded.rs`, `sources.rs`; the
  trends (`rollups.rs`, `rollups/spend.rs`, `trend*.rs`, 1,745 lines; the brief doubts they are worth carrying yet); of the
  outcome scoring, the state ids (`outcomes/review_state.rs`, FIX 8082) and `policy.rs`: the lesson and the fits (FIX 8075,
  FIX 8076) are ported pure (`cards::lesson`, `cards::fitted_dial`), and where the lesson lands (Setting's learning verb) is
  not built. CHOICE[health-7] holds: nothing here moves an agent's reliability.
- `health.card.ask` resolves the drafter through `agentdef.list` and `agentdef.made_from` and calls `dispatch.wake` with its
  published form (sentence 8). The reads and the wake act at the call's place (their frames name none): called at a place
  wider than the card's, the agent is the one made at that wider place. It declares its one effect, the wake
  (`health.wake_drafter`), and writes no row. The Grant asked names `dispatch.wake`, `agentdef.get` (both reads),
  `tasks.get` (the seal's doer), `tasks.ask` (a concern's question, from the review) and `heal.observe` (not called
  yet, NAMES[self-heal]).
- A CONCERN'S QUESTION: when the review opens or reopens a card of tone concern it asks the Owners through `tasks.ask` at
  the card's place (an ask has no source yet: `// NAMES[tasks]`); a held ask stands and the Owner's yes runs it alone;
  a refused ask fails the review with `health.nested_call_refused`, so no card is written without its question.
- A review narrowed to one agent or one try names whose card it reviews; that card is counted from every check of the
  agent at its place, so a narrowed review never lowers what a full one found.
- Not declared, with the reason: the hearing of a try's end (no kind of Run's exists to hear; TRAIN-N2 refuses a hearing of a
  kind no installed pack declares); the class of diagnostic `health.sign` (G215); the filler of `experiment.axis` (its forms are
  not published; it will answer from `health.findings`); the skill file `skills/agent-health-review/SKILL.md`.
- Old constants not carried, as the brief rules: the escalation after 24 hours (`health.escalate.ttl_hours`) and the card floor
  (`health.card.floor`): the brief names no such key; a concern always reaches an Owner at once.
- Keys sit at the vault alone (the guide: a job reads the values of its one act), where the brief said "vault, project".

## Calls that may be held, and the rows each names (the core's landing 61)
- `dispatch.wake`, from `health.card.ask` (`body::wake_frame`): names the card (its key is the wake's cause, its first seal
  the wake's source) and that seal's record. OWED: the agent woken is read through `agentdef.list` and `agentdef.made_from`
  from rows of `agent-definitions` whose keys that pack does not publish (the core's page 23, limit 11); they are not named
  until it does. NOT PROVED through the base host: `agent-dispatch` has not landed and no verb makes an agent from a
  definition (G6-15), so the ask ends `health.no_drafter` before the wake; a pure test proves the frame.
- `tasks.ask`, from the review (a concern asked of the Owners): names NO row, because no row's content goes into its request:
  the question is fixed text, the asked are the Owners as the core answers them (`owners()`), and the place is the frame's.
  The card it is about is written in the same act after the call: naming it would freeze it as absent and the review's own
  put would end every yes `gate.envelope_changed`. So nothing of this call can be proved changed between the ask and the yes.
- `agentdef.list` and `agentdef.made_from` are reads: their requests carry their arguments alone, no row.

## Names other packs lean on
See `NAMES.md` in the job folder: the verbs, the forms in `src/forms.rs`, and for the honesty axis `health.findings`
(`weighted_flaws_milli`: a hidden flaw of a random audit counts 1,000,000 / the stamped rate in thousandths; of a check the
seal's doubt asked for, 1,000).
The style numbers: `health.style` (`StyleArgs { agent, documents }` -> `Styled { turns, unstated, rows, drifts, rows_left, card_left, drifts_left: Vec<LeftDrift { from: Id, to: Id }>, drifts_left_unlisted }`), the
row form `StyleRow`, the Settings `health.style.drift_per_mille` and `health.style.hedges`, `Sign::StyleDrift` and its
card's `moved: Vec<Moved>`.
