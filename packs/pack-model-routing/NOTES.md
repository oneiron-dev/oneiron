# The model routing pack: notes of the first build and of the mend run after its second reading

## The three numbers (measured on the builders' machine, under load 33 to 51 on 30 threads, at the mend run's tip)
- Lines of Rust: 5,123, of them about 3,190 of code and 1,935 of tests. The mend run added 624 lines and took out 312
  over 19 files (code, tests and these notes together; the door tests grew from 419 to 546 lines). The old code this pack stands for is 51,413
  lines, of which 13,423 are dropped and 18,930 belong to two other packs.
- `cargo check -p pack-model-routing` after a one-line edit: 0.69, 0.66, 0.72 s (three runs at the mend run's tip, load 45);
  the test build after an edit of the body: 1.7 s.
- `cargo test -p pack-model-routing`: 104 tests (78 of the crate, 26 through the base host in one binary); the door
  tests run in 4 to 10 s under load. `tools/test_change.py`: 104 passed, 0 failed, 0 ignored in 10.5 s.

## How this branch was built
The spine (the declaration, the forms, the body, the tests through the base host) and the nine pure modules
(`cooldown`, `call_deadline`, `cache_warmth`, `model_pack`, `quote`, `token_ratio`, `cache_usage`, `role_binding`,
`model_facts`) were built side by side: the spine committed the modules' types and signatures, two other builders
ported the bodies from the old files with their properties, and their two branches were merged here. Every test
named below passes at the merged tip.

## The gate, sentence by sentence
| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | a member's generate past a rate limit; the second offer serves | PASSED: the walk, the answer (it names the offer served, the model and the one passed over) and the receipt, which ends in `model.served` (`Answer::ending_in`, in the core since its landing 7). The names are in the answer: a receipt carries a word and no record of a pack's | `gate::a_member_calls_generate_for_a_role_bound_to_two_offers_of_two_fillers_...` |
| 2 | a cooldown row; close, reopen; the next call skips; tried again past the reset; the here report ran | PART. PASSED on one machine. "On every machine": NOT PASSED, MR-1 (filed): `model.here` rows are read whatever their place and machine and the latest report wins, so on a vault with two machines "ready here" can be the other machine's truth, and a rest is one row for a place, not for a machine | `gate::after_that_call_a_cooldown_row_exists_...` |
| 3 | local-only world: the first offer refused before a byte leaves, the second serves | NOT PASSED, G35. No test. The walk hands on after a refused route (class `route_refused`); it judges no route itself. The trial the second reading asked for (a filler whose entry sends outside from a world that admits no route) cannot be set up, by reading and not by a run: the Gate binds every call with no route (`core/core-gate/src/call.rs`, `TRIAL[gate-g6-2]`: "no notion stores the route a call that leaves would take ... `Route::check_all` never runs"), so no world can be made to admit none and the Gate would refuse nothing there | none |
| 4 | an agent's own list narrows its attempts; `model.offers` shows it why and no other agent's list | PART. Proved for the Owner as the person with the list. For a person who is not the Owner it cannot be set up through the door: the Owner's `setting.set` of another person's slot is refused (`gate.outside_the_place`, the slot must be the act's own) and a member holds no power `setting.set` (`grant.missing_power`); both were tried | `gate::an_agent_whose_own_list_holds_one_model_...`, `gate::an_attempt_at_an_offer_outside_the_callers_binding_...` |
| 5 | the paid attempt holds the quote before the request; a line at its cap refuses; unpaid; paid by use refused on the free verb | NOT PASSED as a whole: MW-1 (the need of the filler that speaks to providers: a paid request answered inside the act after the hold), with MR-5 and MR-6 behind it. The tests' fillers answer inside the vault, which a filler that sends a paid request outside cannot do today. What IS proved with them: the quote is counted on the line of the place before the filler is asked; no line, or a line at its cap, refuses the attempt; the filler is handed no request; the call ends `model.unpaid`; an offer paid by use is refused on the free verb. "Parks": G167 | `gate::model_attempt_paid_holds_the_quote_...`, `gate::an_offer_paid_by_use_is_refused_on_model_attempt_free_...` |
| 6 | `invalid_request` ends; `auth` and `empty` hand on; `cut_after_send` on the paid verb is not confirmed, nothing again | PART. PASSED for the three classes on free offers. The paid half is proved with a filler that answers inside the vault only: NOT PASSED for a real paid filler, MW-1 | `gate::invalid_request_ends_the_call_...` |
| 7 | a reply that does not fit its schema is asked again at most `model.schema.attempts` times, never at a third party | PASSED | `gate::a_reply_that_does_not_fit_its_schema_...` |
| 8 | no part of a request or an answer in a row of this pack; the call off the record leaves no kept answer | PASSED BY ABSENCE: no erase is made in the test; it holds by a scan of every stored row, in which no row of this pack holds a word. The kept twin `model.attempt.free` leaves a second kept copy of the whole answer in the Gate's table beside that of `model.generate`. The answer the Gate keeps for `model.generate` outlives an erase: G115 | `gate::no_row_of_this_pack_holds_a_part_...` |
| 9 | no key byte in a row, receipt, intent or answer after a served paid call | NOT PASSED, G103 and MW-1: it needs a filler that sends a paid request with a kept login. This pack's rows hold the ids of a login and never a value; no test proves the sentence | none |

What every pack owes: `owed::installed_with_the_cores_verb_and_one_tick_...`; `owed::a_call_repeated_with_the_same_call_id_...`
(one request at the filler, before and after a close, a reopen and a tick); `owed::a_person_without_the_power_is_refused_...`
(the same place without the power; another place with it); sentence 8's scan for the erase.

Sentence 5 after the lead's ruling (the old `models/walk.rs` ended a call on a denied budget; the brief's key is silent
for work somebody waits on): with `model.when_unpaid` at its default the call ends `model.unpaid`, whoever waits, and
the refusal names the key and the Line's word (`gate::when_the_payers_line_does_not_hold_the_quote_...`); with
`free_offers` the walk goes on among the free offers, for work somebody waits on as well
(`gate::with_model_when_unpaid_set_to_free_offers_...`). "Work nobody waits on ends with `model.unpaid`" is so proved for
its own reason: a free offer stands behind the paid one and is handed no request. Only the Line's own words are read as
unpaid (`line.over_cap`, `gate.no_line_of_place`, `line.over_grant_maximum`); every other refusal is handed back as it is.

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
- The quote's output figure: `quote::output_tokens_at_most` and its unit test; the provider row says whether its
  codecs carry the caller's figure (`sends_output_cap`). The old `models/output_cap.rs` cut a larger figure down to the
  provider's ceiling and filled a missing one; the old `launch_price.rs` quoted a rate for each token and read no
  output figure.
- The one probe after a health rest (old `cooldown/offer_core.rs`, `try_probe`, `PROBE_HOLD_MAX_SECS`): the attempt
  calls `model.probe.out` before its filler, an act of its own that marks the row expecting it as read; while the mark
  stands the offer rests for every other call, and `model.health.probe_hold_longest_secs` frees a probe nobody came
  back for: `gate::after_a_health_rest_one_probe_is_out_...`. The mark is the last thing before the filler is asked: an
  attempt refused with no request marks nothing (the same test). A failure that starts no rest gives the probe back
  (`cooldown::after_cancelled`, FIX 1743).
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
(the old account park): `gate::a_prepaid_providers_spent_credit_parks_every_offer_of_it_and_one_clear_puts_them_all_back`.

Dropped, with the invariant kept as a test: a filler sends once and nothing here sends again (the repeated call; the cut
after the send); a paid key on the free verb is refused (sentence 5); the owner's standing fallback is a value of
`model.roles` (sentence 4's first test sets it). A plan's spent window is a rest until its reset and no charge
(`gate::a_plans_spent_window_is_a_rest_of_that_offer_until_its_reset_and_leads_to_no_charge`). Dropped with NO test
yet: the line counts the reported usage (G21: the answer carries the cost, the line counts the hold); a read of who
serves now agrees with the last receipt.

## What stays after an erase, and why
Every row of this pack is a catalogue fact, a filler's report or an offer's rest: names, numbers and moments, no word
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
- A FILLER'S ENTRY FOR `model.slot.serve` MUST NOT BE HELD TODAY. A filler whose entry is held (declared a send, or
  asked about for another reason) does not serve a call, for
  two reasons found with a filler declared as a send (the trial is in no test). The walk waits on its attempt, which
  waits on the held filler: the Gate refuses a wait two deep (`gate.nested_act_held`), so the call is refused while
  the filler's ask stays open: MR-5. And after the Owner's yes the filler runs and its request leaves, but its answer
  is not kept, so the attempt that waited is told "done, not at hand" and ends `model.not_confirmed`: MR-6 (a filler
  that keeps its answer is read by the attempt that waited: the mend run's test). Nothing is
  sent twice; one request is sent for nothing. A filler that is never held (a read outside answered inside the act)
  is not touched by this. A paid request that leaves the vault is the same need seen from the filler's side (MW-1):
  until it is built, no paid attempt at a real provider is proved, and no way round it is built here.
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
- A put and its remove are declared as each other's undo, as the brief says: a remove does not bring back a row that
  a put replaced.
- Lists read from a Setting or a row are cut at the bounds of `forms::bounds` without a refusal; a name or a call
  over a bound is refused with `model.over_bound`, which names the number.

## The names other packs lean on
- The port `model.slot`: `model.slot.serve` (`forms::SlotRequest` in, `forms::SlotAnswer` out) and
  `model.slot.describe` (`()` in, `forms::SlotDescribed` out), both inside the vault, one filler a call, named by the
  `filler` of the offer's provider row. `tests/model_routing/fillers.rs` is the smallest filler that works.
- The kinds of call `model.generate`, `model.embed`, `model.rerank`, `model.tag`, `model.score`,
  `model.transcribe`, `model.speak`, `model.image` and `model.generate.unkept`: `forms::CallAsked` in,
  `forms::CallAnswered` out. `model.offers`, `model.choose`, the four attempt verbs, the catalogue's puts.
- Every form is postcard, fields in the order of `forms.rs`; JSON travels as text.
- Stand-ins: none of an outside service; the two test fillers ANSWER INSIDE THE VAULT, which is as a filler of a
  free offer answers (a read outside, inside the act) and NOT as a filler of a paid offer can answer today (MW-1). This pack makes no request outside the vault; the two test fillers answer
  the port's own forms.

## Files opened outside this folder
About 45: the guide, the two living packs' declarations, the example packs of a port between packs, the contract's
`body.rs`, `declaration.rs` and `outside.rs`, the set-up's `vault.rs`, `lib.rs`, `people.rs` and notes, one test of
the Gate (a line of a place), and about 25 files of the old tree.
