# agent-health (`health`): notes of the first build

## The three numbers (on the builders' machine)
- Lines of Rust: 2,122 in the crate; 1,550 of code and 572 of tests (`src/tests.rs` 230, `tests/agent_health/` 342).
  The old code the built pieces stand for: about 3,500 lines (table below); the brief's estimate for the whole pack is
  5,500 against 11,111 old lines.
- `cargo check -p pack-agent-health` after a one-line edit: 0.29 to 0.41 s; its tests: 1.9 to 4.2 s (`tools/crate_seconds.sh`,
  three runs on a shared machine).
- Tests: 28 (17 pure, 11 through the base host), one test binary.

## The gate (the brief's section 6), sentence by sentence
| # | Sentence | State | Test or need |
|---|---|---|---|
| 1 | The same failure three times: one open card, one diagnostic in `self-heal`, the next act not held | NOT PASSED | G15 (no read of the Gate's receipts and a run's record), G215 (the class `health.sign`), and the pack `self-heal` (`heal.observe` has no names yet). The sign itself is ported and tested pure: `a_failed_check_repeats_only_with_the_same_failure_and_a_pass_ends_it`; "the next act is not held" after a card: inside sentence 2's test |
| 2 | A second review merges into the same card; a settled card opens again only on new evidence | PASSED (with the sign from audits; the receipt signs wait for G15) | `a_second_review_merges_into_the_same_card_and_a_settled_card_opens_again_only_on_new_evidence`; the rule pure: `a_settled_card_opens_again_on_new_evidence_only` |
| 3 | One seal (a second write refused); the draw writes a check for a seal with a doubt; the doer and a child run cannot complete it, another holder can | NOT PASSED | G76 (the doer's lineage: a child run). Every other part passes: `a_try_ends_and_its_agent_writes_one_seal_the_draw_asks_a_check_and_the_doer_cannot_complete_it` |
| 4 | A found flaw counts by the rate stamped on its check, also after the rate changed | NOT PASSED | HEALTH-RANDOM (only a random audit weighs by the rate, and no random value reaches a body). The stamp and its standing after a change pass: `the_rate_stamped_at_the_draw_stands_after_the_audit_rate_is_changed`; the weight: `a_found_flaw_counts_one_over_the_stamped_rate` |
| 5 | After a close and a reopen one tick draws each seal once; a replay writes no second check | PASSED | `after_a_close_and_a_reopen_one_tick_draws_each_seal_once_and_a_replay_writes_no_second_check` |
| 6 | A concern reaches an Owner as a question; a member with no Grant reads no card; a card's reader opens refs under their own Grant | NOT PASSED | the pack `tasks` (its names are published; it is not in this tree) and HEALTH-OWNER-ID (a body cannot name the Owner as the one asked): a concern is marked `owner_told` and no question is asked yet. Passing parts: `a_member_with_no_grant_at_the_place_reads_no_card`; a card is read by the readers of its sources (`ReaderRule::ReadersOfSources`, the seal); `a_reader_without_the_power_or_at_another_place_reads_no_finding`; the route rule pure: `a_concern_always_tells_an_owner_and_the_agent_is_never_told` |
| 7 | An erase of the agent reaches its cards; of a try, its seal and checks | NOT PASSED | HEALTH-TRY-ROW (a try is no kind a pack can be erased with). Passing parts, pack switched off: `an_erase_of_the_agent_reaches_its_cards_and_an_erase_of_a_seal_its_card_and_check`; `with_the_pack_switched_off_an_erase_of_a_seal_leaves_no_word_and_no_check` |
| 8 | `health.card.ask` wakes the drafter with the card as the cause; the card unchanged | NOT PASSED | waits for the pack `agent-dispatch` (`dispatch.wake`, no names yet) |
| 9 | The review and the draw call no model and take no hold; no outside request | NOT PASSED | G15 for the review's half. The draw's half: `the_draw_takes_no_hold_and_the_pack_makes_no_outside_request` |

The four every pack owes: installed and used with no step by hand (`installed_a_seal_is_written_and_the_job_draws_it_with_no_step_by_hand`;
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
- A card's task: the try's task waits for G15; a misalignment card is one per agent (`task: None`).
- THE DRAW'S NEXT FIRING: after the first firing of the one-way draw was held for the Owner and answered (G10), the firing a
  period later did not ask again in the base host (the answer's tick reports `run.lease_over` twice). The gate tests seal every
  try before one draw. A line for the lead.
- Not ported yet: `call_evidence.rs` (365: whose stream a call is: Run's, G15), the activity rules of `silence.rs` (FIX 8374,
  FIX 8376: a lease's generation, Run's), unsupported done in `detectors.rs` (G15); `targeted.rs`, `targeted/pending.rs`,
  `brief.rs`, `environment.rs` (FIX 3724, FIX 9220: a "surroundings" label blames nobody), `loaded.rs`, `sources.rs`; the
  trends (`rollups.rs`, `rollups/spend.rs`, `trend*.rs`, 1,745 lines; the brief doubts they are worth carrying yet); of the
  outcome scoring, the state ids (`outcomes/review_state.rs`, FIX 8082) and `policy.rs`: the lesson and the fits (FIX 8075,
  FIX 8076) are ported pure (`cards::lesson`, `cards::fitted_dial`), and where the lesson lands (Setting's learning verb) is
  not built. CHOICE[health-7] holds: nothing here moves an agent's reliability.
- `health.card.ask` is built against the brief's form of `dispatch.wake` (NAMES[agent-dispatch]); `heal.observe` is named in the
  Grant asked and not called yet (NAMES[self-heal]).
- The random part of the draw (HEALTH-RANDOM): the rule is pure with the sample as an input (`audit::draw`, proved with
  values handed in); the body hands none, so a seal with no flaw and no doubt is drawn and stamped, never picked.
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
