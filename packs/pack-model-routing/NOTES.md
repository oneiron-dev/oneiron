# The model routing pack: notes of the first build and of its mend runs (the latest: the twenty-fourth run, each route and its default leave level, at the end of this page)

## The three numbers at the twelfth run's tip (measured on the builders' machine, after the merge of landing 62)
- Lines of Rust: 6,860 (3,129 of them tests, by `tools/check_budget.py`). The twelfth run added 123 lines of code and
  took out 43 (the fill turn in `src/body/catalogue.rs` and `src/body/attempt.rs`, the two forms `OfferRow` and
  `RungAsked`), and added 134 lines of tests and took out 49 (three doors new or shaped again). No old line is newly
  ported.
- `cargo check -p pack-model-routing` after a one-line edit: 1.2 s (load about 10 on 30 threads).
- `cargo test -p pack-model-routing`: 147 tests (88 of the crate, 59 through the base host in one binary), all pass.
  `tools/test_change.py`: 147 passed, 0 failed, in 8.1 s. The tests of the four packs that name this crate pass with
  it: tagging 46; model-wire, seat-endpoint and typed-judgments 201.

## What the twelfth run changed (landing 61: one yes covers only a row the held call NAMED)
- WHY. Since landing 61 the Gate lets an act below a held call go under that one yes only when the row it is bound
  to is the held act's own or was named by the held call (`ActInput::binds`). The follow-up of the fifth mend run
  bound a waiting attempt's fill to the OFFER's row. The walk chooses the offer inside this pack, so no caller can
  name that row: a caller held first (the tagging pack's job, a guest's direct call) would be asked a second time.
  The landed hub bound a walk's fill to the place's fill turn, and the tagging pack names that row.
- THE FILL TURN STANDS AGAIN, as landed: the kind `model.fill`, one row a place, keyed by the place's encoding, one
  machine's. `model.bind` puts it where none stands (its effects are `model.walk_bound` and `model.rows` again). The
  fill of a RUNG OF A WALK is bound to it, also when the walk waits on a filler that asks first
  (`attempt.rs`, the lines above `BoundEnvelope::of_row`). An attempt that is no rung, and a rung at a place where no
  bind put a turn (a walk of another pack that never bound there), stays bound to the offer's own row.
- WHAT THE OFFER'S ROW GAVE IS KEPT ANOTHER WAY (`Act::with_turns_put_again`, one place). Every verb that changes or
  removes a row a request is made from puts every standing fill turn of its reach again in the same commit: the put
  and the remove of a provider, a model and an offer (the turns at the act's place and inside it: exactly the places
  the changed row is in force at), and `model.here.report` when a filler's report SAYS something else than its row
  said, its moment apart, or a report's row goes (as the daily job: every turn). A season's put changes the binding
  and no request: it puts no turn. A fill held under a turn that was put again is dropped by the Gate
  (`gate.envelope_changed`) before its entry runs; the rung reads the drop (`fill_outcome`) and ends
  `model.offer_changed`, and so does the call. This is STRICTER than the offer's row was: a provider's or a model's
  row changed during the hold did not stop the request before (the need CHAN-R9 stood for it).
- A REPORT THAT SAYS THE SAME PUTS NO TURN: the daily report would otherwise end every fill held over a day.
- TWO PUBLISHED FORMS HAVE THEIR LANDED FIELDS AGAIN. The follow-up had added a public field to `Offer`
  (`outside_agent`) and to `AttemptAsked` (`rung_of_walk`). The bytes were compatible; the Rust was not: a pack that
  writes either form in full in its tests (tagging, seat-endpoint, typed-judgments) no longer compiled against this
  crate. `Offer` has six fields and `AttemptAsked` four, as landed. The mark of an outside agent is the last field of
  `OfferRow` (the row's own form and what `model.offer.put` reads); the mark of a rung is the last field of
  `RungAsked` (what the attempt verbs read; the hub's walk writes it). Both are FLAT: a stored row names its fields,
  so a nested form would have changed the stored bytes. A row or an attempt with no mark has the bytes of the
  published form, stored and in a call (`tests::unable_has_eleven_variants_…` pins both encodings).
- THE DOORS. Green again with the bytes the landing has: the Gate builder's two doors in `held_first_caller.rs`.
  New (not run against the earlier code in this short run; under it a provider's or a model's row changed during
  the hold left the yes its request): `held_fill::a_providers_a_models_or_an_offers_row_put_or_removed_while_a_walks_fill_is_held_…`
  (four changes, each: no request after the yes, the rung ends `model.offer_changed`) and
  `held_fill::a_fillers_report_that_says_something_else_while_a_walks_fill_is_held_…` (both halves: a report that
  turned ends the fill with no request; one that says the same leaves the yes its one request). SHAPED AGAIN:
  `held_fill::an_offer_marked_as_an_outside_agent_while_an_earlier_rung_waited_…`: the mark is a change of an offer's
  row, so the held rung's fill ends and the call ends `model.offer_changed` with no request at any filler (before:
  the yes sent rung one's request and the walk passed the marked offer over); its second half keeps the old
  sentence, a rung handed a marked offer is refused by name with no request. Unchanged and green: the door of a
  direct attempt whose offer is erased or changed while its fill is held (`gate::the_offer_erased_or_changed_…`),
  and every door of the runs five to eleven.
- WHAT DOES NOT HOLD, each said plainly:
  (1) TWO MACHINES. The fill turn is one machine's. A change of the catalogue made on another machine arrives
  without putting this machine's turn again: a walk's fill held here is then sent under the request made from the
  rows as they were. Need MR-10 (a bound envelope that names rows which only END the held fill).
  (2) A DIRECT ATTEMPT (no rung) is bound to the offer's row alone, as before this run: a provider's or a model's
  row changed during its hold does not stop its request (the doors of the tenth run pin what it is handed).
  (3) After a REMOVE of a row the binding read, the rung ends `model.offer_changed` and the walk, whose kept binding
  the Gate withholds, ends `model.not_confirmed`: the cautious word, though nothing was sent.
  (4) A caller held first at a place where no walk ever ran names a row that is absent; another act's first bind
  there before the yes puts it, and by the Gate's rule the yes then runs nothing. No door of this pack proves that
  case or the change of the catalogue under a caller held first: both follow from the Gate's own rule of landing 61.
  (5) A direct attempt under a caller held first is asked a second time: its row's key is this pack's own.

## The three numbers at the tenth run's tip (measured on the builders' machine, after the merge of landing 58)
- Lines of Rust: 6,567 (2,945 of them tests, by `tools/check_budget.py`). The tenth run added 94 lines and took out
  81 in `src/body/attempt.rs` (the read of the standing fill in place of the nested bind and its guards), and added
  two doors (53 lines). No old line is newly ported.
- `cargo check -p pack-model-routing` after a one-line edit: 0.8 s (load about 60 on 32 threads).
- `cargo test -p pack-model-routing`: 142 tests (88 of the crate, 54 through the base host in one binary), all pass.
  `tools/test_change.py`: 142 passed, 0 failed, in 4.5 s (build 1.0 s, run 3.5 s).

## What the tenth run changed (the core answers MR-8 since landing 58: `CoreCalls::fill_outcome`)
- AN ATTEMPT MAKES NO NESTED CALL ANY MORE. The nested `model.bind` of the fifth mend run is out of
  `src/body/attempt.rs`: one attempt's chain holds one act of each verb (the walk's `model.bind`, the attempt, the
  filler's entry), as the landed hub has it.
- WHAT THAT BIND WAS FOR IS READ FROM THE CORE. First, before an offer is chosen, the attempt asks
  `fill_outcome` for the fill this act already started (`attempt::standing_fill`). WHERE ONE STANDS its outcome is
  the attempt's answer, whatever the rows say since: the offer began to rest, the filler's report changed, the
  model's row lost an ability, the call's deadline passed. No word a walk hands on for is given by such a run, and
  no second fill is started: done with its answer not at hand, the same `call_port` hands the kept answer or
  withholds it. WHERE NONE STANDS (the core's `None`) the rows as they stand decide, every word of the first run is
  true ("nothing is sent", the timeout of a call past its deadline), and a request may start.
- THE GATE BUILDER'S DOOR IS GREEN, its bytes as landed:
  `held_first_caller::a_caller_held_first_is_asked_once_and_the_yes_carries_the_hubs_own_walk_below_it`. Read from
  the stored receipts by hand (a temporary print, taken out again): ONE yes serves the call. `model.generate` is
  held once and applied once; `model.bind`, `model.attempt.free` and the filler's `serve` are applied once each;
  nothing else of the call is held.
- THE OPEN LINE OF MR-8 IS MENDED for the fill the core answers: a new door, red before the change (the attempt that
  waited ended refused), `held_fill::an_attempt_whose_models_row_lost_an_ability_while_its_fill_was_held_is_handed_…`.
  The same guard (`ran_before`) covers a filler's report that changed during the hold; NO DOOR PINS THAT HALF: a
  test filler's report is fixed by its body, and an Owner's erase of the report's row did not take it away in a
  first try (not looked into in this short run).
- WHERE `model.not_confirmed` STILL STANDS for an attempt that runs again, each because the outcome is not at hand:
  (1) the fill stands at a filler no row here names any more (the Gate says `gate.fill_changed` and not where);
  (2) the kept answer of a fill WHOSE ENTRY READ A ROW is handed by `call_port` for the same request only, and the
  request is made from the provider's and the model's rows: when those changed during the hold the Gate refuses the
  call (`gate.fill_changed`) and the answer is not at hand (need MR-9; pinned as today's behaviour by
  `held_fill::today_an_attempt_whose_models_row_lost_an_ability_…_at_a_filler_whose_entry_read_a_row_…`, which MR-9
  turns round; the door of the handed answer has a filler that read no row at its first request); (3) the offer's row or its provider's is gone while the fill STANDS (held or done), so the
  answer has no offer to be told as; (4) the held fill has not run and the deadline has passed; (5) a RUNG OF A WALK whose offer was
  marked as an outside agent while it waited: a walk takes no answer of an offer marked now, and its request may
  have left. (5) is a rule of the mark, not a lack of knowledge: the lead's to rule. (6) THE ELEVENTH RUN: the fill
  comes back REFUSED with a word that does not say whether it ran (`pack.route_halted`: the filler's route was shut
  since, and the core checks the route before it looks at the fill; `gate.nested_too_deep`; any other word): no
  failure rest, no word a walk hands on for, no second request. Door: `held_fill::a_filler_switched_off_after_its_
  fill_ran_under_the_yes_…` (ticks of ONE step each: a full tick runs the fill and the attempt's run again together,
  a tick that ends at its budget leaves the run again to the next; the filler is switched off between; ONE request
  in all, none at the next offer, no rest row). Before the eleventh run the same door sent the second request.
- A FILL THE GATE DROPPED before its entry ran is read BEFORE any row check, by its word alone (the eleventh run):
  `gate.envelope_changed` (the bound offer's row changed OR erased during the hold) ends `model.offer_changed` in
  both cases, and a walk may hand on; a person's no is handed as it is. Door: `gate::the_offer_erased_or_changed_…`
  (it asserts `model.offer_changed` and that no `model.not_confirmed` is said, beside its 0 requests; its second
  case erases the provider's row too, so that no row names a filler: the same word). A walk does not hand on for
  `model.offer_changed` today: it ends with the rung's word, and the caller may call again.
- OFF THE RECORD, the filler's report during the hold (the eleventh run's door): `held_fill::off_the_record_an_
  attempt_whose_fillers_report_turned_to_kept_while_its_fill_was_held_…`: the fill was started under the report of
  the first run, so the attempt that waited is handed the answer of the request the yes sent (one request, no row
  holds its words), and a NEW call off the record is refused `model.answer_kept` at that filler.
- NOT ASKED OF `fill_outcome`: a try of a pack's work (the core answers `gate.not_available_here` there). An attempt
  verb is always a call's act or a nested one, never a work try itself.
- NO PUBLISHED NAME OR FORM CHANGED: `Bound`, `AttemptAsked` and every verb stand as they were.
- STILL OPEN by the Gate's own page: a SECOND attempt of a walk (after a failure that hands on) is a second act of
  its verb and asks again under a caller who is held first. Not measured in this run.

## The three numbers at the ninth run's tip (measured on the builders' machine, after the merge of landing 46)
- Lines of Rust: 6,501 (2,891 of them tests, by `tools/check_budget.py`). The ninth run wrote no line of Rust: the 26
  more than at the eighth run's tip are the Gate builder's door `tests/model_routing/held_first_caller.rs` and its
  module line, which came with the merge.
- `cargo check -p pack-model-routing` after a one-line edit: 0.5 s (load about 16 on 30 threads).
- `cargo test -p pack-model-routing`: 140 tests (88 of the crate, 52 through the base host in one binary): 139 pass
  and ONE IS RED, the Gate builder's door for a caller who is held first (the next part). `tools/test_change.py`:
  139 passed, 1 failed, in 11.2 s (build 7.8 s, run 3.4 s).

## What the ninth run found (the merge of landing 46; no line of the pack's code changed)
- THE DOOR FOR A CALLER WHO IS HELD FIRST STANDS, and it is the Gate builder's, not this pack's:
  `held_first_caller::a_caller_held_first_is_asked_once_and_the_yes_carries_the_hubs_own_walk_below_it`. A person let
  in with no role, given the powers of `model.generate`, `model.bind` and `model.attempt.free`, calls
  `model.generate`; the call is held for one ask, and the yes carries the hub's own walk below it. It came with
  landing 46 and was written against the hub as it landed.
- IT IS RED ON THIS BRANCH, and the fault is this branch's. As landed, an attempt made no nested call for its
  binding. Since the fifth mend run (its commit "keep an attempt's binding across a held fill", which the landed hub
  does not hold) an attempt binds through a nested `model.bind` of its own: the Gate keeps it, so an attempt that
  waited on a held fill decides as its first run did, and since the eighth run it reads its first run's moment
  from it. A walk's own `model.bind` is the first act of that verb under the yes, its rung's is the
  SECOND, and one yes covers each verb once in its run (the Gate's rule, not changed by landing 46). Read from the
  stored receipts after the yes: the walk's `model.bind` is applied, `model.attempt.free` waits, and the attempt's
  own `model.bind` is held behind a new ask. Measured once by hand, pinned by no test: the call is served after
  THREE yeses, each read from the receipts: the call; the attempt's own bind; then the filler's serve, which the
  attempt starts when it runs again after its bind's yes (an act that waited and runs again has no cover). After
  the third: one applied serve, one applied `model.attempt.free`, one applied `model.generate`, nothing refused. Nothing leaves without a yes; a caller who is held first is asked three times for one request.
- NOT MENDED, and the door is NOT changed: it reads no form this branch changed, and its promise is the ruling's.
  No mend inside the pack keeps every rule. (a) A rung that reads the rows as they stand, in place of a kept
  binding, takes back that mend: after a hold, an offer that began to rest would hand on to the next
  offer after the yes had sent a request. (b) A rung cannot take the walk's kept binding: the contract tells a body
  nothing of the act above it, and an input is no proof. (c) A verb of its own for the attempt's binding is a new
  published name, and `pack-tagging`'s Grant, which names `model.bind` for its inner calls, would not hold it.
  (d) Rungs that end when their fill is held, as landed, take back the ruling that a walk waits on its held fill.
  THE ROOT is the need MR-8 (`fill_outcome`, which starts nothing): an attempt that can read whether its own fill
  was started needs no kept binding of its own, and the chain of one attempt holds one act of each verb.
- STILL OPEN by the Gate's own page, whatever this pack does: a SECOND attempt of a walk (after a failure that hands
  on) is a second act of its verb and asks again under a caller who is held first.

## The three numbers at the eighth run's tip (measured on the builders' machine, after the merge of landing 45)
- Lines of Rust: 6,475 (2,864 of them tests, by `tools/check_budget.py`). The eighth run added 82 lines and took out
  55 in the source files (the form `Bound`, the deadline against the bind's moment and the guards of a run again;
  out: `notices_due`), and added 97 lines of tests and took out 33, over 9 files. No old line is newly ported: the
  deadline rule stands for the same old `ladder/sends.rs` check as before.
- `cargo check -p pack-model-routing` after a one-line edit: 1.3 s (load about 14 on 30 threads).
- `cargo test -p pack-model-routing`: 139 tests (88 of the crate, 51 through the base host in one binary); the door
  tests run in about 1.5 s. `tools/test_change.py`: 139 passed, 0 failed, in 4.5 s.

## The three numbers at the seventh run's tip (measured on the builders' machine, after the merge of landing 44)
- Lines of Rust: 6,384 (2,800 of them tests, by `tools/check_budget.py`). The seventh run added 152 lines and took
  out 65 in the source files (41 of the added lines are the exact readers and their unit test in `body/mod.rs`, 24
  the address rule), and added 364 lines of tests and took out 253 (214 of both are the eight cooldown doors moved to
  `tests/model_routing/gate/cooldown_doors.rs`), over 14 files. The bracket rule (`model_facts::is_ipv6`: a pack
  names no type of the network, so the address is parsed here) stands for the structural parse of old
  `dispatch_byoa/validate.rs` lines 50 to 65.
- `cargo check -p pack-model-routing` after a one-line edit: 0.6 s. The test build after an edit of the body: 2 to 10 s.
- `cargo test -p pack-model-routing`: 137 tests (89 of the crate, 48 through the base host in one binary); the door
  tests run in about 1.5 s. `tools/test_change.py`: 137 ok, 0 failed.

## The three numbers before it (under load 13 to 22 on 30 threads, at the fifth mend run's tip)
- Lines of Rust: 6,185 (2,660 of them tests, by `tools/check_budget.py`). The fifth mend run added 160 lines and took
  out 61 in the source files (about 28 of the added lines are a unit test inside `model_facts.rs`), and added 289
  lines of tests and took out 43, over 16 files. The host rule (28 lines with its comment) stands for the 32 lines of
  old `dispatch_byoa/validate.rs` that checked an endpoint. The old code this pack stands for is 51,413 lines, of
  which 13,423 are dropped and 18,930 belong to two other packs.
- `cargo check -p pack-model-routing` after a one-line edit: 0.9 s under load 13 (about 6 s under load 40 at the third
  run's tip); the test build after an edit of the body: about 9 s.
- `cargo test -p pack-model-routing`: 131 tests (87 of the crate, 44 through the base host in one binary); the door
  tests run in about 3 s. `tools/test_change.py`: 8 s; see the hand-in.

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
| 3 | local-only world: the first offer refused before a byte leaves, the second serves | PART. PASSED for a ROLE kept on this machine by its Setting, by the rows: its offers whose provider names a host are handed no request, and an offer here serves (the last section of this page). NOT PASSED, G35: the Gate binds no route, so that an offer whose provider names no host stays on this machine is its row's word; a test whose filler answers `route_refused` by its own script proves nothing of a route. When the Gate admits routes: assert no intent names the first host | `kept_here::a_role_kept_here_whose_offer_here_is_down_...`, `kept_here::the_answer_of_every_model_call_names_the_host_...` |
| 4 | an agent's own list narrows its attempts; `model.offers` shows it why and no other agent's list | PASSED (the seventh run), for a MEMBER's own list: the Owner gives her the two setting powers, her own device signs her set at her own place, her attempt outside the list is refused with no request, `model.offers` shows her why, her walk is served by her one model, and another member and the Owner are bound to both offers | `gate::a_member_whose_own_list_holds_one_model_is_refused_an_attempt_at_an_offer_outside_it_and_model_offers_shows_her_why_and_another_member_and_the_owner_are_bound_to_both_offers` |
| 5 | the paid attempt holds the quote before the request; a line at its cap refuses; unpaid; paid by use refused on the free verb | The Gate holds the input quote. A walk asks for the same bound that an attempt checks before sending. | `gate::paid::paid_attempt_holds_quote_settles_reported_usage_and_populates_receipt_cost`, `gate::paid::paid_by_use_offer_is_refused_on_free_attempt_and_underquoted_paid_attempt_sends_nothing`, `gate::paid::an_unkept_walk_passes_an_over_cap_offer_and_tries_the_plan` |
| 6 | `invalid_request` ends; `auth` and `empty` hand on; `cut_after_send` on the paid verb is not confirmed, nothing again | PART. PASSED for the three classes and for `cut_after_send` on offers that are not paid by use. ALSO NOT KNOWN, with nothing sent to a next offer: an answer over the bound, a terminal marked incomplete, and EVERY refusal of a filler's act but a word of the Gate from before the filler's entry, listed by name (`forms::FILL_REFUSED_BEFORE_ITS_ENTRY`, `FILL_ROUTE_REFUSED_BEFORE_ITS_ENTRY`): a filler's own word through the door, `secret.answer_withheld` and the rest by the rule's unit test. LIMIT, need MR-7: a word alone cannot tell a refusal at the door from the same word handed up by a filler's body. The paid verb: NOT PASSED, MW-1 | `gate::invalid_request_ends_the_call_...`, `gate::a_fillers_refusal_with_a_word_of_its_own_ends_the_call_as_not_confirmed_...`, `gate::an_answer_whose_terminal_is_marked_incomplete_...`, `gate::a_served_answer_over_the_bound_...`, `tests::only_a_refusal_of_the_gate_from_before_the_fillers_entry_hands_on_...` |
| 7 | a reply that does not fit its schema is asked again at most `model.schema.attempts` times, never at a third party | PART. THE RE-ASK HALF IS NOT PASSED, G35 (the lead's ruling, tightened): a provider's row with no host is no proof of where a fill goes, so until the Gate attests a route NO offer is asked again and NO parameter kept for an own server reaches a filler. PASSED through the door: one request and `model.schema_not_met` whatever the row says of itself, the kept parameter stripped; "never at a third party" holds for every offer. The rule of the re-ask stays as pure code, named for what it proves (`schema_fit::asks_again`: only over an attested route that is no third party's, at most the key's count). THE FIT IS FULL: `type`, `enum`, `required`, `properties`, `additionalProperties`, `items` at every depth; a schema with another keyword, or nested deeper than 64, is refused before any request; a nested misfit through the door is refused. The key at 0: a call with a schema is asked of no offer | `gate::while_no_route_is_attested_a_reply_that_does_not_fit_its_schema_is_not_asked_again_...`, `tests::a_reply_that_does_not_fit_is_asked_again_only_over_a_route_attested_...`, `tests::a_reply_is_held_to_its_schema_at_every_depth_...` |
| 8 | no part of a request or an answer in a row of this pack; the call off the record leaves no kept answer | PASSED (the erase half too, since the Gate answers G115: an erase takes a kept answer). No row of this pack holds a word of the request or the answer, before and after the erase of the offer's row (a scan of every stored row). FAIL CLOSED: the verbs off the record hand a request only to a filler that said in `describe` that the Gate keeps no answer of its entry (`SlotDescribed::serve_keeps_no_answer`, as its last report here has it); a filler whose normal answer IS kept is not called (`Unable::AnswerKept`, `model.answer_kept`), and the call off the record leaves the answer's words in no row at all. THE ERASE HALF: the call on the record read the offer's row it was served from, and the erase of that row takes the Gate's kept answers of the call and of its attempt: after it no stored row of the vault holds the answer's words (the test was turned round on the landing branch by the core's builder and asserts exactly that). LIMIT, open: the filler's word is its own, read at its last report (the core will read it from the filler's declaration). THE WINDOW OF AN ERASE, the core's order inside one tick (MR17-2), pinned as today's and NOT PASSED inside it (need MR18-1): between the Owner's confirm of the erase of a row a request is made from and the next tick the held fill's ask still stands; a yes given then is read by that tick before the erase is taken on, ONE request made from the row being erased leaves, and where the filler's entry keeps its answer a kept call of the Gate holds the answer's words AFTER the erase. From the first tick after the confirm no ask stands and nothing leaves | `gate::no_row_of_this_pack_holds_a_part_of_the_request_or_of_the_answer_and_a_call_of_model_generate_unkept_leaves_no_kept_answer_and_the_erase_of_the_offers_row_takes_the_gates_kept_answers_of_the_kept_twin`, `bound_row::today_a_yes_given_between_the_owners_confirm_of_an_erase_and_the_next_tick_sends_one_request_made_from_the_row_being_erased` (the window, as today's), `gate::a_call_off_the_record_is_not_handed_to_a_filler_whose_answer_is_kept_...` |
| 9 | no key byte in a row, receipt, intent or answer after a served paid call | NOT PASSED, G103 and MW-1: it needs a filler that sends a paid request with a kept login. This pack's rows hold the ids of a login and never a value; no test proves the sentence | none |

What every pack owes: `owed::installed_with_the_cores_verb_and_one_tick_...`; `owed::a_call_repeated_with_the_same_call_id_...`
(one request at the filler, before and after a close, a reopen and a tick); `owed::a_person_without_the_power_is_refused_...`
(the same place without the power; another place with it); sentence 8's scan for the erase.

## Paid attempts
The Gate holds the quote in micro-USD on the line of the place. A walk skips an unfunded rung,
but waits on a held one. `quote::required_quote` counts the input bytes, the applicable output
limit and media. A zero list price still needs Line's smallest positive hold. The attempt alone
states a cost: valid usage at the catalogue prices capped at the hold, the full hold as an
estimate for absent or contradictory usage, or zero for a known unbilled failure. An uncertain
failure states no cost and the Gate counts the full hold. The walk reports the serving attempt's
cost without settling again. `model.paid_not_carried` and `Unable::PaidNotCarried` remain declared
for compatibility.

### Earlier paid-path review (before quote settlement)
The paid path is CLOSED by the lead's ruling of the second mend run: a paid request cannot be sent and answered inside
its act today (MW-1, with MR-5 and MR-6). What stands: the two paid attempt verbs, declared with their money
(`Quote::Input`, the line of the place) and their forms; the word `model.paid_not_carried`; `Unable::PaidNotCarried`;
the pure modules `quote` and `cache_usage` with their tests; the key `model.when_unpaid` (declared, read by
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
  `forms::of_refused_fill`; a paid attempt must count its quote for such an end.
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
- HIGH 1, a refused fill. `forms::of_refused_fill` reads a closed list of the Gate's words from before the
  filler's entry (not sent, or a refused route for the scope's two); every other word is an end not known. A filler
  that knows nothing left ANSWERS a failure of the closed list; it does not refuse.
- HIGH 2 and 3, every fill is bound to a row (`BoundEnvelope::of_row`). THE CORE'S RULE DECIDES THE SHAPE: a fill is
  bound to a row the act's view gives at the version read, so an attempt cannot bind its fill to a row its own batch
  writes. Two rows therefore, each for one case. (a) An attempt that WAITS on a held filler (a direct call,
  `ends_when_held: false`) is bound to the OFFER'S OWN ROW: a put, a remove or the core's erase of the offer ends the
  held fill refused (`gate::the_offer_erased_or_changed_while_its_fill_is_held_...`: no request). (b) REPLACED BY THE
  FIFTH RUN (below): a walk's attempt did not wait and was bound to a row of a kind `model.fill`; that kind and its
  test are gone, the walk waits, and every fill is bound to its offer's row.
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

## What the fifth mend run changed (after the landing; the chief's order: the host rule, the held fill, the form)
- THE HOST RULE of `model.provider.put` (a hole a reader of `seat-endpoint` found). `check_provider` took any text as
  a host and as a base path, so a key could be stored in a row every act of the place reads (`user:token@h`,
  `h?key=..`, `h#..`). `model_facts::check_endpoint` carries the rule of old
  `crates/oneiron/src/dispatch_byoa/validate.rs` (`validate_endpoint`, read in this run; the old catalogue,
  `llm/manifest.rs` and `llm/registry.rs`, had no host check of its own): the host is a bare name or a bracketed
  address, then nothing or `:` and a port; the base path is empty or starts at a `/` (one that started otherwise would
  be read as part of the host once the two are joined) and holds no `?`, `#`, backslash, white space or control
  character; the two are at most 2,048 bytes (the old bound of the whole URL). The refusal is `model.row_invalid`; its
  text names the field and nothing of the value. Tests: `model_facts::tests::a_providers_host_is_a_bare_host_...`
  (every spelling; seen red with the call of the rule taken out) and the door
  `provider_host::a_provider_put_whose_host_holds_user_info_a_query_or_a_fragment_...` (a provider WITH a codec; no
  stored row and no kept answer holds the marker). THE SAME FAULT ELSEWHERE: looked for in every stored form; no other
  field is a part of an address (`codecs` and `wire_model` are names a filler sends in its request; the old rule for a
  model's slug was its bound and no control character, and the bound stands).
- THE BODY WAITS ON ITS HELD FILL (the chief's rulings of 10:17 and 10:33). A walk's attempt no longer ends done as a
  refused route while its filler's ask is open. The attempt answers `Answer::waiting_on` the held fill and the walk
  waits on the attempt (a wait two deep). After the yes the fill runs once, the attempt is handed its answer, and the
  walk, run again, finds its earlier attempts' kept answers and ends served. After the no the attempt hands the Gate's
  `gate.ask_denied` on as it is: the call ends refused, nothing was sent, no rest is counted. An attempt whose caller
  said it does not wait (`ends_when_held: true`) ends REFUSED, so the Gate ends the held fill and withdraws its ask.
  The kind `model.fill`, its key, the put of `model.bind` and the effect `model.rows` of that verb had no other use
  and are gone (`model.bind` writes no row again; a direct attempt at a place nobody bound at is no longer refused).
  Tests in `tests/model_routing/held_fill.rs`, each under the DEFAULT asking policy for a MEMBER who calls (the
  Owner's own call is not asked about; a caller that is itself held first is TAG-N10, under open): the yes (one
  request at each of two fillers, the receipt of the call that waited ends `model.served`, the answer is kept); the no;
  an attempt that does not wait, and a walk whose model's row is erased during the hold (no ask stands, no request);
  off the record one deep (handed once) and two deep (`model.not_confirmed` after one request). The test
  `gate::a_members_generate_is_refused_while_its_fillers_ask_is_open_...` pinned the way that is gone and is replaced
  by these.
- THE FORM CHANGE (the chief, asked by `seat-endpoint`): `Offer::outside_agent` at the end of the row and
  `Unable::OutsideAgent`, the eleventh variant, at the end. `Catalogue::unable` says it LAST, of an offer nothing else
  stops, so `model.bind`, every walk and `model.offers` pass a marked offer over with that reason, and an attempt
  reads that one reason as its leave to serve the offer it names. The field follows the ruling for a field added to a
  stored form (a default, left out when not set); because the same form is the input of `model.offer.put`, that verb
  reads bytes that end before the field as an offer that is not marked (`catalogue::read_offer`), so a caller's copy of
  the six fields still puts. Tests: `outside_agent::an_offer_marked_as_an_outside_agent_...`,
  `outside_agent::a_role_whose_one_offer_is_marked_...`, `tests::unable_has_eleven_variants_in_the_published_order_...`.
- AN ATTEMPT THAT WAITED DECIDES AS ITS FIRST RUN DID (the closing reading's MED, the binding half). The attempt took
  its binding from the rows as they stood at each run: an offer that began to rest, or left the binding, while its
  fill was held ended the attempt `model.offer_cooling` or `model.offer_not_bound` AFTER the yes had sent the request,
  and the answer was not read. The attempt's binding is now a nested `model.bind` of its own (still not its caller's
  word), which the Gate keeps with the attempt's act: the run again reads the same binding and then its fill's answer.
  When the kept binding is withheld (a row it read was erased since), the rows as they stand decide, as before. An
  offer's or a provider's row that has gone since is refused `model.offer_changed` and no longer indexes a map. Test:
  `held_fill::an_offer_that_began_to_rest_while_an_attempts_fill_was_held_...` (run against the attempt before the
  mend: it ended `model.offer_cooling` after the yes). COST: one more nested act for each attempt.
- SENTENCE 8 PASSES: the gate's table.

## What the eighth run changed (a second reader's reading of the seventh run: two MED and three LOW mended)
- MED, the attempt's order: an attempt whose kept binding is withheld RAN BEFORE, and it answered
  `model.offer_outside_agent` (a word a walk hands on for) for an offer marked during the hold, because that check
  stood before the guard. The guard stands FIRST now: such a run answers `model.not_confirmed` for a marked rung and
  for an offer the rows no longer bind. The reading was right for the rung itself (a walk of another pack that calls
  the attempt with `rung_of_walk`); the hub's OWN walk was not reached by it: its own kept binding is withheld by the
  same erase and it ends `model.not_confirmed` before any rung. Door:
  `held_fill::after_an_erase_of_a_row_the_binding_read_and_a_mark_on_the_rungs_offer_…` (the rung, and the walk).
- THE TWINS, looked for: every word the hub's walk hands on for (`model.offer_cooling`, `model.offer_outside_agent`,
  `model.answer_kept`, and a served failure of a hand-on class). The first two come from the binding: a KEPT binding
  decides as the first run did (the word was the first run's end, before any fill), a WITHHELD one is guarded as
  above. `model.answer_kept` was a twin: it reads the filler's report as it stands NOW, so a report that changed
  during the hold let a walk off the record try the next offer after the yes had sent this rung's request. On a run
  again it is `model.not_confirmed` now. So is the check of a raw parameter against the model's abilities (its
  served failure `Unsupported` ends the call and said "before the filler is called"). NO DOOR proves these two: no
  stand-in changes its report or a model's row during a hold without ending the held fill another way. A served
  failure comes from the fill's own outcome and is true.
- MED, the deadline (the lead's ruling: build it in the pack): `model.bind` answers a form of its own, `Bound { at,
  offers }`, the moment of the bind beside what `model.offers` shows (which keeps its shape). The Gate keeps the
  answer, so a run again is handed the first run's moment. (a) Past the deadline AT THAT MOMENT: the walk (before
  any attempt, which saves the attempt's bind) and a direct attempt end `model.failure.timeout`, and the word is
  true at every run: the first run ended there. Door: `gate::an_attempt_and_a_generate_already_past_the_calls_deadline_…`
  (no request). (b) A deadline that passed SINCE the bind marks a run again: the attempt asks for its fill first and
  serves the answer of the request the yes sent; a fill that has not run, or whose answer is not at hand, ends
  `model.not_confirmed`. Never a timeout after a fill may have been started, and no hand-on. Door:
  `held_fill::after_a_yes_that_comes_past_the_calls_deadline_the_generate_that_waited_is_served_…` (one request, none
  at the next offer). A run again whose binding is withheld has no moment: past the deadline it starts nothing and
  ends `model.not_confirmed`. A run again is read from the binding: withheld, or of an earlier moment than the run.
- WHAT THIS OVERTAKES in the seventh run's lines below: "a call whose deadline had passed before its first run also
  ends `model.not_confirmed`", "the walk holds no deadline of its own at its entry", and "MR-8 stands, and with it
  the word `model.not_confirmed` for a missed deadline". MR-8 is NARROWED (the pack's list of requests, its last
  line): only `CoreCalls::fill_outcome`, which starts nothing, is still asked. Asking the fill first cannot stand
  in for it where the pack cannot tell a fill that was started from one that was not: the two checks above (so
  their answer after a late or changed row is discarded, not served), a run again in the same millisecond as its
  bind (it reads as a first run), and an attempt that waited on its own held bind and runs again past the deadline.
- LOW: `model.here.report` withdrew against the capped set of fillers and deleted the row of a filler a provider
  still names past the bound, at every report; it withdraws against every named filler now and bounds the asks
  alone (door `gate::the_here_report_keeps_the_row_of_a_filler_a_providers_row_still_names_past_the_bound_on_its_asks`).
  NOT DONE: it does not say how many fillers it did not ask (`RowsChanged` holds two counts and is a published form).
- LOW: the filler's `SlotAnswer` is read in exactly its bytes (door `gate::a_fillers_answer_with_a_byte_after_its_form_…`).
- LOW: `model_facts::notices_due` and its test are dropped (no caller since the retire job left the declaration).

## What the seventh run changed (an outside reader's reading of the whole landed hub: 6 HIGH, 25 MED, 6 LOW)
The sixth run was cut by the host and left only the merge of landing 42. This run merged landing 43 first: no test of
the pack turned red by it (every verb is called at the place it writes to; the pack declares no outside request).
- HIGH 2, MENDED: a rung of a WALK is never served by an offer that is marked as an outside agent at the moment of
  that rung, whatever the walk's first binding listed. The core tells a body only THAT another body called it
  (`CoreCalls::called_by_a_body`), not which pack: so the walk says it in the attempt's own input, the last field
  `AttemptAsked::rung_of_walk`, left out of the bytes when not set (a caller's copy of the form from before it reads
  and writes as before; the hub reads exactly the old shape or the new one). The flag only narrows: a caller who sets
  it gains nothing. The attempt's own binding is of the moment of the rung; it refuses `model.offer_outside_agent` and
  the walk passes the offer over (`Unable::OutsideAgent`). A mark put on the offer whose OWN fill is held ends that
  fill by its bound row, as every change of the row does. Door: `held_fill::an_offer_marked_as_an_outside_agent_while_an_earlier_rung_waited_…`.
- HIGH 4, MENDED AS FAR AS THE CORE GOES (request MR-8, open): the hub never says "nothing is sent" for an act that
  may be a run after a wait. Looked for and not there: no page of the core after its fifteenth gives a body the
  outcome of the act it waited on, or tells it that it runs again; and an answer that waits commits NO batch (the
  Gate applies nothing of it), so no row of the hub's own can mark the first run. So: a missed deadline at an
  attempt's entry, and an offer's row, its provider's row or its codec that has gone (three checks a binding of the
  same run can never fail: they are met only after a wait), end `model.not_confirmed`, never a timeout or "the offer
  changed: nothing is sent"; an attempt whose kept binding is withheld knows that it ran before and ends the same
  way instead of naming a rest that would let a walk hand on; and the walk holds no deadline of its own at its entry
  (the deadline is held where a request would be STARTED, at each attempt's entry), so a walk that runs again reads
  what its attempt answered first. The walk hands on to no other offer after `model.not_confirmed`. THE COST, until
  MR-8: a call whose deadline had passed before its first run also ends `model.not_confirmed` (it was a timeout).
  (OVERTAKEN by the eighth run, above: a first run past its deadline is a timeout again, a late yes is served.)
- (MENDED by the tenth run with `fill_outcome`, at the head: the fill is asked for first and its answer is handed.
  The line as it stood:) STILL OPEN under HIGH 4, with MR-8: two checks of an attempt read rows as they stand at the run again and come
  BEFORE the fill's outcome: a filler's report that changed during the hold (`model.answer_kept`, after which a walk
  off the record tries the next offer) and a model's row that lost an ability the request's raw parameter needs
  (`model.failure.unsupported`). A request of another shape than the first run's is refused by the Gate itself
  (`gate.fill_changed`), which the hub reads as not confirmed.
- HIGH 5, NOT MENDED BY RULING (it waits for MR-7), checked and pinned: see MR-7 under "Open".
- HIGH 6, the callers' to take: one door in the published form (`outside_agent::a_list_with_one_able_offer_and_one_marked_offer_…`, the
  eleventh variant is byte 10) and the first line of the names.
- HIGH 1 and HIGH 3: the core's. Open with their ids: the Gate reads "keeps no answer" from the filler's declaration
  (line 3 of the chief's ruling, with MW-1), and CHAN-R9 (a held fill bound to more than the offer's row).
- MED, mended: sentence 4 PASSES for a member's own list (the table above). The declaration is true in the three
  places: `model.request_sent` is declared by the attempt verbs alone, and the kinds of call and `model.choose` name
  the walk they bind (`model.walk_bound`: the core refuses a write that names no effect, `pack.write_without_effect`);
  the job `model.retire.notify`, its verb and the keys `model.retire.every` and `model.retire.notice_days` LEFT the
  declaration and come back with MR-2 (a notice for a person); the key `model.when_unpaid` LEFT and comes back with
  the paid path (MW-1). The rests of an act group the clears and recoveries by offer once.
- LOW, mended: a provider's host in brackets is an IPv6 address by its structure (eight groups, one `::`, an IPv4 tail); every form is read
  in exactly its bytes, and the offer a caller puts in exactly its old shape or its new one; the yes door reads the
  answer under the outer call's id; the fillers of a report are told apart before the bound; the cooldown doors
  stand in a module of their own (`gate.rs` is 655 lines). LOW 35 (the entry list test compares two lists) stays open.
- AFTER LANDING 44 (the Gate's held acts in depth; merged at the end of this run, one test turned red and was turned
  round): (1) a call off the record that waited TWO DEEP is handed its answer: the unkept answer goes once to the
  attempt and once to the walk, and `model.generate.unkept` that waited ends SERVED after its one request, with its
  words in no row (`held_fill::off_the_record_an_attempt_that_waited_…_ends_served_…`); MR-5 and the rest of MR-6 are
  answered. A call off the record made AT THE DOOR that waited ends served and its caller cannot read the answer
  afterwards (nothing keeps it): a body that calls it and waits is handed it. (2) HIGH 4 is NOT whole yet: the
  landing names nothing new in the contract, so a body still cannot read its fill's outcome before its checks or
  learn that it runs again (MR-8 stands, and with it the word `model.not_confirmed` for a missed deadline). The
  landing's page says that one yes covers the first act of each verb of the held act's own chain, and that a second
  act of a verb (a fallback offer) asks again. NOT PROVED HERE, and one try against it: a door for a caller that is
  itself held first was tried with a person who holds the powers by a Grant and has no role; the call was held with
  one ask, and after the yes the hub's own `model.bind` asked again, and then `model.attempt.free` did. Whether the
  set-up or the cover is at fault is not known; nothing is pinned either way. NOT DONE, for a short run
  (overtaken: the Gate builder's door stands since landing 46; the ninth run's part, at the head).
  (3) THE BOUND FILL: every fill is bound to ONE row, the offer's own, as the attempt read it
  (`BoundEnvelope::of_row`): enough for a change, a mark, a remove or an erase of the offer. The fill NEEDS three
  to be whole (the offer's, its provider's and the model's rows: a route or a limit changed during the hold still
  leaves the old request to the yes): that is CHAN-R9, open.
- The reading's other MED lines were held against "Open" and "Not done" below: 16 were said before; 6 are added now,
  marked "(added by the seventh run)".

## Open: every MED line of the two readings that is not mended, one line each
Second reading (its line number):
- 9, sentence 1's receipt names no offer: G114's rest.
- 10, sentence 3 has no test: G35.
- 11, sentence 4 is proved for the Owner; an agent that signs its own slot under a Grant of the set-up power: not built.
- 12, 13, 14, sentences 5, 6 (paid) and 9: MW-1 and G103; the paid path stays closed.
- 15, PORT 1, the stop after a first shown part: needs an answer in parts (G42); no live part is advertised.
- 16, PORT 2, the locality ceiling of a role (FIX 5366): its lowest step alone is built, "this machine", by the rows
  (the Setting `model.roles.local_only`, the last section of this page). A ceiling at the owner's own server is not,
  and one that holds against a row that says too little belongs with attested routes (G35).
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
- 29, `model.retire.notify` answered zero changes and told nobody: the seventh run took the job, its verb and its two
  keys OUT of the declaration; they come back with MR-2.
  Under MR-2 (the eighth run): the rule of which notices are due, `model_facts::notices_due`, had no caller and is dropped with its test; it is about 20 lines to write again when a notice can be left.
- 30, `model.agent.models` is `NotComparable`.
- 31, `model.here.every` is the vault's, with no start or stop trigger.
- 32, no `model.agent.compaction_model`.
- 34, a rest's key has no machine: MR-1.
- 35, `memory.index.embedder` is not filled: MR-3.
- 36, an offer's row has no field for terms.
- 37, two calls can both be an offer's probe while the first filler waits: G213.
- THE BOUND FILL (the closing reading's second line; the core's CHAN-R9, an envelope of more than one row): a held fill
  is bound to its offer's row alone. A put of the PROVIDER'S row (host, base path, login, filler), of the MODEL'S row or
  of a nearer OFFER row during the hold changes none of it: the request made before is still sent at the yes. (The
  ERASE of any row the attempt read does end the held fill: the Gate's own rule.) No one-row way round it is built.
- THE REST OF MR-6: a call off the record whose filler asks first is sent once and its caller is told
  `model.not_confirmed` (nothing is handed over two deep): `held_fill::off_the_record_...`.
- A CALLER WHO IS HELD FIRST (a person with powers and no role; a pack's job under the default asking policy): the
  door stands since landing 46 and is the Gate builder's (`held_first_caller::a_caller_held_first_is_asked_once_...`).
  GREEN SINCE THE TENTH RUN: the attempt makes no nested call and ONE yes serves the call (at the head). Open by
  the Gate's own page: a second attempt after a failover asks again.
- (MENDED by the tenth run: the fill is asked for FIRST, at the head. The line as it stood:) AN ATTEMPT THAT WAITED RUNS ITS OTHER CHECKS AGAIN BEFORE IT READS ITS FILL'S ANSWER (the rest of the closing
  reading's MED; the binding half is mended, above). Still so: the call's deadline that passed during the hold ends the
  attempt as a timeout after the yes sent the request (a filler is handed the deadline and may refuse to send); the
  filler's report that changed, or the provider's row removed, ends it refused. A body cannot tell a run again from a
  first run before it calls the port, and the Gate has no read of a held act's outcome yet.
- MR-7 (a filler's own refusal after its request left reads as not sent or as a refused route when its word is one of
  the nine) and THE FILLER'S OWN WORD for a call off the record (sentence 8's limit) stay open as they were.
  WHAT CAN HAPPEN TODAY (checked in the core at the seventh run): the Gate hands the refusal of a filler's body on as
  it is, so a filler's BODY can answer a word of the door-only list and the walk then tries the next offer although the
  entry ran (pinned as today's behaviour by `gate::today_a_fillers_body_that_answers_a_word_of_the_gates_door_list_…`, which MR-7 turns round).
  No money moves twice by it: the paid path refuses before anything is sent, until MW-1.
- MR-8: ANSWERED by the core (landing 58, `CoreCalls::fill_outcome`) and in use since the tenth run (at the head).
- MR-9 (filed by the tenth run): the kept answer of the fill an act started, without the request it was started
  with. Until then an attempt whose provider's or model's row changed during the hold, at a filler whose entry
  read a row, ends `model.not_confirmed` after its request left (no hand-on, nothing sent again).
- (added by the seventh run) old `llm/manifest.rs` lines 79 to 103: distinct narrower route variants and a separate
  extraction family are not carried; a season may bind the extraction role and a generative role to one model. A later piece.
- (added by the seventh run) old `oneiron-model/src/llm/protocol.rs` lines 62 to 89: a call carries no provider
  options (the request's map is empty), so the old check of route selectors inside them has nothing to hold. A later piece.
- (added by the seventh run) old `models/offer.rs` lines 38 to 55 and 80 to 88: a proved peer and a supervised local
  channel are not told from an unproved remote; `Locality::OwnServer` is never answered. G35.
- (added by the seventh run) old `models/cooldown/offer_core.rs` line 189: a spent prepaid account parks the first
  64 sibling offers of the provider, not the account itself; a later sibling stays eligible. A later piece (one row an account).
- (added by the seventh run) old `models/launch_price.rs` lines 89 to 133: no quote is derived from the offer's frozen
  prices before a send (the helpers in `quote.rs` have no caller). MW-1, with the paid path.
- (added by the seventh run) the season in force is looked up by its exact name (`latest`), while the model pack's
  reader names a season `name@version`: nothing joins the two. A later piece, with the season shipped at install.
- CLOSED by the fifth run: "a refused walk leaves the filler's ask open". No walk and no attempt ends while its
  filler's ask stays open: the walk waits, and an attempt that does not wait ends refused, which withdraws the ask.
First reading (its MED lines the earlier runs left): a member's own list (as 11); no season shipped (as 28); a timed
wait until a reset (as 21); the first shown part (as 15); the locality ceiling (as 16); score snapshots (as 17); the
tag's forms (as 18); health kept apart from limits in one row (PORT 6); cache warmth (as 24); the model pack's reader
(as 25); the keys' compare rules and the wait-clearing hook of `model.roles` (as 30, 31); `model.choose` is no typed
decision of the core (G9); a refusal of an inner act is not replayed for a walk that runs again.
LOW lines open: 39 (the entry list test compares two lists), 42 and 43
(`with_probe_out`, `after_cancelled`, `quote`, `cache_usage`, `cache_warmth` have no caller), 44 (the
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
  with their numbered fixes. (`role_binding::kept_on_device` stood here too; it is called since the Setting
  `model.roles.local_only`, the last section of this page.) Wiring the first needs a row for an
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
| One deadline for a call (`ladder/call_deadline.rs`, `rung_hours.rs`, `outbound_wait.rs`) | 516 | `call_deadline.rs`: 76 | DONE by group A. Not kept: the old second kind of deadline (a rest past it as a rate refusal); hours with minutes and an offset; whether an offer's hours are open and the walk's order by them (no code called them: `hours_named` alone stays). The spine calls `of_caller`, `expired`, `wait_for`; hours of an offer have no field on its row |
| Who served, on the receipt | 226 | `forms::ServedBy`, in the answer; the receipt ends in `model.served` | DONE as far as a receipt carries it: a word |
| Kept on the device | 136 | `role_binding::kept_here`, `role_binding::kept_on_device`, called by `Act::binding` | PART: a ROLE is kept here by the Setting `model.roles.local_only`, by the rows (the last section of this page). Not built: a CALL that says of itself that it stays here; a route the Gate attests (G35) |
| The free route to an own server (`llm/run_admission/host.rs`: a keyless offer, its route and origin bound by the host) | 494 | a `model.provider` row with a host and no login, a free offer, the Setting `model.roles` | DONE as rows: `own_server::a_provider_row_that_names_an_own_server_...` routes `model.generate` to it through one wire with no key and no cost. Not kept: the old host account's allocations, residents and payer (money is the core's line), the `offer_id` of model and place (the offer's name is the id) |
| The quote and the usage read back (`launch_price.rs`, `token_ratio.rs`, `cache_usage.rs`) | 739 | `quote.rs`, `cache_usage.rs`: 109 | PART: the quote is every token at the highest rate, rounded up once; cached tokens are lines of their own; usage that cannot be true is counted by its quote. Not kept: the estimate of a request's tokens from its bytes (no code called it; to be built with the paid path, MW-1); a local worker's own evidence (a filler's); the provider's counting calls; the two calibration passages |
| The cache warmth hint (`ladder/cache_warmth.rs`) | 576 | `cache_warmth.rs`: 124 | DONE by group A as rules; NOT CALLED by the spine: no row keeps an observation. Not kept: the model, parameters and reply format in the fingerprint; the single marked block; the order that puts a warm offer first (no code called it) |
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
Every row of this pack is a catalogue fact, a filler's report or an offer's rest: names, numbers and moments, no word
of a request or an answer, no address, no person's name. No erase reaches them and none needs to. The words of an
answer are kept by the Gate for a repeat of `model.generate` (G115); `model.generate.unkept` and its two attempt
twins keep none. A FILLER must say `answer_not_kept` on its entry for `model.slot.serve`: otherwise its own kept
answer holds the model's words.
SINCE THE TWENTY-SECOND RUN one kind holds a model's id beside counts: `model.heal` (replies healed, repairs, the
moment of the last; never a word of a reply). The remove of the model's row takes it (`model.model.remove`); the
CORE'S ERASE of the model's row leaves it today, holding the model's id, until need MR-HEAL-ERASE
(`heals::today_the_cores_erase_of_a_models_row_leaves_its_heal_count_…`).

## Not done, each with its reason
- Of the ported rules, the spine does not call yet: the cache warmth hint, the model pack's reader, the hours of an
  offer. Each is one line in the table above.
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
  of policy defaults that was not read in this run. Its ceiling on both (31 days) is gone: a rest is at least one
  second and as long as the Owner sets. Its third value, the longest a call waits for a resting chain (at most one
  hour), has no key here: a body cannot wait.
- Lists read from a Setting or a row are cut at the bounds of `forms::bounds` without a refusal; a name or a call
  over a bound is refused with `model.over_bound`, which names the number.

## The names other packs lean on
- SINCE THE TWENTY-SECOND RUN (version 0.2.0): `model.heal.report` (a write; `forms::HealReport { model: String,
  repairs: u32 }` in, `forms::HealCount { model, replies: u64, repairs: u64, last_at: Option<Moment> }` out) and
  `model.heal.count` (a read; `forms::Named` in, `HealCount` out). SINCE THE TWENTY-THIRD RUN only `model.heal.count`
  is in the MEMBER preset: `model.heal.report` is a power a seat's Grant names (agent-loop asks it); a person's
  report under a power given by name is held for the Owner's yes today. The power is the verb's own name. Refusals: `model.no_such_row` (no model of the id in force here, or not shown),
  `model.no_repair`, `model.over_bound`, `model.unreadable`. The kind `model.heal`.
- SINCE THE TWELFTH RUN: the kind `model.fill` (the fill turn of a place, key = the place's postcard bytes), which a
  caller that can be held first names in `ActInput::binds`; `forms::Offer` with six fields and `forms::AttemptAsked`
  with four, as landed, which other packs write in full; `forms::OfferRow` and `forms::RungAsked`, the two forms
  with a mark at their end.
- The port `model.slot`: `model.slot.serve` (`forms::SlotRequest` in, `forms::SlotAnswer` out) and
  `model.slot.describe` (`()` in, `forms::SlotDescribed` out), both inside the vault, one filler a call, named by the
  `filler` of the offer's provider row. `tests/model_routing/fillers.rs` is the smallest filler that works.
- The kinds of call `model.generate`, `model.embed`, `model.rerank`, `model.tag`, `model.score`,
  `model.transcribe`, `model.speak`, `model.image` and the three off the record (`model.generate.unkept`,
  `model.transcribe.unkept`, `model.speak.unkept`): `forms::CallAsked` in,
  `forms::CallAnsweredWithHost` out: the five fields of `forms::CallAnswered`, which other packs read and write in
  full, then the host the call ran at. `model.offers`, `model.choose`, the four attempt verbs, the catalogue's puts.
- Every form is postcard; JSON travels as text. A form another pack sends or reads stands in a crate of its own, which
  this pack publishes and names again in `forms`: the port's in `forms-model-slot`; a call's, an attempt's and the
  offers' in `forms-model-call`. A filler or a caller names that crate and spells none of them. A field added to a form
  is added at its END (postcard has no default for a field that is not there), and a pack that writes the form in full
  or takes it apart does not build until it says the field.
- The third mend run's names (the bound fill and `AttemptAsked::ends_when_held`, the contract of the verbs off the
  record `SlotDescribed::serve_keeps_no_answer`, the port's new fields, no privilege on this machine, the closed list
  of the Gate's words for a refused fill) are written whole in the run's `NAMES.md`.
- Stand-ins: none of an outside service; the two test fillers ANSWER INSIDE THE VAULT, which is as a filler of a
  free offer answers (a read outside, inside the act) and NOT as a filler of a paid offer can answer today (MW-1). This pack makes no request outside the vault; the two test fillers answer
  the port's own forms.

## The fourteenth run (a mend run after landing 70): what changed and why

FIRST, the branch against the core as it landed. Runs 13 to 13c were made for a core branch that did not land.
Everything outside this folder is the landed tree's again. Of this pack's own commits of those runs: the catalogue
put that put a place's FIRST fill turn is taken out (it was written so that a named turn stood at the ask; the landed
core asks a caller once without it); the door "asked a second time where no turn stands" now says "asked once"; the
door at the depth a pack calls the hub at now says "two yeses, one request" (it said three); the needs MR-11 and
MR13C-1 stay in the list as built by the core.
The notes' section of the thirteenth run is taken out: it described that unlanded state (a second ask for a calling
pack, a first turn put by the catalogue's verbs). One line of it is still true and is kept here: the fill turn's row
holds no person's content and no word of a request; its key is the place's encoding and its body the id of the act
that last put it.

1. WHAT A FILL IS BOUND TO (the second reading of run 12, MED: a regression on a vault with two machines). Run 12
   bound every rung's fill to the place's fill turn, a row of one machine, so that a caller held first could name it.
   An offer changed, removed or marked as an outside agent on ANOTHER machine then no longer ended a fill held here:
   the yes sent the request under the old offer. Now the body reads the binds of its own call from the frame
   (`ActInput::binds`): only an attempt whose call NAMED the turn binds its fill to it (the walk hands the name on to
   its rungs); every other fill is bound to the offer's own row, which travels. WHAT IT COSTS, both said in the names
   page and pinned by doors named as today's, both closed by the need MR-10 (rows that only END a held fill):
   (a) a fill bound to the turn is not ended by a change from another machine; (b) a fill bound to the offer's row is
   not ended by a change of the provider's or the model's row or by a filler's report that says something else (the
   first reading's HIGH 3 is open again for a call that named no turn; it holds for a call that named one, on one
   machine). The reader's first way (the kind `model.fill` travels) was not taken: the lead ruled the second way first,
   and a body IS told its call's binds.
   A marked rung whose fill the Gate dropped now reads the drop by its word (`model.offer_changed`: nothing left); it
   said `model.not_confirmed` before, also where nothing had left.
2. THE WALK'S WORD (the reading's LOW; the lead's word). A rung that ended `model.offer_changed` sent nothing. The
   walk passes that offer over as `Failed(NotSent)` and tries the next, as for an offer that rests; with no offer left
   and no failed request it ends `model.offer_changed`. NOT DONE, the need MR-12: after a REMOVE or an erase of a row
   the binding read, the walk's kept binding is not at hand when it runs again, it cannot tell what its rungs did, and
   it ends `model.not_confirmed` though nothing was sent. The door pins it as today's.
3. TWO VERBS OFF THE RECORD for the voice pack: `model.transcribe.unkept` and `model.speak.unkept`, the forms of their
   kept twins, the rule of `model.generate.unkept` (`verbs::UNKEPT_CALLS`).
4. THE MARKED RUNG. A rung whose offer was marked while it waited and whose fill's outcome is known ends
   `model.offer_outside_agent` (the word the forms have), not `model.not_confirmed`: its answer is still not taken,
   and the walk passes the offer over and tries the next. Done and not at hand: still not confirmed.
5. A NAMED VOICE STAYS AT ITS PROVIDER. The walk asks only offers of the voice's provider: the one the voice names
   (`<provider>/<voice>`, read as a provider only when a provider's row of that name is in force; the filler is
   handed `<voice>`), or, for a voice that names none, the provider of the first offer asked. New word
   `model.voice_not_served`. CHOICE[voice-provider-in-the-name]: no field could be added to the call's form, and the
   hub holds no row that says which provider a voice is of, so the provider is read from the voice's name. What it
   costs: a voice whose own name holds a `/` and whose first part is the name of a provider's row is read as that
   provider's; an offer of another provider that was not asked is not listed among those passed over (no variant
   could be added). A voice that names no provider is safe against a failover inside the walk, but which provider is
   first is the binding's to say: the caller that needs its own provider names it.

The numbers of this run, on the builders' machine: 113 lines of Rust added and 37 taken out under `src/` (comments
counted), 297 added and 74 taken out under `tests/`; no old code ported. 88 tests in the crate and 68 doors
(`tests/model_routing`, one binary, about 5 s). Files opened outside this folder: 12 (the contract's `body.rs`; the
set-up's `second_machine.rs`, `people.rs`, `vault.rs` and `lib.rs`; the page of landing 70; the names pages of
`voice`, `agent-voices` and this pack; three hand-in pages of the voice pack's runs).

## Files opened outside this folder
The seventh run opened 13: the contract's `body.rs`; the Gate's `call.rs`, `call/waiting.rs`, `call/nested.rs`,
`commit.rs`, `commit/call_key.rs` and `kinds.rs` (whether an answer that waits commits a batch, how a refusal of a
body is handed on, the kept answer of a call); the set-up's `vault.rs`, `lib.rs` and its test of a signed set at a
place; the schedule's declaration; and of the old tree `dispatch_byoa/validate.rs`.
About 45: the guide, the two living packs' declarations, the example packs of a port between packs, the contract's
`body.rs`, `declaration.rs` and `outside.rs`, the set-up's `vault.rs`, `lib.rs`, `people.rs` and notes, one test of
the Gate (a line of a place), and about 25 files of the old tree.
The fifth mend run opened 14 more: the set-up's `vault.rs` and `lib.rs`; the contract's `body.rs` and `outside.rs`;
the Gate's `call/nested.rs`, `call/held.rs` and `tick.rs` (for the ids of a nested call and the word of a no); the
ask's reply in `core-checkin`; the stored form's reader and the row store in `core-rows`; one test of `pack-tagging`
(how an ask is answered with a no) and one form of `pack-commitments` (a field added to a stored form); and of the old
tree `dispatch_byoa/validate.rs` and `connector.rs`, `llm/manifest.rs` and `llm/registry.rs`.

## The sixteenth run (a mend run of the second reading of the fourteenth run, after landing 93): what changed and why
- THE NUMBERS (measured on the builders' machine): 7,305 lines of Rust, 3,482 of them tests (`tools/check_budget.py`).
  The run added 51 lines of code and took out 40, added 79 lines of tests and took out 74. No old line is newly
  ported. `cargo check -p pack-model-routing` after a one-line edit: 4.2 s (load about 13 on 30 threads).
  `cargo test -p pack-model-routing`: 155 tests (88 of the crate, 67 through the base host in one binary), all pass,
  4.4 s to 16.8 s by the load.
- WHAT A FILL IS BOUND TO (the reading's new HIGH, and the first reading's H3). An envelope holds ONE row. The
  fourteenth run bound the fill of a call that named no turn to the offer's own row; on one machine that lost a mark
  of the same offer put at an inner place (another key) and every change of the provider's or the model's row. Now a
  fill is bound to the place's FILL TURN wherever one stands, whether the call named it or not: every catalogue verb
  of the machine puts the turn again at its place and inside it. Only where no turn stands (an attempt of a caller's
  own where no walk bound before) is it bound to the offer's row. WHAT THIS COSTS: the turn is one machine's, so a
  change that arrives from another machine no longer ends the held fill of a call that named no turn (the
  fourteenth run's door of two machines is today's pin again, for both kinds of call). The turn AND the rows that
  travel cannot both be bound while an envelope holds one row: the need MR-10 (rows that only end a held fill), or
  an envelope of more than one row.
- NOT BUILT, AND WHY: the pack hearing its own kinds (`model.offer`, `model.provider`, `model.model`) and putting the
  turns again when a row arrives from another machine. It would close the gap on the home machine with no change of
  the core. Its costs are not measured: the entry that hears runs at a tick, after the change (a yes given before
  that tick still sends), it runs on the home machine alone, and a change this machine's own verb made is heard too,
  so a fill held between that change and the tick would be ended though its request is made from the rows as they
  stand (told apart only by the rows' moments). A next run measures it or leaves it to MR-10.
- A VOICE (two MED). The walk chooses its rungs from the binding it kept and from nothing else. A voice written
  `<provider>/<voice>` goes to the able offers of that provider or ends `model.voice_not_served`; a first part that
  is the provider of no able offer of the binding is no longer read as a voice with no provider. A voice with no `/`
  is of the provider of the role's first bound offer; the kept binding does not hold the order across able and
  resting offers, so where ANY offer of the role rests at the bind such a call ends `model.voice_not_served` with
  nothing sent. This refuses more than the rule asks (a resting offer that came AFTER the first able one refuses
  too): exact once `Bound` carries the first bound offer's provider, a change of a published form that this run did
  not make. When every offer of the voice's provider failed, the call ends with the same word and names the last
  failure in its text. `Catalogue::voice_of` is gone: no row is read for a voice.
- THE RECORD OF A MARKED OFFER (MED). `Unable::OutsideAgent` in a walk's record can stand for an offer a request left
  for, whose answer was not taken (reached only through the two-machine gap now). No variant was added; the
  variant's doc says what it can mean. `FailureClass::CutAfterSend` was read for this case and not used: it says
  that whether the request was served is not known, which is untrue of an answered fill, and the walk ends a call on
  it instead of handing on.
- NOT DONE IN THIS RUN: the one ask of a pack's job whose DIRECT attempt names a turn that does not stand, and the
  held call that names an absent turn and is ended by the walk's first put of it. The cause of the first, read in
  the code: where no turn stands the attempt binds its fill to the offer's row, which the held call did not name.
  A row that is absent cannot be bound (an envelope names a version). The way that needs no core: the caller calls
  `model.bind` once, outside its held call, so that the turn stands at its ask. Not proven by a door.
- THE WORD AN ATTEMPT WAS TOLD. A caller met `model.not_confirmed` after a fill whose FIRST call was refused with a
  word outside the lists of refusals from before a filler's entry (`forms::of_refused_fill`). The walk dropped
  that word; its text now ends "(the attempt was told: ...)". No word was added to the lists: a word enters them only
  with a door that proves it comes before anything is handed to the filler. That door is not built.
- THE DOOR OF ROWS CHANGED IN A HOLD proves the offer's, the provider's and the model's row.
- PUTS AGAIN (landing 79): no row of this pack is put with a source; the turn, the cooldown rows and the here rows
  are put again with none. `CoreCalls::inner_outcome` (the need MR-12, built by the core): not taken up in this
  run; the door that pins the walk's `model.not_confirmed` after a removed row stands as it was.
- Files opened outside this folder in this run: 5 (`core/core-pack-api/src/body.rs`, `core/core-gate/src/call.rs`,
  `core/core-gate/src/call/held.rs`, `packs/GUIDE.md`, `tools/test_change.py`).

## The seventeenth run (a mend run of the second reading of the sixteenth run, after landing 96): what changed and why
The numbers, measured on the builders' machine: 47 lines of code added and 29 taken out (`src/body/walk.rs`,
`src/body/catalogue.rs`, `src/role_binding.rs`, `src/forms.rs`), 117 lines of tests added and 3 taken out (five doors);
no old line is newly ported. `cargo test -p pack-model-routing`: 160 tests (88 of the crate, 72 through the base host
in one binary), all pass.
- THE CORE'S ERASE WHERE THE PLACE'S TURN STANDS (the reading's HIGH): NOT A FAULT at this tip, and nothing is mended.
  The reading (a static one) said that an erase of an offer's, a provider's or a model's row no longer ends a held
  fill once the fill is bound to the place's turn. The door says otherwise:
  `bound_row::the_cores_erase_of_an_offers_a_providers_or_a_models_row_ends_a_fill_held_on_the_places_turn_at_the_erases_own_tick_and_no_request_leaves`
  erases each of the three rows under a walk's rung and under an attempt of a caller's own made after a bind put the
  turn (so the fill IS bound to the turn in all six cases), and finds at the FIRST tick after the Owner's confirm the
  row gone and the fill's ask withdrawn; no request leaves. The Gate ends a held act whose chain READ a row that is
  erased, whatever row its envelope names, and the attempt reads the three rows before it asks for its fill. The door
  was green before any change of the body. NOT BUILT, for that reason: a hearing of the pack's own kinds that puts
  the turns again. It would add a job, a verb and a power, and it would end fills started AFTER the erase from the
  rows as they stand, to close a gap the Gate already closes. The sentence in `src/body/attempt.rs` on what a fill is
  bound to stands as it is: it speaks of the verbs of this machine, and the erase is the Gate's own rule.
  SEEN ONCE (PINNED SINCE by the eighteenth run, below): with the erase confirmed and the fill's yes given with NO tick between the two, the ticks
  that follow send the request (one request) and the call ends `model.not_confirmed`. Whether the erase was already
  taken on when the yes was read was not looked at: it is the core's order of one tick, not a rule of this pack.
  ALSO SEEN: under a walk the call that waited ends `model.not_confirmed` ("its binding is not at hand") though
  nothing left; under an attempt of a caller's own it ends `model.offer_changed`. The walk's word is the open line
  of MR-12 below.
- `CoreCalls::inner_outcome` (MR-12) IS NOT TAKEN UP, and why: a walk whose kept binding is withheld (a row the bind
  read was erased or removed) does not know the offers of the rungs it called, because each rung's input is made
  from that binding. It has no input to ask the outcome of a rung with. A binding made again from the rows as they
  stand can name other offers, and a miss would then read as "no rung was started": untrue. The walk goes on ending
  `model.not_confirmed` there, and the door that pins it stands.
- A VOICE THAT NAMES NO PROVIDER (the reading's two MED, mended together by the ruling). It is a voice of the provider
  of the role's FIRST bound offer, able or passed over for whatever this machine says of it (paid by use, resting,
  not ready here, retired, marked as an outside agent). `Bound`, the kept answer of `model.bind`, keeps that provider
  as a field at its END (`first_provider`, left out of the bytes when it is not known; an answer kept from before
  the field reads as before, and such a voice is then refused). The role's first bound offer is the first one the
  rows can bind for this kind of call and this caller, or an offer with no row that the role lists before it (then
  nothing says whose it is, and such a voice is refused). The walk hands the call to the able offers of that one
  provider. Where it has none the call ends with nothing sent to any provider; another provider's offer that rests
  refuses nothing. This replaces the sixteenth run's "refused where ANY offer of the role rests" above. No other
  pack reads `Bound` (looked for in every pack's sources). Doors in `tests/model_routing/voice.rs`, both red before:
  the first bound offer paid by use and the next provider able (the voice and the words were sent there); the first
  bound offer able and another provider's fallback resting (the call was refused).
- THE WORD OF A VOICE'S CALL (the reading's LOW). `model.voice_not_served` says one thing only: the voice kept the
  call from an offer of ANOTHER provider that could have been asked. Where it kept the call from none, the call ends
  as any call no offer served, judged by the passed offers of the voice's own provider alone (`model.all_cooling`
  with the moment the first is back, or the class's own word). Door, red before: one provider, rate limited, for a
  bare voice and for one written with its provider. LIMIT: the offers of the voice's provider are told from the
  rows as they stand when the call ends (a passed offer whose row went since is left out of that judgement).
- THE ATTEMPT OF A CALLER HELD FIRST (the reading's last LOW): the door
  `held_first_caller::an_attempt_of_a_caller_held_first_made_after_a_bind_names_the_places_turn_and_its_one_yes_carries_the_fill`
  proves the state where a bind put the turn: one ask, one request. Where NO turn stands, such an attempt's fill is
  bound to the offer's own row, which the call did not name: not changed, and not proved by a door.
- Files opened outside this folder in this run: 8 (`packs/GUIDE.md`, `core/core-pack-api/src/body.rs`,
  `proofs/proofs-host/src/vault.rs`, `proofs/proofs-host/src/lib.rs`,
  `proofs/proofs-host/tests/example_packs/labels.rs`, two files of `packs/pack-call-volume/src/` and
  `packs/pack-typed-judgments/src/model_forms.rs`).

## The eighteenth run (a short mend run of the second reading of the seventeenth run, after landing 100): what changed and why
The numbers, measured on the builders' machine: 23 lines of code added and 7 taken out (`src/body/walk.rs`,
`src/role_binding.rs`), 107 lines of tests added and 12 taken out (three doors, one unit test, one unit test that
reads one field more, a second offer of one provider in the test set-up); no old line is newly ported.
`cargo test -p pack-model-routing`: 164 tests (89 of the crate, 75 through the base host in one binary), all pass, in
about 27 s on a loaded machine; `cargo check -p pack-model-routing` after a touch of `src/lib.rs`: under 1 s. Files
opened outside this folder in this run: 1 (`proofs/proofs-host/src/vault.rs`). One new need of the core: MR18-1.
- A VOICE THAT NAMES NO PROVIDER IS HANDED ON ONLY WHERE THE HUB AND THE CALLER AGREE (the reading's HIGH; this
  replaces "the walk hands the call to the able offers of that one provider" of the seventeenth run above). The
  role's first bound offer is the first one the ROWS bind, able or not on this machine; a caller that reads
  `model.offers` checks the first offer that CAN BE ASKED. With a role [A1 paid by use, B1, A2] the two differ: the
  caller saw B first and sent B's voice with no provider, and the walk took it as A's, passed B1 and handed B's voice
  id and the words to speak to A2. Now the walk hands such a voice on only when the provider of the role's first
  bound offer (`Bound::first_provider`) is also the provider of the first able offer of the kept binding, and only
  to the able offers of that provider; where they differ the call ends `model.voice_not_served` with NOTHING sent.
  The test set-up gains a second offer of one provider. Door, red before (the call was served by A2):
  `voice::a_voice_that_names_no_provider_never_reaches_a_second_offer_of_the_first_bound_offers_provider_when_the_first_offer_that_can_be_asked_is_another_providers`.
  The other half, pinned: `voice::a_voice_that_names_no_provider_is_served_by_the_next_offer_of_the_same_provider_when_the_roles_first_bound_offer_is_paid_by_use`
  (the role [A1 paid by use, A2, B1]: A2 serves, B1 is asked nothing). The same fault was looked for elsewhere: the
  walk is the one place that picks an offer for a voice; an attempt a caller makes itself names its offer, and a
  voice written with a provider is held against that offer's provider there.
- EXACTLY WHEN A VOICE THAT NAMES NO PROVIDER IS REFUSED NOW (the reading's first MED; nothing more is built for it):
  1. the role's first bound offer is ANOTHER PROVIDER'S than the first offer that can be asked: `model.voice_not_served`,
     nothing sent to any offer. This is the case of a role whose first listed offer is paid by use (every such offer
     is passed over today), rests, is not ready here, is retired or is marked as an outside agent, while the next
     offer that can be asked is another provider's. It holds also where a caller checked that the first able offer
     is its voice's provider: a bare voice does not tell the hub so. In a real vault a paid offer that leads the
     role for speaking silences every bare voice this way;
  2. the binding does not say whose the role's first bound offer is (the role lists an offer with no row before
     it, or the binding was kept from before the field): `model.voice_not_served`, nothing sent;
  3. the two agree, every able offer of that provider was asked and failed, and another provider's able offer was
     not asked because of the voice: `model.voice_not_served`, with the last failure in its text.
  NOT refused with that word: no offer of the role can be asked at all (the call ends as any call no offer served,
  with the word of a rest and its moment), and the first bound offer cannot serve while the next able offer is of
  the SAME provider (that offer serves).
  A CALLER THAT WANTS NO REFUSAL OF THIS KIND WRITES `<provider>/<voice>`: the walk then asks the able offers of the
  named provider wherever they stand in the role. The voice pack holds the provider of each voice it binds and
  writes bare ids today; its change waits for the next wave and must land with this branch.

- THE WINDOW BETWEEN THE CONFIRM OF AN ERASE AND THE NEXT TICK (the reading's second MED; the line MR17-2). The
  seventeenth run's hand-in said there is no window; its own notes had seen one. It is pinned now as TODAY'S, not as
  a promise: `bound_row::today_a_yes_given_between_the_owners_confirm_of_an_erase_and_the_next_tick_sends_one_request_made_from_the_row_being_erased`.
  The Owner confirms the erase of the offer's row while a rung's fill is held; before any tick the fill's ask still
  stands, and the yes is given. The ticks that follow: 1 request at the filler, made from the row being erased; the
  rung is ended by the Gate (`gate.envelope_changed`, for the row it read) and the call that waited ends
  `model.not_confirmed`; the row is gone. The order inside that tick (the yes is read before the erase is taken on)
  is the core's, and this pack cannot see an erase that is confirmed and not yet taken on: nothing is built here.
  NEW, FOUND BY THE DOOR (need MR18-1): the filler of the test keeps its answer, and after the erase one row of the
  Gate's kept calls (`gate.call`) still holds the ANSWER'S WORDS of the request that left in the window; no row
  holds the request's words. The erase half of sentence 8 ("an erase takes the kept answers of a call that read the
  row") therefore does not hold inside the window: said in the gate's table under sentence 8. Whose kept call that
  row is (read here as the filler's entry, which ran at that tick) was not looked at further.
- THE DOOR OF THE CORE'S ERASE SAYS WHAT IT SHOWS (the reading's LOW): its comment claimed that the fill is bound to
  the place's turn; the door only finds a stored turn and never reads the fill's envelope. The comment and the
  assertion's text now say the real claim: from the first tick after the confirm no ask stands and no request made
  from the erased row leaves, whatever row the fill is bound to.
- A BINDING KEPT FROM BEFORE `first_provider` (the reading's LOW): a unit test writes the old shape (the moment and
  the offers) and reads it as `Bound` with no provider, and shows that a binding with no known provider is written
  as those same bytes: `body::tests::a_binding_kept_from_before_it_named_the_first_bound_offers_provider_reads_with_no_provider`.
  It was true before; nothing proved it.
- `role_binding::kept_on_device` SETS THE FIRST BOUND OFFER AGAIN (the reading's LOW). It left `first` on an offer
  it had moved away, so a voice that names no provider would have been a cloud provider's in a call kept on the
  device. The first offer on the device is now the first bound offer where the old one was moved away. It is kept,
  not removed: it is the port of old `role_route/on_device.rs` and no rule of the old code is dropped; it still has
  no caller (sentence 3, G35). Red before: `role_binding::tests::a_call_kept_on_the_device_never_falls_back_to_a_cloud_model_silently`.
- THE WORD OF A VOICE'S CALL READS TODAY'S ROWS (the reading's LOW): the comment in `src/body/walk.rs` now says that
  the offers of the voice's provider among the passed ones are told from the rows as they stand at that run. Only
  the word of a call that sent nothing reads them; which offers are asked comes from the kept binding alone.

## The nineteenth run (the core wave's run R5 of the continuity plan, after landing 116): the receipt names the model
(The twentieth run took the provider's said name off the receipt again: its lines on `answered` below are history.)
The numbers, measured on the builders' machine: 37 lines of code added and 5 taken out (`src/body/mod.rs`,
`src/body/attempt.rs`, `src/body/walk.rs`, `src/declaration.rs`), 175 lines of tests added and 2 taken out (two doors
through the base host in `tests/model_routing/made_with.rs`, with a small test pack whose try asks the model; one unit
test; the vault set-up takes other packs beside the fillers). No old line is newly ported. `tools/test_change.py` for
this pack and `pack-correction-record`: 189 passed, 0 failed (build 94 s on a loaded machine, run 6 s).
- WHAT IT DOES. Landing 116 gave every receipt `made_with` (need N4, `Answer::served_by`), honoured only at the
  model slot. The pack offers `model.slot`, so its verbs stand there: every kind of call (`verbs::CALLS`) and the four
  attempt verbs now list the core's effect `gate.a_model_answers`, and a SERVED attempt and a served walk answer with
  `served_by(the catalogue's model id, what the provider said answered)`. The Gate writes it on the receipt of that
  act and of every later act of the same try: a try that asks and then writes a note has the model on the note's
  receipt with no word of the writer. A failed attempt names nothing; a call no offer served names nothing.
- `answered` IS A SWITCH, NOT A SPELLING. The request goes out with the offer's `wire_model` (the provider's own
  name); a provider that answers with that same name, or with the catalogue id, or with a blank word, names no other
  model (`answered` stays empty). Any other name it says is kept: an alias the provider moved, a fallback model, the
  silent switch of 1 Dec (old `models/served.rs`; `ServedBy::model_answered` in the answer is unchanged).
- A NAME NEVER COSTS THE ANSWER. The Gate refuses a WHOLE act whose model name is blank or over
  `MODEL_NAME_BYTES` (200). A paid model's answer refused for its name would be money spent and words lost: a
  catalogue id a receipt cannot carry names nothing (the answer stands, the receipt is silent), and a longer name the
  provider said is cut to the bound on a character's edge (the attempt already cut it to 50 characters).
- THE DOORS. `made_with::a_try_that_asks_model_a_and_writes_a_note_names_a_on_the_notes_receipt_and_after_the_offer_moves_to_b_the_next_receipt_names_b_and_the_first_keeps_its_bytes`
  (the plan's first two sentences; every stored receipt keeps its bytes across the move) and
  a door of the third, which the twentieth run replaced (the provider's name left the receipt: see that run).
  Both failed with the model left off the answer (checked by hand in this run). The unit test went the same way.
- WHAT A CALLER OF A TRY NEEDS, found by the doors: (1) a call of `model.generate` BY NAME inside a pack's work is held
  for an ask unless the Owner's row "reversible work never asks" stands (the test writes it with the core's verb, as
  other packs' tests do); a held call that goes on names the model on its own receipt only (a limit of landing 116 the
  core states), so the note written after it would say nothing; (2) the caller's Grant must hold `model.bind`
  and the attempt verbs beside `model.generate` (as `pack-tagging` asks), else `grant.missing_power`.
- NOT DONE. `model.choose` names no model itself: in a try its receipt says the model by the try; called by a person
  outside a try, the receipts of the `model.generate` and the attempt below it say it, and the choice's does not. A
  model name of a provider shaped like a key is refused by Secret's scan as the core does (the whole attempt is
  refused); the pack cannot call the scan to leave it out (need N7's `first_secret_pattern`).

## The twentieth run (a mend run of the second reading of the nineteenth run): what changed and why
- THE PROVIDER'S NAME LEAVES THE RECEIPT (reading MED attempt.rs:201). The name a provider SAID answered is outside
  input that arrives after the request left. On a receipt, a name the Gate's secret scan refuses refused the WHOLE
  attempt, the act that sent: the answer, its health and its cooldown rows were lost and a retry would send again.
  `body::served_by(answer, model)` now names only the catalogue's model id (scanned when its row was put); the said
  name stays in `ServedBy::model_answered` in the call's answer. The walk is the twin (its sub-act sent): the same.
  So the nineteenth run's "`answered` is a switch" no longer reaches a receipt: the plan's third sentence is NOT
  PASSED until MR-SAID-DROP. Doors: `made_with::a_filler_that_says_another_model_answered_is_served_its_receipts_name_the_catalogues_model_alone_and_the_calls_answer_carries_the_said_name`
  (a 60-character said name; it fails on the nineteenth run's bodies) and, pinned as TODAY'S,
  `made_with::a_filler_that_says_a_key_shaped_name_answered_still_has_its_call_refused_whole_today_by_the_scan_of_the_kept_answer`:
  the Gate ALSO scans the answer the act keeps, and `AttemptAnswered` carries the said name, so a key-shaped name
  still refuses the attempt whole (as it did before the nineteenth run). That holds on the KEPT path alone; on the
  unkept twins the Gate scans no answer and the call is served (twenty-first run). The old `models/served.rs` rule
  put the said name on the RECEIPT ("reported_model"): that rule is NOT PASSED until MR-SAID-DROP, and only the
  call's answer (`ServedBy::model_answered`) carries the name; an unkept call's said name is kept nowhere.
- ONE BOUND FOR THE PROVIDER'S NAME (reading LOW mod.rs:105-112): the attempt's cut to 50 characters stands; the
  second cut, the blank check and `*said != model` in `served_by` went with the said name. The unit test keeps the
  one guard left: a catalogue id a receipt cannot carry names nothing (reading LOW tests.rs:345, folded into the door
  above as its 60-character case).
- THE TRY WHERE REVERSIBLE WORK ASKS (reading MED made_with.rs:77). The try's model call is held for the Owner's
  yes, and the Gate refuses a try's entry that would wait on a held inner act (`gate.work_entry_guarded`). That held
  call and its ask stand (core-gate call.rs, CHOICE[held-inner-of-a-told-entry]). What happens after his yes is the
  twenty-first run's door (below); the first sentence is PASSED with reversible work never asking.
- `pack-correction-record`: the nineteenth run's removal of `CaptureArgs.model_pin` is reverted (the tally by model
  counted every new draft under the empty pin); the pin goes, read from the receipt, after CORR-MADE-WITH lands.

## The twenty-first run (a mend run of the second reading of the twentieth run): what changed and why

Tests and words only; no body changed.
- THE HELD TRY FOLLOWED PAST THE OWNER'S YES (reading MED made_with.rs:138-150). The door now goes on after the
  refusal: the held model call's ask stands (class `checkin.class.reversible_work`); the Owner's first yes runs the
  try again and its model call is held again (a second ask); his second yes applies the model call ALONE: the
  request is sent once, the filler serves, the call's receipt names `family/filler-a`; the try never runs again (no
  note, no refusal, no ask, an hour of ticks later too). The try never gets the served answer. The reading expected the yes to
  lead to the note ("that next run finds the inner act"); the door shows it does not today. Pinned as TODAY'S by
  `made_with::a_try_whose_model_call_waits_for_the_owners_yes_has_its_request_sent_after_his_second_yes_and_today_never_runs_again_and_writes_no_note`;
  new need MR-HELD-TRY-RESUME; MR-HELD-MADE-WITH is cut to its second half (the held call's model reaches the
  receipts of the try's later acts).
- THE UNKEPT PATH, WHERE THE RECEIPT MEND MATTERS (reading MED made_with.rs:194-199):
  `made_with::an_unkept_call_whose_filler_says_a_key_shaped_name_answered_is_done_its_receipt_names_the_catalogues_model_alone_and_its_answer_carries_the_said_name`.
  The twentieth run's "cannot pass in the pack" held on the kept `model.generate` alone.
- WORDS: src/tests.rs names the real doors; the old served.rs receipt rule is NOT PASSED until MR-SAID-DROP (above);
  MR-SAID-DROP's blocked line names the kept path.

## The twenty-second run (the heal report, after landing of the twenty-first run's tip): what changed and why
- WHY. The pack agent-loop heals a model's reply (one wrapping fence stripped, a made-up console block thrown away)
  and reports each heal here: the agent-loop design ("Heals are reported to model-routing and not counted here") and
  this pack's design (scores are written by whoever measures, agent-loop for its heals). The design named a
  steward's whole-row put, `model.model.put`: too broad for a loop's Grant. One narrow verb instead.
- `model.heal.report` (`src/body/heal.rs`): adds one reply and its repairs (at least 1, else `model.no_repair`) to
  the model's count at the act's OWN place, the kind `model.heal` (one row a model and place, keyed as every row of
  the pack: the model's id, then the place). The model is the id of a `model.model` row in force for the act (at its
  place or above it); else `model.no_such_row`, one word for "not there" and "not shown". The row is read and put in
  one commit that expects the row as read: two reports at once on one machine lose nothing (the later is refused by
  the core and may be sent again). The moment of the last never goes back. Its class is reversible work, its undo
  is NOT STATED (a count has no earlier value to give back; one-way would ask a person at every heal), no loss, no
  hold, no money, no request; effect `model.rows`.
- `model.heal.count`: the read of one model's count at the caller's place (zero and no moment where none was
  reported). THE STEER IS NOT BUILT: the order of offers is not changed by the count. It waits for a ruling on how
  much a heal weighs.
- `model.model.remove` takes the removed model's counts at its place and inside it that no other row of the model
  stays in force for (its answer counts them as removed). A delete travels since landing 127.
- The version is 0.2.0 (a new verb, a read, a kind, a word). NO STORED ROW CHANGES: no form of a row that stood
  before this run has a new field. THE INSTALL OVER THE LANDED VERSION is NOT PASSED: CODEH-N4 (no page of
  c-upgrade-1 says otherwise).
- WHAT DOES NOT HOLD, each said plainly:
  (1) THE CORE'S ERASE of the model's row leaves its count (need MR-HEAL-ERASE): `goes_with` reaches a plain row
  only under a key that starts with a stored id, and a model's row is keyed by its name and place. The kind declares
  `goes_with(model.model)` so that it is taken once the core reaches such a key; the door is pinned as today's.
  (2) TWO MACHINES: a count is one row a model and place, and it travels. Reports of one model at one place made on
  two machines before an exchange: the later write stands and the other machine's reports since the last exchange
  are lost from the count. A count of one machine per row would need the machine's id in the act (none is handed).
  Nothing decides by the count yet.
- THE GATE OF THIS RUN (the lead's four sentences):
  | sentence | result |
  |---|---|
  | two reports for one model give a count of 2 replies and the summed repairs | PASSED `heals::two_heal_reports_for_one_model_give_a_count_of_two_replies_and_the_summed_repairs_…` |
  | a report on a model the caller is not shown is refused and changes nothing | PASSED `heals::a_heal_report_on_a_model_the_caller_is_not_shown_or_on_no_such_model_or_of_no_repair_is_refused_and_changes_nothing` |
  | the erase of the model's row takes its count | PART: the remove PASSED `heals::the_remove_of_a_models_row_takes_its_heal_count_and_leaves_another_models`; the core's erase NOT PASSED: MR-HEAL-ERASE (pinned `heals::today_the_cores_erase_…`) |
  | no stored byte holds a reply's text (the report has none) | PASSED `heals::no_stored_row_of_the_pack_holds_a_word_of_a_healed_reply_and_the_count_is_exactly_its_form` |
- NUMBERS (on the builders' machine): 134 lines of Rust added to code and 11 taken out (the new file 67), 108 of
  tests; no old line is ported (the old engine had no heal report). `cargo test -p pack-model-routing`: 175 tests
  (90 of the crate, 85 through the base host), all pass.

## The twenty-third run (a mend of the heal report after a second reading: MED 3, LOW 2)
- THE GRANT. `model.heal.report` left the member preset (the lead's ruling): the count is ONE sum shared by every
  caller at a place, and a steer would follow it. A member, person or agent, is refused `grant.missing_power` and
  asks nobody; `model.heal.count` stays a member's read. A seat whose Grant names the power reports (a person's
  report under a power given by name is held for the Owner's yes, as the check-in does today).
  `heals::a_member_by_the_preset_alone_is_refused_a_heal_report_and_reads_the_count_and_a_seat_whose_grant_names_the_power_reports`.
- ONE MACHINE. `model.heal` stays on one machine: a plain table merges by the later stamp, so two machines' adds to
  one sum would drop one side. Each machine counts its own heals until the act names a machine (need MR-1). A STEER
  MUST NOT READ A TRAVELLING SUM: when one is built, it reads this machine's count or a sum over machines the core
  hands it. `tests::the_rows_of_model_here_the_fill_turns_and_the_heal_counts_stay_on_the_machine_that_wrote_them_…`.
- BESIDE A REMOVE. The report expects every model row it was in force by, at the version read; the remove expects
  its model row, each count it takes, and the count at its own place absent. A report and a remove at ONE place
  that commit beside each other: the later is refused, and no count stays. NOT CLOSED: a report at a place INSIDE
  the remove's place that puts a NEW count after the remove read (need MR-HEAL-BESIDE: an expectation over a key
  prefix). No door of the base host commits two acts beside each other: the beside case has no test yet.
- UNREADABLE. A count row that does not read is refused `model.unreadable` and left; the remove of the model's row
  takes a count by its key, read or not, so no caller is shut out for ever. `heal::tests::a_heal_count_row_that_…`
  (the base host cannot put a row that does not read: the test is on the pure part).
- THE DOOR of a model not shown: the model at another place and no such model are refused with one word and one
  sentence, by the report and by the read.
- KNOWN AND NOT MENDED: the remove takes this machine's counts only; another machine's counts of the removed model
  stay there, holding the model's id, unread (no model in force) until the erase need MR-HEAL-ERASE or a sweep by
  the job `model.here.report` (the next run's first piece).
- NUMBERS (on the builders' machine): code +60 -36 lines (heal.rs, catalogue.rs, declaration.rs), tests +78 -13 (a unit test at the foot of heal.rs, the declaration test, the heal doors).

## The twenty-fourth run (the person-window design's row for this pack, as the chief corrected it on Sun 6 Dec: a route is an offer)
- THE VERSION: 0.3.0. The heal report's 0.2.0 had not landed when this run began (the shared branch holds 0.1.0),
  so this run rises to 0.3.0 over it: two answers gain a trailing part.
- PROBE P11, turned: an offer with a host was a third party and nothing named its route. NOW A ROUTE IS AN OFFER:
  `model.route.<offer's name>` (`forms::route_name_of`; empty when the name forms none), and `model.offers` answers
  `OffersShownOnRoutes`: the `OffersShown` of before, then one `OfferRoute { offer, route_name, host }` per able
  offer in the same order, `host` from its provider's row (None: a model on this machine). `OfferAble`, `Bound` and
  every stored row are UNCHANGED (pack-persona builds an `OfferAble` by literal; it and pack-personal-asr keep copies
  of its bytes). `leave_route::p11_turned_…`.
- NO LEVEL ANYWHERE IN THE PACK (the chief's correction): what may leave by a route is the core's risky Setting
  keyed by the route, set by the Owner alone, its default by host (the chief's run c-leavejudge-1). A first commit of
  this run put a level on the provider row; the next commit took it out (a steward puts provider rows, and the
  Owner's words ask a level per offer). `leave_route::no_form_of_the_route_carries_a_level_…`.
- THE REQUEST NAMES THE ROUTE: the attempt hands the filler a `SlotRequestOnRoute { request, route_name }`, whose
  bytes are the `SlotRequest`'s, then the name: model-wire and every test filler that reads a `SlotRequest` with
  `postcard::from_bytes` read the same request; `SlotRequest` is unchanged (model-wire builds it by literal). The
  test filler reads the new form whole and exactly and records the route it heard:
  `leave_route::the_request_a_filler_hears_names_its_offers_route_…`. The name is the catalogue's: no row key, no
  word of the person. How the Gate's C2 takes it from the fill is the core's (need MR-ROUTE-BIND).
- KNOWN AND NOT MENDED: the route name follows the offer's NAME; a steward who moves the offer's provider row to
  another host keeps the route's name, so the core's Setting for that route would follow the new host
  (need MR-ROUTE-HOST). An offer whose name forms no route name hands the wire an empty one: the core must read it
  as no route.
- THE INSTALL over the landed version: NOT PASSED (CODEH-N4).

## Pure linked window codec (`routing-exposes-the-bound-offer`)
- NO DECLARATION CHANGE: `ModelBody::window_codec` returns a stateless linked `&dyn WindowCodec`
  (`src/body/window_codec.rs`) without adding verbs, kinds, forms, dependencies, or slot bytes.
- CATALOGUE RESOLUTION (`resolve`): takes the exact canonical postcard 7-tuple
  `(entry_verb, entry_args, admitted_offer, attempt_verb, attempt_args, selected_filler, slot_bytes)`
  and resolves the unique innermost in-force canonical rows for the admitted offer, its provider,
  and its model from the Gate-supplied view. Every named row is checked against both its stored
  form body and its exact `<name>\0<postcard(place)>` key, refusing alias substitution, key/body
  mismatch, extra tails, incomparable ties, and conflicting duplicate keys.
- REPORT AND TURN: `Facts.report` is resolved from the unique latest `Here.seen_at` across places
  when relevant (unkept requires `serve_keeps_no_answer`; hostless requires a ready entry for
  `offer.wire_model` and `kind`) and is `None` for kept hosted calls. `Facts.turn` is the current
  place's `kinds::FILL` row when present.
- EXACT TRANSFORMATION PROOF: verifies direct free attempts (`AttemptAsked`, no walked marker),
  all 11 `verbs::CALLS` walked entries (kept and unkept `RungAsked`), and `verbs::CHOOSE`
  (`Bind::Role("choose")` + `choice_messages`), then reconstructs exact `SlotRequestOnRoute` bytes
  (stripping `own_server_only`, checking raw control abilities, stripping matching `<provider>/`
  voice prefixes, enforcing empty `provider_options`, and deriving `model.route.<offer>` from the
  validated offer rather than treating the trailing suffix as authority).
- FRAGMENT VALIDATION AND PROJECTION (`validate` / `project`): validates `model.call` plans over
  0-based `model.fragment` `Input::Ingress(occ)` roots with keyed, conflict-free values; checks
  common `bind`/`deadline`/`nobody_waits`, ordered `messages`/`tools`, disjoint `params`, at most
  one `schema` and one `voice`, and atomic tool pairs and `own_server_only` controls per fragment;
  rerenders surviving fragments in original plan order and returns `None` without payload.

## A role kept on this machine, and where a call ran (`model-role-kept-on-this-machine`)
- THE SETTING `model.roles.local_only` (`keys::LOCAL_ONLY`; NORMAL; at the vault, a project or a machine) is the list of
  the roles that are kept on this machine, by name. Empty, its default, keeps none. CHOICE[local-only-name]: the row
  that asked for it gives no name; this one stands in until one is ruled. It is a list of names and not one key a role
  because the roles are the values of `model.roles`, and a pack declares its keys before any role is named.
- ON THIS MACHINE is an offer whose provider names no host (`Locality::OnDevice`), as `hosts/home/src/native/pick.rs`
  and `model.offers` read it. A server of the owner's own has a host (`127.0.0.1:8080`): it is not "this machine".
- WHERE IT HOLDS: `Act::binding`, the one binding under `model.offers`, `model.bind` and every attempt. Each offer
  elsewhere is told as `Failed(RouteRefused)` and is handed no request. An attempt binds again, so an attempt that names
  such an offer by hand is refused, and a walk that waited while its role was put on the list sends its next offer
  nothing. The law is a property of `role_binding::kept_on_device`; the doors are `tests/model_routing/kept_here.rs`.
- HOW IT ENDS: an offer elsewhere is in the role's list and no offer here serves (down, resting, not ready, or none at
  all): `model.failure.route_refused`, whatever became of the offers here. The text names the role, the Setting and why
  each offer here did not serve. A role with offers here alone ends as the call of any role does.
- A DETACHED JOB whose ticket was frozen before its role was put on the list starts at no offer elsewhere
  (`host_node::detached`, the live check of a launch): it is given up as `gpu.invalid_binding`.
- WHERE A CALL RAN is in the ANSWER of every kind of call, attempt and choice, whether the Setting names the role or not:
  `host`, the host of the offer's provider, after the bytes of the answer as it was (`forms::CallAnsweredWithHost`,
  `AttemptAnsweredWithHost`, `ChosenWithHost`); no host beside `OnDevice` is this machine. A reader of the old form that
  allows bytes after it reads the same as before. The Gate's receipt of the act has no field for a host.
- LIMITS, each as it stands: (1) by the rows, no proof of where a filler sends (G35). (2) A request to an offer
  elsewhere that already waited for a person's yes when the Setting was put still goes by that yes: a Setting puts no
  fill turn again. (3) `gpu.order.place_bound` does not read the Setting: such a job is placed, and given up before it
  starts. (4) The nearest place's list stands in place of a wider one, as for every NORMAL key: a project's or a
  machine's own list can leave out a role the vault's names. (5) An answer the Gate kept from before this change has no
  host: a walk reads it as none beside its locality, and a door shows its bytes and no text.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. The original four breaks were made on 2026-12-23 in the test build and turned their guards red; without them the guards were green.

- **secret leaves**: An unkept call is handed only to a filler whose entry keeps no answer, so no kept row holds the call's words or the reply. Guard: `tests/model_routing/main.rs::gate::an_unkept_call_is_not_handed_to_a_filler_that_keeps_its_answer`. Break: in `src/body/attempt.rs`, `attempt`, `if !ran_before && unkept && !catalogue.here.get(&provider.filler).is_some_and(|here| here.serve_keeps_no_answer) {` becomes `if false && !ran_before && unkept && !catalogue.here.get(&provider.filler).is_some_and(|here| here.serve_keeps_no_answer) {`.
- **secret leaves**: When an offer is marked as an outside agent while a walk waits on an earlier rung, the walk hands that offer no call and takes no answer from it. Guard: `tests/model_routing/main.rs::outside_agent::a_rung_of_a_walk_is_handed_no_call_at_an_offer_marked_as_an_outside_agent`. Break: in `src/body/attempt.rs`, `attempt`, `if marked_rung { return Err(Refusal::new(words::OFFER_OUTSIDE_AGENT, "this offer is marked as an outside agent: a walk hands it no call, and nothing is sent"));` becomes `if false && marked_rung { return Err(Refusal::new(words::OFFER_OUTSIDE_AGENT, "this offer is marked as an outside agent: a walk hands it no call, and nothing is sent"));`.
- **cash leaves**: `model.attempt.free` refuses an offer paid by use with `model.offer_paid_by_use` before the filler sees any request. Guard: `tests/model_routing/main.rs::gate::paid::paid_by_use_offer_is_refused_on_free_attempt_and_underquoted_paid_attempt_sends_nothing`. Break: in `src/body/attempt.rs`, `attempt`, `if !ran_before && !is_paid && offer.paid == PaidBy::Use {` becomes `if false && !ran_before && !is_paid && offer.paid == PaidBy::Use {`.
- **cash leaves**: `model.attempt.paid` refuses an insufficient hold with `model.quote_below_cost`, sends nothing and gives the hold back. Guard: `tests/model_routing/main.rs::gate::paid::paid_by_use_offer_is_refused_on_free_attempt_and_underquoted_paid_attempt_sends_nothing`. Break: in `src/body/attempt.rs`, `attempt`, `if *held_quote < required {` becomes `if false && *held_quote < required {`.
- **cash leaves**: when a request may have left and its end is not known, the walk ends not-confirmed and sends nothing again to any offer. Guard: `tests/all/main.rs::named_inference::disconnect_after_visible_text_never_replays_or_gives_back_the_take` (in `host-home`). Break: in `src/body/walk.rs`, `call`, `AfterFailure::NotKnown => return Err(Refusal::new(words::NOT_CONFIRMED, format!("the request may have left for the offer {name} and its end is not known (the attempt was told: {}): nothing is sent again", failure.detail))),` becomes `AfterFailure::NotKnown => { met.last = Some(failure.class); pass(&mut passed, Unable::Failed(failure.class)); break; }`.
- **secret leaves**: A role kept on this device never offers an own-server or cloud fallback. Guard: `role_binding::tests::a_call_kept_on_the_device_never_falls_back_to_a_cloud_model_silently`. Break: in `src/role_binding.rs`, `kept_on_device`, `localities.get(offer) == Some(&Locality::OnDevice)` becomes `localities.contains_key(offer)`.
- **read/write beyond grant**: An empty or disjoint model scope leaves no offer and no default provider. Guard: `body::catalogue::fork::tests::a_scope_that_meets_no_offer_leaves_none_and_so_does_an_empty_one`. Break: in `src/body/catalogue/fork.rs`, `scoped`, `match place_of(&offer) {` becomes `match place_of(&offer).or(Some(0)) {`.
- **secret leaves**: A `wire_chat` literal loopback provider classifies as `Locality::OnDevice` only when explicitly attested with `"on_device": true`, so loopback relays stay `Locality::ThirdParty` and cannot receive private or unstamped words. Guard: `tests/g109_loopback_route_security.rs::loopback_relay_without_on_device_flag_stays_third_party_and_blocks_private_words`. Break: in `src/body/catalogue.rs`, `locality`, `if attested_loopback {` becomes `if attested_loopback || provider.host.as_deref().is_some_and(is_literal_loopback_endpoint) {`.
- **secret leaves**: When `model.cloud_allowlist` is set (including `[]` or malformed fail-closed), no non-whitelisted `Locality::ThirdParty` or unknown-locality offer is admitted or fallen back to. Guard: `tests/model_routing/main.rs::cloud_allowlist::empty_project_cloud_allowlist_blocks_third_party_while_admitting_local`. Break: in `src/role_binding.rs`, `apply_cloud_allowlist`, `matches!(localities.get(offer), Some(Locality::OnDevice | Locality::OwnServer))` becomes `localities.contains_key(offer)`.

## The two prefixes of an offer (`the-host-tells-an-embedder-whether-a-text-is-a-question`)
- WHAT: `OfferRow` has `question_prefix` and `document_prefix` behind its mark: what the vault's embedder at home
  (`hosts/node/src/outside/home_embedder.rs`) puts before a question and before a row's text, on a wire with no word of
  its own for the two. Empty by default, and no longer than a name (`model_facts::check_offer_row`). `Offer` keeps its
  six fields.
- THE BYTES: a row with neither prefix has the bytes it had. By place (a put) a row has exactly one of three lengths:
  its `Offer`; its `Offer` and the mark; its `Offer`, the mark and BOTH prefixes. `OfferRow` reads the three itself and
  refuses any other end. Stored, a row with a prefix names all nine fields: a binary writer does not say whether it
  writes by place or by name. JSON leaves out each field that is not set. The law is a property,
  `tests::an_offers_row_reads_back_from_exactly_one_of_three_lengths_…`.
- THE DOOR SERVES `OfferRow` under `model.form.offer`; it served the six fields of `Offer`, so that no field behind them
  could be stated in JSON. The mark of an outside agent can be stated there now as well. The declaration names the form
  and not its fields, so it did not change.
- LIMITS: (1) A call of `model.embed` says no role, so its texts go as documents with no prefix. (2) `gpu-jobs` reads
  stored rows by a strict copy of its own that has no prefix (`src/body/detached.rs`): an offer with one is missing
  there, and no job starts at it. That path takes only offers that generate, paid by a plan. (3) `PACK.md` does not
  name the prefixes: the page is a file of the declaration, so one word in it is an upgrade that the Owner of every
  standing vault must accept. It goes in with the next change of the declaration.

## The body fields of an offer (`embedder-role-body-fields-when-wire-names-no-role-word`)
- WHAT: `OfferRow` has `question_fields` and `document_fields` behind its prefixes: what the vault's embedder at home
  (`hosts/node/src/outside/home_embedder.rs`) puts into the body of a question's request and of a request for rows'
  texts. They are for a model that marks a question by a token of its own: a tokenizer splits such a token where a text
  spells it, so its server reads the role from a field (`input_type`, `task`). Each is a map of a field's name to its
  value as JSON TEXT, as the `params` of a `SlotRequest` are: in an offer put as JSON the text `query` is
  `"question_fields": {"input_type": "\"query\""}`. Both are empty by default. An offer may state prefixes and fields.
- THE CHECK (`model_facts::check_offer_row`): a set holds at most `LIST_ENTRIES` fields; each has a name; no name and no
  value is longer than `NAME_BYTES`; each value is JSON. Which names a wire writes itself is not this pack's to know:
  such an offer is put, and the host does not serve it and says which field (`EmbedShape::fixed_field`).
- THE BYTES: by place a row now has exactly one of FOUR lengths; the fourth is all eleven fields, and only a row that
  states a body field has it. Every other row has the bytes it had, in a put, stored and as JSON: a stored row with a
  prefix names nine fields still, or it would not read as canonical. The law is a property,
  `tests::an_offers_row_with_a_body_field_is_all_eleven_fields_and_one_with_none_keeps_the_bytes_it_had`; the one of the
  prefixes stands beside it for the rows with no body field.
- The declaration names the form and not its fields, so it did not change.
- LIMITS: the three of the prefixes hold for the fields as well: a call of `model.embed` goes without them, `gpu-jobs`
  finds no offer that states one, and `PACK.md` does not name them.
