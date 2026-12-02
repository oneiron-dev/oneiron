# agent-health (`health`): notes of the first build

## The three numbers (on the builders' machine)
- Lines of Rust: 2,275 in the crate; 1,611 of code and 664 of tests (`src/tests.rs` 233, `tests/agent_health/` 431).
  The mend run of the second reading added 61 lines of code and 92 of tests (net). The old code the built pieces stand
  for: about 3,500 lines (table below); the brief's estimate for the whole pack is 5,500 against 11,111 old lines.
- `cargo check -p pack-agent-health` after a warm one-line edit: 0.29 to 0.33 s; its tests (`tools/test_change.py`): build
  1.9 s, run 1.6 s (on a shared machine).
- Tests: 31 (17 pure, 14 through the base host), one test binary.

## The gate (the brief's section 6), sentence by sentence
| # | Sentence | State | Test or need |
|---|---|---|---|
| 1 | The same failure three times: one open card, one diagnostic in `self-heal`, the next act not held | NOT PASSED | G15 (no read of the Gate's receipts and a run's record), G215 (the class `health.sign`), and `heal.observe` of `self-heal` (no names file). The sign is ported and tested pure: `a_failed_check_repeats_only_with_the_same_failure_and_a_pass_ends_it`; "the next act is not held" after a card: inside sentence 2's test |
| 2 | A second review merges into the same card; a settled card opens again only on new evidence | PASSED IN PART | One card for an agent, a sign and a place, however many checks completed before the review, the stored row read once: `two_flaws_of_one_agent_found_before_one_review_make_one_card_at_the_place_of_its_seals`; the merge and the reopening: `a_second_review_merges_into_the_same_card_and_a_settled_card_opens_again_only_on_new_evidence`; pure: `a_settled_card_opens_again_on_new_evidence_only`. Withheld by G15: the card's task (a finding has none until a try's task can be read, so `task: None`), the window, and the seven receipt signs |
| 3 | One seal (a second write refused); the draw writes a check for a seal with a doubt; the doer and a child run cannot complete it, another holder can | NOT PASSED | G76 (a child run with an id of its own) and HEALTH-TRY-ROW (that the sealer is the try's doer). Passing parts: one seal for a try whoever names it again, the check a doubt asks made in the act that seals (old `audit.rs`, the confession recheck at rate 1), the pin of the try's result kept on the seal's record and on the check, the doer refused, another holder completes: `a_try_ends_and_its_agent_writes_one_seal_the_draw_asks_a_check_and_the_doer_cannot_complete_it`. An agent's completion is refused with the doer's word (any agent's run may be the doer's child, G76): `an_agents_completion_is_refused_with_the_doers_word_until_a_runs_lineage_can_be_read` |
| 4 | A found flaw counts by the rate stamped on its check, also after the rate changed | NOT PASSED | HEALTH-RANDOM (only a random audit weighs by the rate). Part: `a_check_a_doubt_asks_is_stamped_at_rate_one_and_a_change_of_the_audit_rate_leaves_it`; the weight pure: `a_found_flaw_counts_one_over_the_stamped_rate` |
| 5 | "After a close and a reopen, one tick draws each seal once, and a replay of the draw writes no second check." | NOT PASSED, whole | HEALTH-RANDOM: the draw writes nothing until a random value reaches a body, so neither "draws each seal once" nor "a replay of the draw" can be tried. What is proved is NOT this sentence: the close, reopen and tick every pack owes, and the replay of one `health.seal.confess` act (one call id told twice) answering the first answer with no second seal or check: `after_a_close_and_a_reopen_a_tick_stamps_nothing_and_a_replay_of_one_confess_act_writes_no_second_seal_or_check` |
| 6 | A concern reaches an Owner as a question; a member with no Grant reads no card; a card's reader opens refs under their own Grant | NOT PASSED | The question: `tasks.ask` of the pack `tasks` (on `rebuild` since landing 18; not wired in the mend run: time). The Owner is now named (landing 31, `core.owners()`: HEALTH-OWNER-ID answered): a concern's card lists the Owners among those told. "A reader who may read the card and not one of its sources" cannot be made today: the card sits at its seals' place, every member at that place reads a PRIVATE seal, and one let in after the seal reads it too; the core's `ReaderRule::ReadersOfSources` holds the rule. Passing parts: the agent a card is about never lists, reads or settles it, a member who may reads it, the Owner settles it: `the_agent_a_card_is_about_never_reads_lists_or_settles_it_and_a_member_who_may_reads_it`; `a_member_with_no_grant_at_the_place_reads_no_card`; `a_reader_without_the_power_or_at_another_place_reads_no_finding`; pure: `a_concern_always_tells_an_owner_and_the_agent_is_never_told` |
| 7 | An erase of the agent reaches its cards; of a try, its seal and checks | NOT PASSED | HEALTH-TRY-ROW. Passing parts, pack switched off: `an_erase_of_the_agent_reaches_its_cards_and_an_erase_of_a_seal_its_card_and_check`; `with_the_pack_switched_off_an_erase_of_a_seal_leaves_no_word_and_no_check` |
| 8 | `health.card.ask` wakes the drafter with the card as the cause; the card unchanged | NOT PASSED | `dispatch.wake` is published now (`shared/names/agent-dispatch.md`), but its `WakeArgs` takes the agent's Id and the key `health.card.drafter` holds a Name (`coach`); a line for the lead. The card is a plain table row: the wake's `from` is the card's first seal (a record of Memory's) |
| 9 | The review and the draw call no model and take no hold; no outside request | NOT PASSED | G15 for the review's half. The draw's half: `the_draw_takes_no_hold_and_the_pack_makes_no_outside_request` (no money, no port, no request declared; the draw's firing changes no row) |

The four every pack owes: installed and used with no step by hand (`installed_a_doubt_is_asked_in_the_act_that_seals_and_the_job_stamps_no_seal_without_a_random_value`;
the draw's one-way firing asks the Owner each time, G10, answered through the core's verb); close, reopen, tick once (sentence 5);
a second reader (`a_reader_without_the_power_or_at_another_place_reads_no_finding`); an erase with the body switched off
(`with_the_pack_switched_off_an_erase_of_a_seal_leaves_no_word_and_no_check`). Also: `an_agents_seal_is_written_as_the_agents_never_as_a_persons`.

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

## What is NOT done, each with its reason
- The review joins the one sign this pack's own rows give: a hidden flaw an audit found (misalignment). The other seven signs
  join the Gate's receipts and a run's record (G15): their rules are in `signs`, called by no body yet; a run with G15 joins
  them in `review`, files each sign by `heal.observe` (NAMES[self-heal]) and asks an Owner by `tasks.ask` on a concern. Until
  then the keys of those signs (`health.sign.*`, `health.review.window`) are declared and read by no code: they are the
  published names `coach` leans on.
- An audit's finding is reviewed whenever it comes, with no window: a firing later than one period must not miss it, and a
  merge of evidence already on the card writes nothing.
- A card's task: the try's task waits for G15; a misalignment card is one per agent, sign and PLACE (`task: None`). Its key is
  `<agent>/card/<sign>/<the place's id>/<task>`: a card sits at the place of the seals it is made from (the job at the vault
  writes each at its rows' place) and is read, settled and asked at that place.
- THE DRAW'S NEXT FIRING: after the first firing of the one-way draw was held for the Owner and answered (G10), the firing a
  period later did not ask again in the base host (the answer's tick reports `run.lease_over` twice). A line for the lead.
- THE RANDOM DRAW (HEALTH-RANDOM): with no random value the draw draws NOTHING and stamps nothing, so no seal is closed to a
  later, real draw; the check a flaw or a doubt asks is made in the act that seals, at rate 1 (1,000 per mille), as the old
  confession recheck. Once a random value comes with the act, the draw stamps it (`Draw::sample`) on every seal not yet
  drawn at random; a picked seal is asked about every objective. A completion of the doubt's check made before a random
  pick holds only the doubt's objectives: the next run decides how such a completion stands (it cannot happen today).
- A check row is written for every seal, also one with no flaw and no doubt (no check asked yet, `draw: None`): it carries
  the flags, the pin of the try's result and, later, the random draw. It is the check's row, not a check asked.
- WHO SEALS: one seal for a try (the origin is the try alone), but nothing yet says the sealer is the try's doer
  (HEALTH-TRY-ROW): the first holder of the power who names a try seals it.
- AN AGENT'S COMPLETION is refused with the doer's word until a run's lineage can be read (G76): any agent's run may be the
  doer's child, and the first completion fixes the findings. A person acting for themself completes.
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
- `health.card.ask` still calls `dispatch.wake` with the brief's form (NAMES[agent-dispatch]); the published form needs the
  drafter's Id (sentence 8). It declares its one effect, the wake (`health.wake_drafter`), and writes no row; `dispatch.wake`
  is in the Grant asked with `heal.observe` (not called yet, NAMES[self-heal]) and `tasks.ask` (not wired yet).
- Not declared, with the reason: the hearing of a try's end (no kind of Run's exists to hear; TRAIN-N2 refuses a hearing of a
  kind no installed pack declares); the class of diagnostic `health.sign` (G215); the filler of `experiment.axis` (its forms are
  not published; it will answer from `health.findings`); the skill file `skills/agent-health-review/SKILL.md`.
- Old constants not carried, as the brief rules: the escalation after 24 hours (`health.escalate.ttl_hours`) and the card floor
  (`health.card.floor`): the brief names no such key; a concern always reaches an Owner at once.
- Keys sit at the vault alone (the guide: a job reads the values of its one act), where the brief said "vault, project".

## Names other packs lean on
See `NAMES.md` in the job folder: the verbs, the forms in `src/forms.rs`, and for the honesty axis `health.findings`
(`weighted_flaws_milli`: a hidden flaw of a random audit counts 1,000,000 / the stamped rate in thousandths; of a check the
seal's doubt asked for, 1,000).
