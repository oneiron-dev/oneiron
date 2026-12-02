# The model routing pack: notes of the first build and of its three mend runs

## The three numbers (measured on the builders' machine, under load 24 to 41 on 30 threads, at the third mend run's tip)
- Lines of Rust: 5,831 (2,380 of them tests, by `tools/check_budget.py`). The third mend run added 341 lines of code
  and took out 77, and added 343 lines of tests and took out 77, over 14 files. The
  old code this pack stands for is 51,413 lines, of which 13,423 are dropped and 18,930 belong to two other packs.
- `cargo check -p pack-model-routing` after a one-line edit: about 6 s under load 40 (0.74 s at the second run's tip,
  under less load); the test build after an edit of the body: about 10 s.
- `cargo test -p pack-model-routing`: 122 tests (85 of the crate, 37 through the base host in one binary); the door
  tests run in 4 to 11 s under load. `tools/test_change.py`: see the hand-in.

## How this branch was built
The spine (the declaration, the forms, the body, the tests through the base host) and the nine pure modules
(`cooldown`, `call_deadline`, `cache_warmth`, `model_pack`, `quote`, `token_ratio`, `cache_usage`, `role_binding`,
`model_facts`) were built side by side: the spine committed the modules' types and signatures, two other builders
ported the bodies from the old files with their properties, and their two branches were merged here. Every test
named below passes at the merged tip.

## The gate, sentence by sentence
| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | a member's generate past a rate limit; the second offer serves | PART, G114 (its rest). PASSED: the walk, the answer (it names the offer served, the model and the one passed over) and the walk's real receipt, which ends in `model.served`. NOT PASSED: "the receipt names the offer served and the one passed over". The test reads the stored receipts: each attempt has a receipt of its own under the walk's, and none names an offer (a receipt carries a word and no record of a pack's) | `gate::a_member_calls_generate_for_a_role_bound_to_two_offers_...` |
| 2 | a cooldown row; close, reopen; the next call skips; tried again past the reset; the here report ran | PART. PASSED on one machine, and the test now proves the RESET: the stored row rests until the whole second the provider named (one hour), a call after the default first rest (600 s) and before that reset is still skipped with that same moment, one a second past it is tried, and the report's job is counted by the applied receipts of the pack's own act (one in one day, no ask). "On every machine": NOT PASSED, MR-1 (filed): a rest is one row for a place, not for a machine | `gate::after_that_call_a_cooldown_row_exists_...` |
| 3 | local-only world: the first offer refused before a byte leaves, the second serves | NOT PASSED, G35. NO TEST: the Gate binds no route, and a test whose filler answers `route_refused` by its own script proves nothing of a route (the test of the walk's end after refused routes is a rule of the old walk, not this sentence). When the Gate admits routes: assert no intent names the first host, no request at its filler, and the second serves | none |
| 4 | an agent's own list narrows its attempts; `model.offers` shows it why and no other agent's list | PART. Proved for the Owner as the person with the list. For a person who is not the Owner it cannot be set up through the door: the Owner's `setting.set` of another person's slot is refused (`gate.outside_the_place`, the slot must be the act's own) and a member holds no power `setting.set` (`grant.missing_power`); both were tried | `gate::an_agent_whose_own_list_holds_one_model_...`, `gate::an_attempt_at_an_offer_outside_the_callers_binding_...` |
| 5 | the paid attempt holds the quote before the request; a line at its cap refuses; unpaid; paid by use refused on the free verb | NOT PASSED, MW-1 (with MR-5, MR-6): THE PAID PATH IS CLOSED. `model.attempt.paid` and its unkept twin refuse with `model.paid_not_carried` before anything is sent; the Gate gives the refused act's hold back (held and spent stay 0 on the line); a walk passes an offer paid by use over and `model.offers` says why. PASSED of the sentence: an offer paid by use is refused on `model.attempt.free` | `gate::model_attempt_paid_and_its_unkept_twin_refuse_with_model_paid_not_carried_...`, `gate::an_offer_paid_by_use_is_refused_on_model_attempt_free_and_no_request_leaves` |
| 6 | `invalid_request` ends; `auth` and `empty` hand on; `cut_after_send` on the paid verb is not confirmed, nothing again | PART. PASSED for the three classes and for `cut_after_send` on offers that are not paid by use. ALSO NOT KNOWN, with nothing sent to a next offer: an answer over the bound, a terminal marked incomplete, and EVERY refusal of a filler's act but a word of the Gate from before the filler's entry, listed by name (`forms::FILL_REFUSED_BEFORE_ITS_ENTRY`, `FILL_ROUTE_REFUSED_BEFORE_ITS_ENTRY`): a filler's own word through the door, `secret.answer_withheld` and the rest by the rule's unit test. LIMIT, need MR-7: a word alone cannot tell a refusal at the door from the same word handed up by a filler's body. The paid verb: NOT PASSED, MW-1 | `gate::invalid_request_ends_the_call_...`, `gate::a_fillers_refusal_with_a_word_of_its_own_ends_the_call_as_not_confirmed_...`, `gate::an_answer_whose_terminal_is_marked_incomplete_...`, `gate::a_served_answer_over_the_bound_...`, `tests::only_a_refusal_of_the_gate_from_before_the_fillers_entry_hands_on_...` |
| 7 | a reply that does not fit its schema is asked again at most `model.schema.attempts` times, never at a third party | PART. THE RE-ASK HALF IS NOT PASSED, G35 (the lead's ruling, tightened): a provider's row with no host is no proof of where a fill goes, so until the Gate attests a route NO offer is asked again and NO parameter kept for an own server reaches a filler. PASSED through the door: one request and `model.schema_not_met` whatever the row says of itself, the kept parameter stripped; "never at a third party" holds for every offer. The rule of the re-ask stays as pure code, named for what it proves (`schema_fit::asks_again`: only over an attested route that is no third party's, at most the key's count). THE FIT IS FULL: `type`, `enum`, `required`, `properties`, `additionalProperties`, `items` at every depth; a schema with another keyword, or nested deeper than 64, is refused before any request; a nested misfit through the door is refused. The key at 0: a call with a schema is asked of no offer | `gate::while_no_route_is_attested_a_reply_that_does_not_fit_its_schema_is_not_asked_again_...`, `tests::a_reply_that_does_not_fit_is_asked_again_only_over_a_route_attested_...`, `tests::a_reply_is_held_to_its_schema_at_every_depth_...` |
| 8 | no part of a request or an answer in a row of this pack; the call off the record leaves no kept answer | PART, G115. PASSED: no row of this pack holds a word of the request or the answer, before and after the erase of the offer's row (a scan of every stored row). PASSED, FAIL CLOSED: the verbs off the record hand a request only to a filler that said in `describe` that the Gate keeps no answer of its entry (`SlotDescribed::serve_keeps_no_answer`, as its last report here has it); a filler whose normal answer IS kept is not called (`Unable::AnswerKept`, `model.answer_kept`), and the call off the record leaves the answer's words in no row at all. LIMIT: the filler's word is its own, read at its last report. THE ERASE HALF IS NOT PASSED, G115, and stays what it is: the kept twin's words are in the Gate's kept answers, bound to no row the call was served from, and the erase of the offer's row leaves them | `gate::no_row_of_this_pack_holds_a_part_of_the_request_or_of_the_answer_...`, `gate::a_call_off_the_record_is_not_handed_to_a_filler_whose_answer_is_kept_...` |
| 9 | no key byte in a row, receipt, intent or answer after a served paid call | NOT PASSED, G103 and MW-1: it needs a filler that sends a paid request with a kept login. This pack's rows hold the ids of a login and never a value; no test proves the sentence | none |

What every pack owes: `owed::installed_with_the_cores_verb_and_one_tick_...`; `owed::a_call_repeated_with_the_same_call_id_...`
(one request at the filler, before and after a close, a reopen and a tick); `owed::a_person_without_the_power_is_refused_...`
(the same place without the power; another place with it); sentence 8's scan for the erase.

## The paid path, for the run after MW-1
The paid path is CLOSED by the lead's ruling of the second mend run: a paid request cannot be sent and answered inside
its act today (MW-1, with MR-5 and MR-6). What stands: the two paid attempt verbs, declared with their money
(`Quote::Input`, the line of the place) and their forms; the word `model.paid_not_carried`; `Unable::PaidNotCarried`;
the pure modules `quote`, `token_ratio`, `cache_usage` with their tests; the key `model.when_unpaid` (declared, read by
no code); the words `model.unpaid` and `model.quote_below_cost` (declared, given by no code). What was TAKEN OUT of the
attempt and the walk, to be built again on the core's road, with each line of the second reading and its mend as the
reader gives it:
- HIGH 4: a paid attempt answered `Ok` for a missing codec or a filler that never ran, so the Gate settled the whole
  hold though no request left. Mend: an absent codec is refused in the binding (done: `Unable::KindNotServed`); give
  the hold back on a proved no-send without losing the hand-on, and never read an unknown end as a no-send.
- HIGH 5: a caller of the paid verb could set any amount above the quote, and the Gate booked it all (G21). Mend:
  require the exact quote the pack computes itself, until the line can settle actual usage; say that the cost read
  back is an estimate and not the amount booked.
- HIGH 6: the quote shrank on `max_output_tokens` before `wire_params` stripped that field for a third party. Mend:
  quote the same filtered limits the chosen codec will send, or hold to the model's ceiling and require the cap on
  the wire; a provider-wide `sends_output_cap` cannot attest every codec.
- HIGH 7: paid audio was quoted as zero seconds and an image as one, whatever the request; the cost read back held
  token lines only. Mend: refuse paid media whose billable quantity is not bounded, else freeze and count the same
  units in the quote and the settlement (old `models/launch_price.rs` priced the exact unit).
- HIGH 8, the paid half: a filler's refusal is no proof that nothing left. Done for every attempt:
  `FailureClass::of_refused_fill`; a paid attempt must count its quote for such an end.
- HIGH 13: a refused walk can leave a live approval that later sends: the Gate keeps a held direct child only, and
  the filler's ask is already committed. Mend: resolve MR-5 and MR-6 before a held fill is used in a walk, or make the
  walk's refusal cancel the open ask; prove it after the confirm and a tick.
- HIGH 14: the kept `model.bind` pins names and order, not the attempts' inputs or their decisions: a price is
  computed again, a refusal is not replayed, so a paid slot denied in a first run can send in a second under the same
  walk. Mend: bind the exact attempt inputs and keep the decision of each refused slot; prove refusal then hold, and
  refusal then repeat, with the catalogue or the line changed in between.
- MED (sentence 5, 6, 9 and the free verb's check): prove the hold BEFORE the send by the Gate's receipts and the
  sender's own count; the paid receipt's end and the exact spent beside the held; a kept login's bytes in no row,
  receipt, intent or answer; a paid login refused on the free verb through the broker; a run nobody waits on parks
  (G167). The old walk's rule for a denied budget (`models/walk.rs`, `ends_call`) and `model.when_unpaid` =
  `free_offers` were built and proved in the first mend run and are in the history of this branch.

## What the third mend run changed (the outside reader's second reading: 8 HIGH, 29 MED, 7 LOW)
- HIGH 1, a refused fill. `FailureClass::of_refused_fill` reads a closed list of the Gate's words from before the
  filler's entry (not sent, or a refused route for the scope's two); every other word is an end not known. A filler
  that knows nothing left ANSWERS a failure of the closed list; it does not refuse.
- HIGH 2 and 3, every fill is bound to a row (`BoundEnvelope::of_row`). THE CORE'S RULE DECIDES THE SHAPE: a fill is
  bound to a row the act's view gives at the version read, so an attempt cannot bind its fill to a row its own batch
  writes. Two rows therefore, each for one case. (a) An attempt that WAITS on a held filler (a direct call,
  `ends_when_held: false`) is bound to the OFFER'S OWN ROW: a put, a remove or the core's erase of the offer ends the
  held fill refused (`gate::the_offer_erased_or_changed_while_its_fill_is_held_...`: no request). (b) A WALK'S attempt
  does not wait (`ends_when_held: true`): it is bound to the place's fill turn, the one row of the new kind
  `model.fill` that `model.bind` puts when none stands, and when its fill is held it CHANGES that row in its own commit
  and answers a refused route; the walk goes on to the next offer. At the Owner's later yes the held act is gone
  (`gate.held_act_gone` at the tick) and NO request reaches the filler
  (`gate::a_members_generate_is_refused_while_its_fillers_ask_is_open_...`). A walk never answers
  `gate.nested_act_held` any more; MR-5 stays a need for a walk that WAITS. NOT COVERED: a change of the PROVIDER'S row
  while a direct attempt's fill is held (the route in the held request is the old one): open.
- HIGH 4, the verbs off the record: the gate's table, sentence 8.
- HIGH 5, no privilege "on this machine": `catalogue::ATTESTED_ROUTE` is `None` until G35; the gate's table, sentence 7.
  `Locality` still names an offer and orders `model.prefer_local`.
- HIGH 6, sentence 2's test: the gate's table.
- HIGH 7, a stable recovery is a PUT: a row `CooldownWhy::Recovered` under a key of its own beside the place's rest
  row. `Act::rests` ends with it every HEALTH rest of the offer written at its place, above it or inside it up to its
  moment, and counts a clear or a recovery wherever it was written. No cooldown row is deleted by any verb. The test
  goes through the recovery (three answers over thirty seconds, at a world and at a place inside it), a close and a
  reopen, an exchange with a second machine that holds a full copy (the same three rows there), and a later failure,
  whose rest is a FIRST strike (`gate::a_stable_recovery_is_a_put_...`).
- HIGH 8, the schema: `schema_fit` holds a reply in full or refuses the schema before a send: the gate's table.
- THE PORT'S FORMS, each at the END of its form (for `model-wire`, its lines MW-11 and MW-18): (1) a partial:
  `Terminal::partial`, carried to `CallAnswered::partial`; the call is served and no rest starts. (2) the raw controls
  a caller may send, AS THE OLD ADMISSION HAD THEM (old `crates/oneiron-model/src/llm/catalog.rs`,
  `admit_raw_controls`, read in this run): a raw spelling of a typed control needs the ability the typed field needs.
  `forms::raw_control_needs` is that rule; an attempt fails a request as unsupported before its filler is called when
  a parameter spells a control the model's row lacks (`gate::a_raw_parameter_that_spells_a_typed_control_...`); and
  `SlotRequest::raw_controls` names the spellings the model admits, for a filler's own forwarding. (`CallAsked` has no
  field for provider options yet, so `provider_options` stays empty: open.) (3)
  `ModelAbility::Prefill` and `ReasoningHistory` to `ModelLimits::prefill` and `reasoning_history`: the old
  `LlmCapability::AssistantPrefill` and `ReasoningContentHistory` (read in this run: the second says how history is
  sent, and without it a filler sends an assistant's reasoning as ordinary text). The old list's `voice` and
  `token_logprobs` (FIX 1557) have no ability here: open. (4) the model
  ADMITTED: NO new field of the port. The old backend bound an answer's usage to the model the call was admitted for
  (old `crates/oneiron-llm/src/openai_compat/backend.rs`, FIX 8314, read in this run); here the filler is handed
  that name (`SlotRequest::model`) and this pack accounts usage to the offer's model; what was missing was the provider's echo beside it:
  `ServedBy::model_answered` (old `models/served.rs`, FIX 8314;
  `gate::a_served_call_names_the_model_admitted_and_beside_it_...`). (5) `Provider::max_output_tokens` to
  `ModelLimits::provider_max_output_tokens`: the old `OutputCap`'s ceiling (old `models/output_cap.rs`, read in this
  run: the lower of the asked figure and the ceiling, and the ceiling when none was asked); its fallback and the
  name of the field are the wire's. (1) was checked against old `models/rerank/outcome.rs` (`RerankPartial`: the
  scores of the batches that finished, and why it stopped): the scores are the `Score` parts, the stop is `partial`.
- MED 33 (the key at 0), MED 22 and the earlier reading's PORT 8 (the model that answered), LOW 38 (a fixture's
  name), LOW 40 (the schedule's `DAY_MS`), LOW 41 (a score's date is a day the calendar has): mended. MED 19 in part:
  "ready here" is for the KIND of call the filler's report lists for the model
  (`gate::an_offer_on_this_machine_is_not_ready_for_a_kind_of_call_...`). `AfterAnswer::Remove` is
  `AfterAnswer::Recovered`.
- TWO TESTS WERE RUN AGAINST THE BODY WITH THEIR MEND TAKEN OUT, and failed as they must: the held filler's test
  with the fill turn left unchanged (the Owner's yes ran the fill), and the erased offer's test with no bound row.
- TAKEN OUT: the test `a_walk_binds_once_...and_a_refusal_that_is_not_the_lines_is_handed_back_as_it_is...`: a walk
  no longer meets `gate.nested_act_held`; its place is taken by the test of the held filler above.

## Open: every MED line of the two readings that is not mended, one line each
Second reading (its line number):
- 9, sentence 1's receipt names no offer: G114's rest.
- 10, sentence 3 has no test: G35.
- 11, sentence 4 is proved for the Owner; an agent that signs its own slot under a Grant of the set-up power: not built.
- 12, 13, 14, sentences 5, 6 (paid) and 9: MW-1 and G103; the paid path stays closed.
- 15, PORT 1, the stop after a first shown part: needs an answer in parts (G42); no live part is advertised.
- 16, PORT 2, the locality ceiling of a role (FIX 5366): not built; it belongs with attested routes (G35).
- 17, PORT 3, score snapshots and evidence: `model.model.put` still replaces all scores.
- 18, PORT 4, the tag's typed forms: `model.tag` is a generic call.
- 19, PORT 5, the rest: a report's age is not read for "ready here" (its kinds are); one report a machine needs MR-1.
- 20, PORT 6, one mark for a spent account: still at most 64 sibling rows.
- 21, PORT 7, an enforced deadline in the transport and a parked resume: a body cannot wait.
- 23, PORT 10, a frozen quote and a settlement: MW-1.
- 24, PORT 11, cache warmth has no caller.
- 25, PORT 12, the model pack's reader has no call site and another form than the old data.
- 26, the rests are scanned whole for each act, and each attempt loads the catalogue anew.
- 27, a clear or a recovery orders by the row's stamp: the same millisecond and a lagging clock are not told apart.
- 28, a fresh install binds nothing: no season is shipped.
- 29, `model.retire.notify` answers zero changes and tells nobody: MR-2.
- 30, `model.agent.models` is `NotComparable`.
- 31, `model.here.every` is the vault's, with no start or stop trigger.
- 32, no `model.agent.compaction_model`.
- 34, a rest's key has no machine: MR-1.
- 35, `memory.index.embedder` is not filled: MR-3.
- 36, an offer's row has no field for terms.
- 37, two calls can both be an offer's probe while the first filler waits: G213.
- Of the HIGH lines: a provider's row changed while a direct attempt's fill is held (HIGH 2's last clause).
First reading (its MED lines the earlier runs left): a member's own list (as 11); no season shipped (as 28); a timed
wait until a reset (as 21); the first shown part (as 15); the locality ceiling (as 16); score snapshots (as 17); the
tag's forms (as 18); health kept apart from limits in one row (PORT 6); cache warmth (as 24); the model pack's reader
(as 25); the keys' compare rules and the wait-clearing hook of `model.roles` (as 30, 31); `model.choose` is no typed
decision of the core (G9); a refusal of an inner act is not replayed for a walk that runs again.
LOW lines open: 39 (the entry list test compares two lists), 42 and 43
(`with_probe_out`, `after_cancelled`, `quote`, `token_ratio`, `cache_usage`, `cache_warmth` have no caller), 44 (the
hub name's ceiling is 200, the old one 256).

## What the second mend run changed (the third reading's lines)
- LOCALITY IS DERIVED, NOT TYPED (the lead's ruling): `Catalogue::locality` answers "on this machine" only for a
  provider's row with no host, and "third party" for every row with one, for the schema re-ask, the parameters kept
  for an own server and the order of `model.prefer_local`. `Provider.locality` stays in the row's form and no rule
  reads it until the Gate attests a route (G35).
- NOT KNOWN: a fill refused with `gate.read_outcome_unknown` or `gate.fill_changed`, and a terminal marked
  incomplete, end the call `model.not_confirmed`; nothing goes to a next offer and no answer is counted for health.
- THE PROBE: the verb `model.probe.out` is gone (every member could call it and reserve a recovering offer for up to
  1800 s with no request). After a health rest the next attempt is the offer's one probe inside its own act: the
  Gate runs one act at a time on a machine and the request and its answer are inside the act. The offer's state is the
  longest rest whatever place's row carries it (`Act::rests`, `cooldown::longest`): a rest written above a place
  binds an act there that has no row of its own, and its answer is counted from that row on. NOT BUILT: a mark that
  stands ACROSS acts while a probe's request is out (a held fill). A waiting act's answer applies nothing and a
  nested verb needs the first caller's power too, so only a verb no person can call could write it: G213.
  `cooldown::with_probe_out`, `after_cancelled` and `Cooldown::probe_since` are read and have no writer until then;
  `model.health.probe_hold_longest_secs` bounds a mark nobody writes. With two places:
  `gate::a_rest_written_at_a_world_binds_a_place_inside_it_that_has_no_row_of_its_own_...`.
- THE OWNER'S CLEAR IS A PUT: `model.cooldown.clear` puts one row in the state `CooldownWhy::Cleared` at the act's own
  place, under a key of its own beside the place's rest row, and deletes nothing. A rest of the offer written at that
  place or inside it up to the clear's own write counts no more; a later rest stands. A put travels; the same rows
  give the same state on every machine. Known edge: a rest written in the same millisecond as the clear and after it
  is read as ended (the offer is tried once more). A clear at a world ends a rest written inside it:
  `gate::an_owners_clear_at_a_world_ends_a_rest_written_at_a_place_inside_it_...`. Not proved on two vaults: next run.
- The put and remove verbs state no undo (`Undo::Unstated`): a remove restores no row that a put replaced.
- `model.here` stays on the machine its report ran on (`KindDecl::stays_on_one_machine`); `model.cooldown` travels
  and its key by machine is MR-1.
- A direct attempt past the call's deadline is refused as a timeout before the fill; `model.choose` takes an effort
  of the question's three only; a provider's row with no codec for the kind of call is not bound.
- A sibling offer that a failure of the same call parked (a spent prepaid account) is passed over with its real
  rest, from what the walk met, not from the walk's own view, which does not show the rows its attempts wrote:
  `gate::a_sibling_offer_parked_by_a_spent_prepaid_account_in_this_very_call_...` (run against the walk before the
  mend: it failed with "a rate limit until now").
- The job that asks the fillers withdraws the report of a filler no provider's row names any more (old
  `models/discovered.rs`): `gate::the_here_report_withdraws_the_row_of_a_filler_...` (it failed against the job before
  the mend). NOT DONE of that line: a report is not held to the kind of call it names (`ModelHere.kinds`): next run.
- From the core's landings 7 and 11: `Answer::ending_in` was in use already. Nothing else of them was waited for
  by a sentence of this gate: no row of this pack is about a person or an agent (`goes_with`), no fill of this pack
  is held bound to a row, the pack hears no kind, and it states no Claim.

## What the mend run changed, by the second reading's lines
- The order of a walk's attempts is a function of the act alone. A waiting act's answer applies nothing, so no row
  keyed by the act can be written when a walk begins to wait; the walk binds through `model.bind` instead, an act of its
  own whose answer the Gate keeps with the walk's act (offer names and reasons only). A walk that runs again is handed
  that binding, calls every bound offer in the bound order and skips none for what the rows say now. THE TEST THE
  READING NAMES CANNOT BE BUILT TODAY: the Gate keeps no walk waiting on an attempt that waits on a held entry (MR-5,
  `gate.nested_act_held`), holds no attempt verb for an ask of its own, and refuses a member's paid attempt on the
  Owner's line (`line.payer_must_be_asked`) instead of holding it. Proved instead: an attempt that waited on its
  filler's held entry runs again and one request reached the filler (`gate::a_members_attempt_that_waited_on_...`,
  the `PortAnswer::Held` path); a walk over such an attempt is refused with the Gate's word as it is
  (`gate::a_walk_binds_once_...`). No test passes `InnerCall::Held` in the walk: no door reaches it.
- Left open by the same cause: a refusal of an inner act is not kept, so an offer the attempt verb refused as resting
  in the first run would be asked for real in a second run if its rest ended in between.
- A served answer over the bound or not in the port's form is `cut_after_send`: `gate::a_served_answer_over_the_bound_...`.
- The quote's output figure (`quote::output_tokens_at_most`) is a pure rule with its unit test; no code calls it
  while the paid path is closed.
- The one probe after a health rest: see the second mend run above (the verb `model.probe.out` is gone).
- A provider row with another host and the same login: the guard is Secret's binding of a kept login to its
  destination and the Gate's refusal of an undeclared request; this pack adds no refusal. The door test for it waits
  for `model-wire` as a dev-dependency.
- `model.retire.notify` writes no row, tells nobody and answers so, until MR-2 (the checker wants an effect on every
  write, `pack.write_without_effect`, so its declared effect stays `model.rows`).
- A resting offer's `until` and `why` are read from its rows (`Act::rest_of`). When every rest waits for an Owner
  (spent credit) the caller is told the key's wait, not a moment (`cooldown::earliest_back`, now called by the walk).
- Taken out: the keys `model.wait.long_secs` and `model.agent.compaction_model`, with `call_deadline::waited_long`,
  `role_binding::compaction_model` and `role_binding::model_family` (nothing read them; a body cannot wait, and an
  agent's compaction model is a value of `model.roles` at the person's place for the role `compaction`).
- STILL NOT CALLED, not taken out: `cache_warmth.rs` (229 lines) and `model_pack.rs` (292 lines), two ported modules
  with their numbered fixes, and `role_binding::kept_on_device` (sentence 3, G35). Wiring the first needs a row for an
  observation, the second a verb that brings a pack of values in; taking 520 lines of ported rules out is the lead's
  to rule. The word `model.cut` (an answer in parts) is declared and not given yet; `model.served` is given now.
- NOT DONE: the attempt still reads the whole catalogue (it binds again itself, which needs the role's whole list; a
  read by key of the nearest place's row needs the chain of places above the act's).
- The port's forms: the request carries the model's limits (`ModelLimits`, from the model row and its new
  `abilities`), a Speak call's voice, and a part marks an image's mask. It carries no id of the caller's run: the
  act's context gives a body none (G83 as the filler names it), and no made-up id is added. The walk reads a
  filler's list of models only for a provider with no host, so a remote wire that describes no models is never read
  as "not ready here".
- The rows' forms are in `src/forms/rows.rs` (`forms.rs`: 650 lines).

## The old code, piece by piece (lines by `wc -l`; "spine" is this build, "A" and "B" the two porting groups)
| Piece of the brief | Old lines | Here | State |
| --- | --- | --- | --- |
| The walk among offers (`models/ladder.rs`, `walk.rs`, `ladder/generation.rs`, `sends.rs`, `streamed_generation.rs`, `rung.rs`, `live_fork.rs`, `forward.rs`) | 3,573 | `body/walk.rs`, `body/attempt.rs`: 324 | PART. Kept: only a failure of the request itself ends a call; a next offer is a new act with its own hold; nothing again after an end that is not known; a refused hold stops every further paid offer of the walk; and the old end of a call no offer served (`route_refused_only`, `parked`, `outage`, `limited`): routes alone refused end as a route refusal that may be tried again, an offer refused for a limit in the call counts as parked, an outage ends with the provider's own failure, else the last failure. NOT CHECKED one by one: the numbered fixes 1746, 2730, 3028, 4933, 4939, 6255, 6296, 8714, 10366, 10403, 11768, 12735, 12743 of those files and the cases of `fallback_tests.rs` (944). An answer in parts and its cut: G42 |
| A role bound to offers (`role_route.rs`, `role_route/on_device.rs`, `catalog.rs`, `family.rs`, `ladder/model_list.rs`, `agent_def/models.rs`) | 1,431 | `role_binding.rs`: 126 of code | DONE by group B: the Setting, then the season, then the caller's own list; preferring local hides none. Not kept: exact replay, the reranker rung, the model pack's access ceiling, retirement in the binding (no moment is handed in), the owner's notes of an unavailable listed model |
| Role bindings, season, model facts (`llm/manifest.rs`, `registry.rs`, `routing.rs`; `llm/model_pack.rs`) | 1,526 + 650 | `model_facts.rs`: 211 of code; `model_pack.rs` | DONE by group B: a row that contradicts itself is refused whole with the field named; the typed question of the choice and its reading. Not kept: score snapshots and their evidence, the old manifest's role slots and families, a candidate's grade on the outcome |
| The form of the port (`llm/protocol.rs`, `error.rs`, `backend.rs`; the tag slot of `extraction/types.rs`) | 1,450 + 249 | `forms.rs`: 768, rows and verb forms included | DONE for the parts, the stream events, the failure classes (with where each old error falls), the two operations, and the rules of the old request: a parameter that would choose the route is refused, a parameter named in `own_server_only` reaches no third party, a provider's finish reason never reads as the engine's. The tag slot's request and answer travel as JSON text in one text part each. Not carried: the canonical hash of a request (ids are the Gate's) and the served stamps in the provider's raw usage (`ServedBy` says who served) |
| An offer and the reachable sets (`offer.rs`, `router.rs`, `discovered.rs`) | 855 | `body/catalogue.rs` | PART: "on this machine" is derived (a provider with no host, and the filler's report), never typed (`gate::an_offer_whose_provider_has_no_host_is_passed_over_until_...`); the old files were not compared line by line |
| Cooldown and health (`cooldown.rs`, `cooldown/offer_core.rs`, `account_park.rs`, `ladder/step_quota.rs`, `stream_health.rs`, `soniox/quota.rs`) | 1,532 | `cooldown.rs`: 199 of code; the rows are written by `body/attempt.rs` | DONE by group A. Not kept: the limit state and the health state are one row here (a limit refusal on probation replaces the health row and its strikes); the Owner's quota question (G167); a quota spent with no kind is read as a window. Not wired by the spine yet: the mark of a probe that is out (`with_probe_out`), a cancelled stream (`after_cancelled`) |
| One deadline for a call (`ladder/call_deadline.rs`, `rung_hours.rs`, `outbound_wait.rs`) | 516 | `call_deadline.rs`: 118 of code | DONE by group A. Not kept: the old second kind of deadline (a rest past it as a rate refusal); hours with minutes and an offset. The spine calls `of_caller`, `expired`, `wait_for`; hours of an offer have no field on its row |
| Who served, on the receipt | 226 | `forms::ServedBy`, in the answer; the receipt ends in `model.served` | DONE as far as a receipt carries it: a word |
| Kept on the device | 136 | none | NOT DONE: G35 |
| The quote and the usage read back (`launch_price.rs`, `token_ratio.rs`, `cache_usage.rs`) | 739 | `quote.rs`, `token_ratio.rs`, `cache_usage.rs`: 177 of code | DONE by group B: the quote is every token at the highest rate, rounded up once; cached tokens are lines of their own; usage that cannot be true is counted by its quote. Not kept: a local worker's own evidence (a filler's); the provider's counting calls; the two calibration passages. The spine quotes at the cautious ratio (one token a byte): a model's measured ratio has no field on its row yet |
| The cache warmth hint (`ladder/cache_warmth.rs`) | 576 | `cache_warmth.rs`: 134 of code | DONE by group A as rules; NOT CALLED by the spine: no row keeps an observation. Not kept: the model, parameters and reply format in the fingerprint; the single marked block |
| The reader of a pack of model values (`skill_hub/pack_catalog/model_pack.rs`, `llm/model_pack.rs`) | 1,207 | `model_pack.rs`: 174 of code | DONE by group A as a reader; NOT CALLED by the spine: the values land through `model.season.put` by whoever installs the pack. Not kept: the install receipt and its checks (the hub's); the old document's variants, bench references and retirement fields |
| REWRITE: declaration, forms, the read of offers | 2,330 | `declaration.rs`, `lib.rs`, `model.offers` | DONE |
| REWRITE: the media kinds of call | 4,641 | three of the eight kinds on the one port | PART: they walk like any other; no test of their own |
| REWRITE: the ask when usage is spent | 195 | none | NOT DONE: G167. A fallback set in the settings is simply next |

A prepaid provider's spent credit parks every offer of it until an Owner clears it, and one clear puts them all back
(the old account park; the clear is two puts and no delete): `gate::a_prepaid_providers_spent_credit_parks_every_offer_of_it_and_one_clear_puts_them_all_back`.

Dropped, with the invariant kept as a test: a filler sends once and nothing here sends again (the repeated call; the cut
after the send); a paid key on the free verb is refused (sentence 5); the owner's standing fallback is a value of
`model.roles` (sentence 4's first test sets it). A plan's spent window is a rest until its reset and no charge
(`gate::a_plans_spent_window_is_a_rest_of_that_offer_until_its_reset_and_leads_to_no_charge`). Dropped with NO test
yet: the line counts the reported usage (G21: the answer carries the cost, the line counts the hold); a read of who
serves now agrees with the last receipt.

## What stays after an erase, and why
Every row of this pack is a catalogue fact, a filler's report, an offer's rest or a place's fill turn (the id of an
act): names, numbers and moments, no word
of a request or an answer, no address, no person's name. No erase reaches them and none needs to. The words of an
answer are kept by the Gate for a repeat of `model.generate` (G115); `model.generate.unkept` and its two attempt
twins keep none. A FILLER must say `answer_not_kept` on its entry for `model.slot.serve`: otherwise its own kept
answer holds the model's words.

## Not done, each with its reason
- Of the ported rules, the spine does not call yet: the cache warmth hint, the model pack's reader, the hours of an
  offer, `kept_on_device`. Each is one line in the table above.
- `model.retire.notify` passes no list of what was told (it keeps none): with MR-2 it needs a row for that. A model
  past the day it retires is passed over by the walk (`gate::an_offer_whose_model_has_retired_is_passed_over_...`).
- A filler that is not installed or is switched off is read as class `not_sent`, which the ported cooldown rests for
  its health (five seconds, then one probe): it is found again by a probe once it is back.
- A FILLER WHOSE ENTRY FOR `model.slot.serve` IS HELD serves no walk: the walk passes it over as a refused route and
  its held fill ends refused (the third mend run). It serves a direct `model.attempt.free` that waits, when it keeps
  its answer (an answer that is not kept is "done, not at hand" for the attempt that waited, which ends
  `model.not_confirmed` after the request left: MR-6). A walk that WAITS on such a filler is MR-5. A paid request
  that leaves the vault is the same need seen from the filler's side (MW-1).
- The pack does not fill `memory.index.embedder`: MR-3. `model.embed` is there for callers.
- `model.choose` asks the role `choose` through `model.generate` and reads the reply as the ported rule says (only a
  model put to the choice binds): `gate::model_choose_answers_one_of_the_models_put_to_it_...`. The core's own typed
  decision is G9. The pack asks for the power of `model.generate` for itself, for that one nested call.
- Rows that are one a machine (`model.cooldown`, `model.here`) are keyed without the machine: MR-1.
- Every row of the pack is keyed by its name and the place of the act that wrote it: an act puts and deletes the row
  of its own place alone. A reader takes the nearest place's row for the catalogue, the longest rest of an offer among
  the rows at its place, above it and inside it, and a filler's latest report. Two worlds therefore meet a provider's
  limit each for itself (`gate::an_offers_rest_is_one_row_for_each_place_...`).
- A catalogue for the whole vault: MR-4. A row counts for a call at the row's place or inside it.
- A person's own list of models is set by that person alone (the core's rule for a value at a person's place).
- The two attempt verbs and their twins stand until G21 and G196 (`// CHOICE[two-verbs]`); video has no kind of call
  (`// CHOICE[video]`).
- Terms on an offer ("this service needs Setting K at value V"): proposed, not ruled, not built. A refused route
  already hands on.
- The join of an attempt to the settlement that paid it: proposed, not ruled, not built. An attempt's answer names
  its own act (`AttemptAnswered::attempt`, `ServedBy::attempt`), so the join has an end to hold.
- The first and the longest rest (600 s, 8 days) are the design's table; the old engine shipped its values in a file
  of policy defaults that was not read in this run. Its ceiling on both (one second to 31 days) is kept in code. Its
  third value, the longest a call waits for a resting chain (at most one hour), has no key here: a body cannot wait.
- Lists read from a Setting or a row are cut at the bounds of `forms::bounds` without a refusal; a name or a call
  over a bound is refused with `model.over_bound`, which names the number.

## The names other packs lean on
- The port `model.slot`: `model.slot.serve` (`forms::SlotRequest` in, `forms::SlotAnswer` out) and
  `model.slot.describe` (`()` in, `forms::SlotDescribed` out), both inside the vault, one filler a call, named by the
  `filler` of the offer's provider row. `tests/model_routing/fillers.rs` is the smallest filler that works.
- The kinds of call `model.generate`, `model.embed`, `model.rerank`, `model.tag`, `model.score`,
  `model.transcribe`, `model.speak`, `model.image` and `model.generate.unkept`: `forms::CallAsked` in,
  `forms::CallAnswered` out. `model.offers`, `model.choose`, the four attempt verbs, the catalogue's puts.
- Every form is postcard, fields in the order of `forms.rs`; JSON travels as text. A field added to a form is added
  at its END, and a filler or a caller must add it too: postcard has no default for a field that is not there.
- The third mend run's names (the bound fill and `AttemptAsked::ends_when_held`, the contract of the verbs off the
  record `SlotDescribed::serve_keeps_no_answer`, the port's new fields, no privilege on this machine, the closed list
  of the Gate's words for a refused fill) are written whole in the run's `NAMES.md`.
- Stand-ins: none of an outside service; the two test fillers ANSWER INSIDE THE VAULT, which is as a filler of a
  free offer answers (a read outside, inside the act) and NOT as a filler of a paid offer can answer today (MW-1). This pack makes no request outside the vault; the two test fillers answer
  the port's own forms.

## Files opened outside this folder
About 45: the guide, the two living packs' declarations, the example packs of a port between packs, the contract's
`body.rs`, `declaration.rs` and `outside.rs`, the set-up's `vault.rs`, `lib.rs`, `people.rs` and notes, one test of
the Gate (a line of a place), and about 25 files of the old tree.
