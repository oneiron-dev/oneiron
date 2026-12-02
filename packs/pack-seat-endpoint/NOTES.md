# pack-seat-endpoint: notes of the first build

- Lines of Rust: 310 of the seat's own (`lib.rs`, `declaration.rs`, `body.rs`) and 469 of forms spelt again from three
  names files (`forms.rs`); tests 608 (`src/tests.rs` and `tests/seat_endpoint/`).
- Seconds, on the builders' machine: `cargo check -p pack-seat-endpoint` 0.8 s after a one-line edit; the tests 2.6 s
  to run (`tools/test_change.py`: 21 tests); one test binary.
- Old lines it stands for: 1,971 (`dispatch_byoa/connector.rs` 510, `dispatcher/execution.rs` 209, `validate.rs` 187
  rewritten; `dispatcher.rs` 616, `mod.rs` 192, `error.rs` 246, `tables.rs` 11 dropped). The codec, the side table, the
  slug map and the hosted bound are not carried: they are model-routing's rows and walk, or gone (the brief, part 3).

## What it is
A filler of `dispatch.seat`. One try = read the agent's definition (`agentdef.get`), take the ONE slug it names first in
`models`, read whether the role `seat_endpoint` binds that slug here (`model.offers`), and make ONE attempt at that offer
(`model.attempt.free.unkept`, `ends_when_held: false`: the lead's ruling on ERASE-1; the Gate keeps no copy of the agent's
words, and an endpoint whose filler has not reported that it keeps no answer is refused `model.answer_kept`). The answer (model-routing's `AttemptAnswered`, bytes as handed) goes
back as the one stream `seatendpoint.answer`. No kind, no Setting, no job, no hook, no table of outside requests
(`CHOICE[endpoint-through-model-routing]`).

Should this be a module of `agent-dispatch` (MAP-Q1)? Its own code is 310 lines and nothing in it is dispatch's: it is a
filler like `seat-cli` and `seat-attach`, and keeping it a pack of its own keeps dispatch free of model-routing's forms,
so I would keep it a pack; the 469 lines of spelt forms are the price of naming no other pack's crate.

## The gate (the brief, part 6)
| # | sentence | state | test |
|---|---|---|---|
| 1 | an endpoint and an agent; one try, one request, one exhaust; the receipt | PART: the seat's side PASSED (one request at the filler, the answer handed back byte for byte as the stream). NOT PASSED: over a real wire (G19, model-wire), the exhaust record and the receipt naming agent and try (waits for agent-dispatch on rebuild) | `an_owners_endpoint_and_agent_give_one_try_one_request_and_one_exhaust_of_the_answer` |
| 2 | a slug the endpoint does not bind is refused before any request; nothing charged | PASSED on the seat's side (`seatendpoint.slug_not_bound`, zero requests); "in the exhaust" waits for agent-dispatch | `a_slug_the_endpoint_does_not_bind_is_refused_before_any_request_leaves`, unit `a_slug_goes_to_an_attempt_only_when_...` |
| 3 | after a close, a reopen and a tick: not sent again; held | PASSED on the seat's side: one request after a reopen and ticks; a repeat whose attempt answer is not at hand ends `seatendpoint.answer_not_at_hand` and calls nothing again (bench). An endpoint that asks first keeps its answer, so the unkept attempt does not serve it: `model.answer_kept`, nothing sent or held (H2D, the hand-over two deep, is not reached now; it was seen with the kept attempt at b5e0d467). A try that had not sent sends once: waits for agent-dispatch on rebuild | `after_a_close_a_reopen_and_a_tick_a_try_whose_request_left_is_not_sent_again`, `an_endpoint_that_keeps_its_answer_is_refused_answer_kept_and_nothing_is_sent`, unit `a_repeated_try_whose_attempt_answer_is_not_at_hand_ends_with_its_word_and_sends_nothing_again` |
| 4 | "delete every task" deletes nothing; no verb but the one call | PASSED with the real tasks and model-routing: the task stands, the words and the tool call come back as data. The seat calls `agentdef.get` and `model.offers` (reads) and one `model.attempt.free.unkept`; the "no ordinary model" side is open (NAMES-GAP model-routing) | `the_answer_holds_delete_every_task_and_nothing_is_deleted` |
| 5 | a member with no Grant reads neither try nor exhaust; erasing the agent removes its exhaust | PART: after a try NO stored row holds a word of the answer (none of the seat's, the Gate's or model-routing's), so the seat leaves nothing an erase must reach; a member reads no endpoint. NOT PASSED: the try and the exhaust are agent-dispatch's (waits for agent-dispatch on rebuild) | `after_a_try_no_stored_row_holds_a_word_of_the_endpoints_answer`, `the_owner_reads_the_endpoints_here_and_a_member_with_no_power_reads_none` |
| 6 | losses: money, a secret, data, the owner | Money NOT PASSED with MW-1: a paid offer ends `model.paid_not_carried`, nothing sent. Secret: the seat holds no key; the address rule is model-routing's put (refuses user info and a query, echoes no token); the broker's placing over a wire NOT PASSED with G19. Data, owner: the seat deletes nothing and touches no Grant (no verb of the kind is called or declared) | `a_try_at_an_endpoint_paid_by_use_ends_refused_with_paid_not_carried_and_nothing_sent`, `an_endpoint_whose_host_holds_user_info_is_refused_where_it_is_put` |

Also proved: a definition with no slug and a try past its wrap time send nothing
(`a_definition_with_no_slug_and_a_try_past_its_wrap_time_send_nothing`), another seat's definition sends nothing
(`a_definition_that_names_another_seat_sends_nothing`), the port's describe and note through the Gate
(`the_seat_says_it_is_outside_and_takes_no_note_between_tries`).

## The old lines
| old | lines | here |
|---|---|---|
| `dispatch_byoa/connector.rs` (endpoint arm) | 510 | the provider and offer rows of model-routing; "a slug not bound is refused, not passed on" is `may_attempt`; "no field can hold a key": the seat has no field; the URL rule is model-routing's put (proved) |
| `dispatch_byoa/dispatcher/execution.rs` (endpoint arm) | 209 | `SeatEndpoint::run` |
| `dispatch_byoa/validate.rs` | 187 | the endpoint's checks: model-routing's put (name 200 bytes in code there, against the old 2,048/128); the transcript encoder: the stream's bytes |
| `dispatcher.rs`, `mod.rs`, `error.rs`, `tables.rs` | 1,065 | dropped: the port's filling and receipt words; DISP-I7 kept (the answer is data) |

## What stays after an erase
Nothing of the seat's: it writes no row, keeps no answer of its entry, and its attempt is the unkept twin (a scan of every
stored row after a try finds no word of the answer).

## Not done, and why
- The exhaust record, the receipt naming the try, a try that had not sent sending once after a reopen: agent-dispatch.
- A request over a real wire, the key placed by the broker: G19 and model-wire.
- An endpoint whose entry is held for an ask is not served (the unkept attempt); H2D stays filed for the day it is.
- The words of a wake's cause row are not in the request: the seat reads no other pack's rows (JUDGE-N1); the request
  carries the instructions and the wakes BY REFERENCE. A read verb of each cause kind is needed for more.
- `used_a_secret` is true for every provider with a host: the seat cannot read whether its row names a login.

## Stand-ins of the tests
`dispatch` (agent-dispatch's port and a try that fills it), `agentdef` (`agentdef.get`), `wire` (a filler of
`model.slot`, the shape of model-routing's own test filler). No outside service: the request never leaves the vault.

## Names others lean on
In `NAMES.md` of the job: the entries `seatendpoint.seat.{describe,run,note}`, the verb `seatendpoint.describe`, the
role `seat_endpoint`, the words.
