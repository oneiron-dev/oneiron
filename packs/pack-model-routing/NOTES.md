# The model routing pack: notes of the first build

## The three numbers (measured on the builders' machine, under load 32 to 38 on 30 threads)
- Lines of Rust: 2,451 of code (the spine 1,935; the nine pure modules as signatures 516) and 872 of tests. The old code
  this pack stands for is 51,413 lines, of which 13,423 are dropped and 18,930 belong to two other packs.
- `cargo check -p pack-model-routing` after a one-line edit: 0.73, 0.77, 0.79 s (three runs).
- `cargo test -p pack-model-routing` after a one-line edit, build and run: 7.3 and 7.9 s, measured when there were 21 tests; there are 28 now (10 of the
  crate, 18 through the base host in one binary). Measured WITH the pure rules' bodies in place; see the next part.

## The state of this branch: the pure rules are signatures
Nine modules (`cooldown`, `call_deadline`, `cache_warmth`, `model_pack`, `quote`, `token_ratio`, `cache_usage`,
`role_binding`, `model_facts`) hold types and signatures; their bodies are `todo!()` and are ported beside the spine
by two other builders, whose branches are merged into this one. At this branch's tip the 18 tests through the base
host stop in those `todo!()` (`test_change.py`, run when there were 21 tests: 8 passed, 13 failed). With bodies in place
they pass: first run in the working tree with throwaway bodies that are in no commit, to prove the spine against
the Gate, and then with all nine module files of the two porting branches as they stood, copied in for one run with
no merge: 97 tests passed, 0 failed (this pack's 28 and the ported modules' own 69).
"PASSES WITH THE RULES" below means exactly that, and no more: the merge must show it again.

## The gate, sentence by sentence
| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | a member's generate past a rate limit; the second offer serves | PASSES WITH THE RULES for the walk and the answer (it names the offer served, the model and the one passed over). The receipt ending in `model.served` with those names: NOT PASSED, G114 | `gate::a_member_calls_generate_for_a_role_bound_to_two_offers_of_two_fillers_...` |
| 2 | a cooldown row; close, reopen; the next call skips; tried again past the reset; the here report ran | PASSES WITH THE RULES on one machine. "On every machine": NOT PASSED, MR-1 | `gate::after_that_call_a_cooldown_row_exists_...` |
| 3 | local-only world: the first offer refused before a byte leaves, the second serves | NOT PASSED, G35. No test. The walk hands on after a refused route (class `route_refused`); it judges no route itself | none |
| 4 | an agent's own list narrows its attempts; `model.offers` shows it why and no other agent's list | PASSES WITH THE RULES. The person with the list is the Owner in the test: a member's own `setting.set` is held and then needs her device again | `gate::an_agent_whose_own_list_holds_one_model_...`, `gate::an_attempt_at_an_offer_outside_the_callers_binding_...` |
| 5 | the paid attempt holds the quote before the request; a line at its cap refuses; unpaid; paid by use refused on the free verb | PASSES WITH THE RULES: the quote is counted on the line of the place, a cap refuses the attempt, the filler is handed no request, the call ends `model.unpaid`. "Parks": NOT PASSED, G167 (the call ends with the word; a body cannot park) | `gate::model_attempt_paid_holds_the_quote_...`, `gate::an_offer_paid_by_use_is_refused_on_model_attempt_free_...` |
| 6 | `invalid_request` ends; `auth` and `empty` hand on; `cut_after_send` on the paid verb is not confirmed, nothing again | PASSES WITH THE RULES, on a free and on a paid offer | `gate::invalid_request_ends_the_call_...` |
| 7 | a reply that does not fit its schema is asked again at most `model.schema.attempts` times, never at a third party | PASSES WITH THE RULES | `gate::a_reply_that_does_not_fit_its_schema_...` |
| 8 | no part of a request or an answer in a row of this pack; the call off the record leaves no kept answer | PASSES WITH THE RULES, by a scan of every stored row. The answer the Gate keeps for `model.generate` outlives an erase: G115 | `gate::no_row_of_this_pack_holds_a_part_...` |
| 9 | no key byte in a row, receipt, intent or answer after a served paid call | NOT PASSED, G103, and it needs a filler that sends with a kept login. This pack's rows hold the ids of a login and never a value; no test proves the sentence | none |

What every pack owes: `owed::installed_with_the_cores_verb_and_one_tick_...`; `owed::a_call_repeated_with_the_same_call_id_...`
(one request at the filler, before and after a close, a reopen and a tick); `owed::a_person_without_the_power_is_refused_...`
(the same place without the power; another place with it); sentence 8's scan for the erase.

## The old code, piece by piece (lines by `wc -l`; "spine" is this build, "A" and "B" the two porting groups)
| Piece of the brief | Old lines | Here | State |
| --- | --- | --- | --- |
| The walk among offers (`models/ladder.rs`, `walk.rs`, `ladder/generation.rs`, `sends.rs`, `streamed_generation.rs`, `rung.rs`, `live_fork.rs`, `forward.rs`) | 3,573 | `body/walk.rs`, `body/attempt.rs`: 324 | PART. Kept: only a failure of the request itself ends a call; a next offer is a new act with its own hold; nothing again after an end that is not known; a refused hold stops every further paid offer of the walk; and the old end of a call no offer served (`route_refused_only`, `parked`, `outage`, `limited`): routes alone refused end as a route refusal that may be tried again, an offer refused for a limit in the call counts as parked, an outage ends with the provider's own failure, else the last failure. NOT CHECKED one by one: the numbered fixes 1746, 2730, 3028, 4933, 4939, 6255, 6296, 8714, 10366, 10403, 11768, 12735, 12743 of those files and the cases of `fallback_tests.rs` (944). An answer in parts and its cut: G42 |
| A role bound to offers | 1,118 + 313 | `role_binding.rs` (signatures) | group B |
| Role bindings, season, model facts | 1,526 + 650 | `model_facts.rs`, `model_pack.rs` (signatures) | groups B and A |
| The form of the port (`llm/protocol.rs`, `error.rs`, `backend.rs`; the tag slot of `extraction/types.rs`) | 1,450 + 249 | `forms.rs`: 768, rows and verb forms included | DONE for the parts, the stream events, the failure classes (with where each old error falls), the two operations, and the rules of the old request: a parameter that would choose the route is refused, a parameter named in `own_server_only` reaches no third party, a provider's finish reason never reads as the engine's. The tag slot's request and answer travel as JSON text in one text part each. Not carried: the canonical hash of a request (ids are the Gate's) and the served stamps in the provider's raw usage (`ServedBy` says who served) |
| An offer and the reachable sets (`offer.rs`, `router.rs`, `discovered.rs`) | 855 | `body/catalogue.rs` | PART: "on this machine" is derived (a provider with no host, and the filler's report), never typed (`gate::an_offer_whose_provider_has_no_host_is_passed_over_until_...`); the old files were not compared line by line |
| Cooldown and health | 1,532 | `cooldown.rs` (signatures) | group A; the rows are written by `body/attempt.rs` |
| One deadline for a call | 516 | `call_deadline.rs` (signatures) | group A |
| Who served, on the receipt | 226 | `forms::ServedBy`, in the answer | PART: on the receipt it is G114 |
| Kept on the device | 136 | none | NOT DONE: G35 |
| The quote and the usage read back | 739 | `quote.rs`, `token_ratio.rs`, `cache_usage.rs` (signatures) | group B; cached tokens are lines of their own in `forms::Usage` |
| The cache warmth hint | 576 | `cache_warmth.rs` (signatures) | group A; the spine does not call it yet: no row keeps an observation |
| The reader of a pack of model values | 557 | `model_pack.rs` (signatures) | group A |
| REWRITE: declaration, forms, the read of offers | 2,330 | `declaration.rs`, `lib.rs`, `model.offers` | DONE |
| REWRITE: the media kinds of call | 4,641 | three of the eight kinds on the one port | PART: they walk like any other; no test of their own |
| REWRITE: the ask when usage is spent | 195 | none | NOT DONE: G167. A fallback set in the settings is simply next |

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
- The pure rules' bodies: two other builders'; merged by the lead's word.
- A FILLER WHOSE ENTRY IS HELD (declared a send, or asked about for another reason) does not serve a call today, for
  two reasons found with a filler declared as a send (the trial is in no test). The walk waits on its attempt, which
  waits on the held filler: the Gate refuses a wait two deep (`gate.nested_act_held`), so the call is refused while
  the filler's ask stays open: MR-5. And after the Owner's yes the filler runs and its request leaves, but its answer
  is not kept, so the attempt that waited is told "done, not at hand" and ends `model.not_confirmed`: MR-6. Nothing is
  sent twice; one request is sent for nothing. A filler that is never held (a read outside answered inside the act)
  is not touched by this.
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
- Stand-ins: none of an outside service. This pack makes no request outside the vault; the two test fillers answer
  the port's own forms.

## Files opened outside this folder
About 45: the guide, the two living packs' declarations, the example packs of a port between packs, the contract's
`body.rs`, `declaration.rs` and `outside.rs`, the set-up's `vault.rs`, `lib.rs`, `people.rs` and notes, one test of
the Gate (a line of a place), and about 25 files of the old tree.
