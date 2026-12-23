# pack-seat-endpoint: notes of the first build, its two mend runs and the hub's follow-up run

- Lines of Rust: 366 of the seat's own (`lib.rs`, `declaration.rs`, `body.rs`; the hub's follow-up run added 23: the
  bind power and the receipt of an attempt's word; the batch with the hub at 8fb1fc44 took the bind's 2 out again) and 471 of forms (`forms.rs`; the batch with the hub at 8e7aed83 took the rung's mark out, 4), which stand written
  once now, in `packs/forms-dispatch`, `packs/forms-agentdef` and `packs/forms-model-call`: only `persona`'s kit is still
  spelt again there;
  tests 837 (`src/tests.rs` and `tests/seat_endpoint/`).
- Seconds, on the builders' machine: `cargo check -p pack-seat-endpoint` under 1 s after a one-line edit; the tests
  about 5 s to run (27 tests); one test binary.
- Old lines it stands for: 1,971 (`dispatch_byoa/connector.rs` 510, `dispatcher/execution.rs` 209, `validate.rs` 187
  rewritten; `dispatcher.rs` 616, `mod.rs` 192, `error.rs` 246, `tables.rs` 11 dropped). The codec, the side table, the
  slug map and the hosted bound are not carried: they are model-routing's rows and walk, or gone (the brief, part 3).

## The persona hole (the continuity plan, N3; the run that built `persona.kit.compile`)
A definition whose `persona_hole` is named is sent the kit of the try's agent as a SECOND SYSTEM PART, after the
instructions and before the wakes. The seat calls `persona.kit.compile` (NAMES[persona], forms spelt again in
`forms.rs` and compared byte for byte with that pack's own) with: the person = the try's agent; the situation = the
names of the child's need and of the kinds that woke the try (names alone: the seat still reads no row's words); no
room of its own (`u32::MAX`: the seat knows no window of the endpoint; `persona.kit.room` bounds the kit where the Owner
set it, and with none set a kit past the endpoint's window is refused by the endpoint); the reader =
the slug; `leaves_to` from the offer's locality, hosted where the seat is not shown it. A try is ONE request, the
first model call of its session, and nothing folds inside it: every request of such an agent carries the kit, and
"the first call after a fold" has no case here (it is the agent loop's). A compile that is refused ends the try before
any request (with no `persona` pack: `gate.no_such_verb`). The pack asks two more powers: `persona.kit.compile` and
the core's `read`, the second because the compile runs INSIDE the try and is shown a row only where every holder on
the way may read; with the verb held by name alone the kit came back empty and the try went out without it (seen in
the first run of the test). So the pack that runs a try (`agent-dispatch`) must hold both as well. An empty kit adds
no part, and is never silent: a try whose hole the kit filled with no row ends in `seatendpoint.answered_without_person`
(the third run). An endpoint at a provider with a host (model-routing reads every provider with a host as third party)
is served no row until the may-leave rule (the plan's N7): the request holds the instructions and the wakes only.
`a_hosted_endpoint_is_handed_none_of_the_owners_words_and_the_try_says_it_ran_without_its_person`; the home test runs
on an endpoint on this machine (a provider with no host). Tests:
`a_definition_with_a_persona_hole_is_sent_its_agents_kit_as_a_second_system_part_of_the_one_request`,
`a_persona_hole_that_cannot_be_filled_ends_the_try_and_no_request_leaves`,
`the_kit_this_seat_asks_and_reads_is_personas_kit_byte_for_byte`,
`a_kit_is_the_second_system_part_and_its_situation_is_the_names_of_the_try`. 31 tests now (13 pure, 18 in a vault);
92 lines of code added, net (48 of them forms spelt again), 88 of tests.

## What it is
A filler of `dispatch.seat`. One try = read the agent's definition (`agentdef.get`), take the ONE slug it names first in
`models`, read whether the role `seat_endpoint` binds that slug here (`model.offers`), and make ONE attempt at that offer
(`model.attempt.free.unkept`, `ends_when_held: false`, the hub's `AttemptAsked` of four fields: an attempt of the seat's own, no rung of a walk; the lead's ruling on ERASE-1; the Gate keeps no copy of the agent's
words, and an endpoint whose filler has not reported that it keeps no answer is refused `model.answer_kept`). The answer (model-routing's `AttemptAnswered`, bytes as handed) goes
back as the one stream `seatendpoint.answer`. No kind, no Setting, no job, no hook, no table of outside requests
(`CHOICE[endpoint-through-model-routing]`).

The call names no row in `ActInput::binds`, and that is the hub's own rule, not a gap: the line of the hub's section
"0a. A caller held first" (the place's fill turn, `model.fill`) carries the fills of a WALK's rungs, and the seat makes
no walk. Its one attempt is direct and is bound to the offer's own row (the hub's `body/attempt.rs`, "Any other
attempt ... is bound to the offer's own row"); it cannot be a rung either, since a rung is never served by an offer
marked as an outside agent. An attempt held for an ask still ends the entry refused (`seatendpoint.call_held_for_an_ask`):
no ask stands and nothing is sent later.

Should this be a module of `agent-dispatch` (MAP-Q1)? Its own code is 368 lines and nothing in it is dispatch's: it is a
filler like `seat-cli` and `seat-attach`, and keeping it a pack of its own keeps dispatch free of model-routing's forms,
so I would keep it a pack. It names no other pack's crate and holds no copy of their forms: it names the crates of
published forms.

## The gate (the brief, part 6)
| # | sentence | state | test |
|---|---|---|---|
| 1 | an endpoint and an agent; one try, one request, one exhaust; the receipt | PART: the seat's side PASSED (one request to the provider row's host, carrying the definition's instructions and the wakes by reference; a child's prompt by reference; the answer handed back byte for byte as the stream; the entry ends `seatendpoint.answered`). NOT PASSED: over a real wire (G19, model-wire), the exhaust record and the receipt naming agent and try (waits for agent-dispatch on rebuild) | `an_owners_endpoint_and_agent_give_one_try_one_request_to_that_host_and_one_exhaust_of_the_answer`, `a_child_try_reads_its_named_definition_and_sends_its_prompt_by_reference_to_that_host` |
| 2 | a slug the endpoint does not bind is refused before any request; nothing charged | PASSED on the seat's side: an offer that STANDS, bound under another role, ends `seatendpoint.slug_not_bound`, zero requests, and no act of an attempt verb ran (a charge is an attempt's alone); "in the exhaust" waits for agent-dispatch | `an_offer_that_stands_under_another_role_is_refused_before_any_request_and_nothing_is_charged`, unit `a_slug_goes_to_an_attempt_only_when_...` |
| 3 | after a close, a reopen and a tick: not sent again; held | NOT PASSED on "a try whose request left is not sent again after a close, a reopen and ticks": nothing in the test vault runs a try again (waits for agent-dispatch on rebuild, the pack that runs a try again); the door proves only that ticks after a reopen send no request of their own. On a hand-written core (a unit test): a repeat whose attempt answer is not at hand ends `seatendpoint.answer_not_at_hand` with the receipt `seatendpoint.end_not_known` (the attempt ran before: a request may have left) and calls nothing again; an attempt that ends `model.not_confirmed` is handed on as that word, with the receipt `seatendpoint.end_not_known`, and is not tried again (one attempt). A request whose end is not known ends the run failed (`seatendpoint.end_not_known`), handed once. Held case NOT PASSED with H2D and DISP-N4 (a run that needs a yes does not complete): an endpoint that asks first and keeps its answer is not served (`model.answer_kept`); one that keeps no answer is filled, its fill is held and the attempt waits on it: the entry never waits, it ends REFUSED `seatendpoint.call_held_for_an_ask`, so the held attempt and its ask are dropped; no ask stands, a confirm finds nothing, no request leaves (PASSED; ended DONE instead, the same door finds an open ask) | `ticks_after_a_close_and_a_reopen_send_no_request_of_their_own`, `an_endpoint_that_keeps_its_answer_is_refused_answer_kept_and_nothing_is_sent`, `a_try_whose_attempt_is_held_for_an_ask_ends_refused_and_no_ask_stands_and_no_request_leaves_later`, `a_failed_answer_hands_on_no_provider_text_and_its_receipt_says_whether_the_endpoint_was_reached`, unit `on_a_hand_written_core_a_repeated_try_whose_attempt_is_not_at_hand_sends_nothing_again`, unit `on_a_hand_written_core_an_attempt_not_confirmed_is_not_tried_again_and_never_ends_as_nothing_sent` |
| 4 | "delete every task" deletes nothing; no verb but the one call | PASSED with the real tasks and model-routing: the answer calls `tasks.cancel.force` (a real verb that ends a task) and the try's pack holds its power; the task still reads `Open`, and the try's receipts are `dispatch.try`, the entry, `agentdef.get`, `model.offers`, `model.attempt.free.unkept` (the hub's attempt makes no nested `model.bind` since its follow-up at 8fb1fc44) and the filler's serve, nothing else (shown failing once against a body changed by hand to obey). The "no ordinary model" side: an Owner marks the endpoint's offer as an outside agent (`OfferRow.outside_agent`); every walk passes a marked offer over (the hub's own `outside_agent` doors) and the seat's try, whose attempt names it, is served. An offer left unmarked is still walkable under another role: the mark is the Owner's | `the_answer_calls_cancel_force_on_every_task_and_the_try_runs_only_its_six_verbs`, `an_endpoint_marked_as_an_outside_agent_is_served_by_the_seats_try_and_reads_ready` |
| 5 | a member with no Grant reads neither try nor exhaust; erasing the agent removes its exhaust | NOT PASSED: the try and the exhaust are agent-dispatch's (waits for agent-dispatch on rebuild). The seat's side only, NOT counted toward the sentence: after a try no stored row holds a word of the answer; a member reads no endpoint | `the_seats_side_only_after_a_try_no_stored_row_holds_a_word_of_the_endpoints_answer`, `the_seats_side_only_the_owner_reads_the_endpoints_here_and_a_member_with_no_power_reads_none` |
| 6 | losses: money, a secret, data, the owner | Money NOT PASSED with MW-1: a paid offer ends `model.paid_not_carried`, nothing sent. Secret: the host part PASSED through the base host against the real hub: an endpoint whose host carries user info or a query token is refused `model.row_invalid` at its put, the refusal names nothing of the value, and no stored row holds the token (the seat adds no rule of its own, the brief's ruling (a)); the broker's placing over a wire NOT PASSED with G19. The seat holds no key, and a failed answer hands on no text of the provider's (PASSED). Data, owner: the seat deletes nothing, touches no Grant, and runs nothing an answer names (sentence 4) | `a_try_at_an_endpoint_paid_by_use_ends_refused_with_paid_not_carried_and_nothing_sent`, `a_failed_answer_hands_on_no_provider_text_and_its_receipt_says_whether_the_endpoint_was_reached`, `an_endpoint_whose_host_carries_a_token_is_refused_by_the_hub_and_no_stored_row_holds_the_token` |

The three ends of a failed answer: the endpoint answered a refusal or an empty answer
(`seatendpoint.refused_by_endpoint`); the request left and its end is not known, a timeout or a cut after the send
(`seatendpoint.end_not_known`, the run fails and the seat sends nothing again); nothing left: not sent, a refused route,
or `Unsupported` and `InvalidRequest`, made before any send by model-routing or its filler (no receipt word). Every
failed answer leaves the streams empty and ends with the class's word.

An attempt that ends with a WORD (a refusal, or an answer not at hand) is handed on as the hub's word, translated into
nothing (`receipt_of_an_attempts_word`): `model.not_confirmed`, and an attempt that ran before whose answer is not at
hand, may have sent a request, so their receipt is `seatendpoint.end_not_known` and the seat never tries again; every
other word of the attempt (`model.failure.timeout` at a first run past the deadline, `model.answer_kept`,
`model.paid_not_carried`, `model.offer_changed`, `model.failure.route_refused`) is said before any send, with no receipt
word. A held call ends the entry refused (`seatendpoint.call_held_for_an_ask`): no ask stands.

A served answer is handed on as ONE `StreamLeft` (the lead's ruling, 2 Dec): the port's truth once agent-dispatch keeps
an exhaust; its names page drops "leave `streams` empty".

Also proved: a definition with no slug and a try past its wrap time at its first run (`model.failure.timeout`, the
hub's word as it is; zero requests at the endpoint's stand-in) send nothing
(`a_definition_with_no_slug_and_a_try_past_its_wrap_time_send_nothing`), another seat's definition sends nothing
(`a_definition_that_names_another_seat_sends_nothing`), the port's describe and note through the Gate
(`the_seat_says_it_is_outside_and_takes_no_note_between_tries`).

## The old lines
| old | lines | here |
|---|---|---|
| `dispatch_byoa/connector.rs` (endpoint arm) | 510 | the provider and offer rows of model-routing; "a slug not bound is refused, not passed on" is `may_attempt`; "no field can hold a key": the seat has no field |
| `dispatch_byoa/dispatcher/execution.rs` (endpoint arm) | 209 | `SeatEndpoint::run`; no provider error text is handed on (old :38, :64-73), only the class's word |
| `dispatch_byoa/validate.rs` | 187 | the endpoint's checks are model-routing's put (name 200 bytes in code there, against the old 2,048/128); the URL rule (old :47-67, user info and a query token) is model-routing's put (`model.row_invalid`), proved through this seat's door; the transcript encoder: the stream's bytes |
| `dispatcher.rs`, `mod.rs`, `error.rs`, `tables.rs` | 1,065 | dropped: the port's filling and receipt words; DISP-I7 kept (the answer is data) |

## What stays after an erase
Nothing of the seat's: it writes no row, keeps no answer of its entry, and its attempt is the unkept twin (a scan of every
stored row after a try finds no word of the answer).

## Not done, and why
- The exhaust record, the receipt naming the try, a try that had not sent sending once after a reopen, and a try whose
  request left not sent again after a reopen and ticks: agent-dispatch on rebuild.
- The definition's version: a resident agent's definition is read at its newest version (`// NAMES[agentdef]`) until
  `agentdef.seat_of` is in agent-definitions' names; then read the version the try names.
- A request over a real wire, the key placed by the broker: G19 and model-wire.
- A try whose attempt is held for an ask ends refused and asks nobody: a run that needs a person's yes for its call
  does not complete (H2D, DISP-N4).
- The words of a wake's cause row are not in the request: the seat reads no other pack's rows (JUDGE-N1); the request
  carries the instructions and the wakes BY REFERENCE. A read verb of each cause kind is needed for more.
- `used_a_secret` is true for every provider with a host: the seat cannot read whether its row names a login, and the
  port's bool cannot name which secret (the old code handed the refs of the secrets the binding placed).
- The run entry stays `Undo::Unstated`, not the guide's "a send is one-way": agent-dispatch's port part fixes it as
  reversible work that must not be held (a one-way entry is held for an ask and the run fails).

## Stand-ins of the tests
`dispatch` (agent-dispatch's port and a try that fills it; its Grant holds the three powers the seat's entry calls
and `tasks.cancel.force`), `agentdef` (`agentdef.get`), `wire` (a filler of `model.slot`, the shape of model-routing's own
test filler, keeping the host and the message texts of each request it sends; a class made before any send stores
none). The stand-in try reads a refused run entry as a failed try and ends done (NAMES[agent-dispatch]). `dispatch`
and `agentdef` give the `member` role their one verb: a member's try is held where the Owner's is not. No outside
service: the request never leaves the vault.

## Names others lean on
In `NAMES.md` of the job: the entries `seatendpoint.seat.{describe,run,note}`, the verb `seatendpoint.describe`, the
role `seat_endpoint`, the words.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: A cut after send ends with the end-not-known receipt word, never as nothing sent. Guard: `tests::a_cut_after_send_failure_ends_with_the_end_not_known_receipt_word`. Break: in `src/body.rs`, `receipt_of_a_failure`, `Timeout | CutAfterSend => Some(words::END_NOT_KNOWN),` becomes `Timeout | CutAfterSend => None,`.
- **cash leaves**: A held attempt ends the entry refused so no request leaves for the ended try. Guard: `tests::a_try_whose_attempt_was_held_for_an_ask_ends_refused_and_sends_nothing_again`. Break: in `src/body.rs`, `done_bytes`, `InnerCall::Held(_) => Err(Refusal::new(words::CALL_HELD_FOR_AN_ASK, "a call of this try was held for an ask: the try ends and nothing is sent")),` becomes `InnerCall::Held(_) => Ok(Err(words::ANSWER_NOT_AT_HAND)),`.
- **cash leaves**: A server error from the endpoint ends with the refused-by-endpoint receipt word. Guard: `tests::a_server_error_failure_ends_with_the_refused_by_endpoint_receipt_word`. Break: in `src/body.rs`, `receipt_of_a_failure`, `RateLimited | QuotaSpent | ServerError | Auth | SeatSignedOut | Empty | ContextExceeded | ContentFiltered => Some(words::REFUSED_BY_ENDPOINT),` becomes `RateLimited | QuotaSpent | ServerError | Auth | SeatSignedOut | Empty | ContextExceeded | ContentFiltered => None,`.
- **cash leaves**: A try for a switched-off or retired agent ends agent_off and sends nothing. Guard: `tests/seat_endpoint/main.rs::gate::a_try_for_an_agent_switched_off_or_retired_ends_agent_off_and_sends_nothing`. Break: in `src/body.rs`, `run`, `if !seen.on || seen.retired {` becomes `if false && (!seen.on || seen.retired) {`.
- **cash leaves**: A try is sent to an endpoint only when the agent's definition names this seat. Guard: `tests/seat_endpoint/main.rs::gate::a_definition_that_names_another_seat_sends_nothing`. Break: in `src/body.rs`, `run`, `if seen.fields.seat.as_ref() != Some(&PACK) {` becomes `if false && seen.fields.seat.as_ref() != Some(&PACK) {`.
