# The model routing pack: notes of the first build

## The three numbers (measured on the builders' machine, under load 44 to 76 on 30 threads)
- Lines of Rust: 4,865, of them 3,071 of code and 1,794 of tests (the spine about 1,940 of code; the nine pure modules
  about 1,130 of code and 855 of tests at the foot of their files; about 940 of tests in `src/tests.rs` and `tests/`). The
  old code this pack stands for is 51,413 lines, of which 13,423 are dropped and 18,930 belong to two other packs.
- `cargo check -p pack-model-routing` after a one-line edit: 0.55, 0.68, 0.77 s (three runs).
- `cargo test -p pack-model-routing` after a one-line edit, build and run: 6.7 and 6.8 s, measured at 97 tests; there are 99 now
  (79 of the crate, 20 through the base host in one binary). `tools/test_change.py`: 99 passed, 0 failed, 0 ignored.

## How this branch was built
The spine (the declaration, the forms, the body, the tests through the base host) and the nine pure modules
(`cooldown`, `call_deadline`, `cache_warmth`, `model_pack`, `quote`, `token_ratio`, `cache_usage`, `role_binding`,
`model_facts`) were built side by side: the spine committed the modules' types and signatures, two other builders
ported the bodies from the old files with their properties, and their two branches were merged here. Every test
named below passes at the merged tip.

## The gate, sentence by sentence
| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | a member's generate past a rate limit; the second offer serves | PART. PASSED for the walk and the answer (it names the offer served, the model and the one passed over). The receipt ending in `model.served` with those names: NOT PASSED, G114 | `gate::a_member_calls_generate_for_a_role_bound_to_two_offers_of_two_fillers_...` |
| 2 | a cooldown row; close, reopen; the next call skips; tried again past the reset; the here report ran | PART. PASSED on one machine. "On every machine": NOT PASSED, MR-1 | `gate::after_that_call_a_cooldown_row_exists_...` |
| 3 | local-only world: the first offer refused before a byte leaves, the second serves | NOT PASSED, G35. No test. The walk hands on after a refused route (class `route_refused`); it judges no route itself | none |
| 4 | an agent's own list narrows its attempts; `model.offers` shows it why and no other agent's list | PASSED. The person with the list is the Owner in the test: a member's own `setting.set` is held and then needs her device again | `gate::an_agent_whose_own_list_holds_one_model_...`, `gate::an_attempt_at_an_offer_outside_the_callers_binding_...` |
| 5 | the paid attempt holds the quote before the request; a line at its cap refuses; unpaid; paid by use refused on the free verb | NOT PASSED as a whole: MW-1 (the need of the filler that speaks to providers: a paid request answered inside the act after the hold), with MR-5 and MR-6 behind it. The tests' fillers answer inside the vault, which a filler that sends a paid request outside cannot do today. What IS proved with them: the quote is counted on the line of the place before the filler is asked; no line, or a line at its cap, refuses the attempt; the filler is handed no request; the call ends `model.unpaid`; an offer paid by use is refused on the free verb. "Parks": G167 | `gate::model_attempt_paid_holds_the_quote_...`, `gate::an_offer_paid_by_use_is_refused_on_model_attempt_free_...` |
| 6 | `invalid_request` ends; `auth` and `empty` hand on; `cut_after_send` on the paid verb is not confirmed, nothing again | PART. PASSED for the three classes on free offers. The paid half is proved with a filler that answers inside the vault only: NOT PASSED for a real paid filler, MW-1 | `gate::invalid_request_ends_the_call_...` |
| 7 | a reply that does not fit its schema is asked again at most `model.schema.attempts` times, never at a third party | PASSED | `gate::a_reply_that_does_not_fit_its_schema_...` |
| 8 | no part of a request or an answer in a row of this pack; the call off the record leaves no kept answer | PASSED, by a scan of every stored row. The answer the Gate keeps for `model.generate` outlives an erase: G115 | `gate::no_row_of_this_pack_holds_a_part_...` |
| 9 | no key byte in a row, receipt, intent or answer after a served paid call | NOT PASSED, G103 and MW-1: it needs a filler that sends a paid request with a kept login. This pack's rows hold the ids of a login and never a value; no test proves the sentence | none |

What every pack owes: `owed::installed_with_the_cores_verb_and_one_tick_...`; `owed::a_call_repeated_with_the_same_call_id_...`
(one request at the filler, before and after a close, a reopen and a tick); `owed::a_person_without_the_power_is_refused_...`
(the same place without the power; another place with it); sentence 8's scan for the erase.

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
| Who served, on the receipt | 226 | `forms::ServedBy`, in the answer | PART: on the receipt it is G114 |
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
  offer, the probe's mark and the cancelled stream, the compaction model, `kept_on_device`. Each is one line in the
  table above.
- `model.retire.notify` passes no list of what was told (it keeps none): with MR-2 it needs a row for that. A model
  past the day it retires is passed over by the walk (`gate::an_offer_whose_model_has_retired_is_passed_over_...`).
- A filler that is not installed or is switched off is read as class `not_sent`, which the ported cooldown rests for
  its health (five seconds, then one probe): it is found again by a probe once it is back.
- A FILLER'S ENTRY FOR `model.slot.serve` MUST NOT BE HELD TODAY. A filler whose entry is held (declared a send, or
  asked about for another reason) does not serve a call, for
  two reasons found with a filler declared as a send (the trial is in no test). The walk waits on its attempt, which
  waits on the held filler: the Gate refuses a wait two deep (`gate.nested_act_held`), so the call is refused while
  the filler's ask stays open: MR-5. And after the Owner's yes the filler runs and its request leaves, but its answer
  is not kept, so the attempt that waited is told "done, not at hand" and ends `model.not_confirmed`: MR-6. Nothing is
  sent twice; one request is sent for nothing. A filler that is never held (a read outside answered inside the act)
  is not touched by this. A paid request that leaves the vault is the same need seen from the filler's side (MW-1):
  until it is built, no paid attempt at a real provider is proved, and no way round it is built here.
- `model.retire.notify` counts the notices that are due and tells nobody: MR-2.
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
