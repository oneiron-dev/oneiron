# pack-channels: notes after the first mend run

Three numbers, measured three times on the builders' machine (shared with other builders, load 22 to 28):
`cargo check -p pack-channels` after a one-line edit 0.47, 0.48, 0.51 s; `cargo test -p pack-channels` 2.1, 2.3,
2.3 s (54 tests); 3,606 lines of Rust in the crate: 1,362 the declaration, the forms and the body (1,226 before
this run), 959 the five pure modules ported from the old code with their own tests (not touched in this run), and
1,277 tests.

## What this run changed (a second reader read the first build against the old code)
- THE PACK'S OWN WAITING SEND IS OUT. `channels.cancel`, `channels.release`, the state `Waiting` and the key
  `channels.undo_window` are gone; `channels.send` declares its undo as it is, `OneWay`. A send leaves in its own
  act or is held by the Gate. A send that waited in a row of the pack and was released by the pack's own act could
  not carry the sender's admission, his audience or the approved revision of its source, and its release could be
  called by hand. Undo send is the core's one window (request CHAN-R2).
- A SEND IS BOUND TO ITS TURN. `EncodeRequest` names the turn's row and the version the send read (`source`,
  `source_revision`). The fill inside the vault is bound to that row (`BoundEnvelope::of_row`), and a platform pack
  binds its request outside to it: an erase or an edit of the turn stops a fill that is held and a request that
  was journalled and has not left.
- A SEND STAYS IN THE THREAD'S OWN PLACE. The thread's place is resolved first; the turn, the message a word is
  about and the delivery row are cut to it, not to the place the call was judged at.
- THE AUDIENCE IS THE THREAD'S. `channels.send` reads recipients; a thread's row holds its contacts' addresses; a
  frame that does not name exactly those is refused (`channels.recipients_differ`) before the platform is asked.
- WHO SPEAKS IS ASKED, NOT STORED. A thread's row has no field for an identity. At every send the body calls
  `identity.select` at the thread's own place and sends under its answer, or refuses (`channels.no_identity`).
- A TARGET IS A MESSAGE. Deliveries are keyed under their turn and their thread; a word about a message names the
  delivery that CREATED it, read by the key's prefix. What a word carries (text, a target, whether it creates a
  message) is data of the platform's `describe`, settled before anything is written or sent (`channels.no_target`).
- THE LOOK-UP IS DECLARED AS WHAT IT IS: the job `channels.look_up`. `channels.settle`, the brief's entry that only
  the core calls, is not declared and not built (request CHAN-R7).
- A DELIVERED SEND'S RECEIPT ENDS IN `channels.delivered_to_channel`.

## The gate, sentence by sentence (the pack brief, section 6)
| # | State | Proved by, or blocked by |
| --- | --- | --- |
| 1 | NOT PASSED as a whole | Proved: one request at the platform (counted at the platform: its send entry ran once for three calls of the same act, before the close and after the reopen), the delivery `delivered` with the service's id, and the receipt ends in `delivered_to_channel` (`a_send_makes_one_request_at_the_platform_its_delivery_is_delivered_with_the_services_id_and_the_same_call_again_sends_nothing`; with a real request on loopback `a_platform_that_owns_its_wire_sends_one_request_after_the_commit_and_the_look_up_settles_the_delivery_with_the_services_id`). Blocked: "a thread with one contact" is a contact of the core's (need G87; the thread's contacts here are addresses in its own row); "one intent, one receipt" in one commit with the delivery is request CHAN-R7 (on a platform that owns a wire the intent and the outcome are the platform pack's, and the delivery learns it by the look-up). |
| 2 | NOT PASSED | The door in (need G24), a secret that verifies a signature that came in (need G5), and a turn of talk: the pack `talk` is not built. No test stands in for it. |
| 3 | NOT PASSED as a whole | Proved: a send with no answer is `unknown`, and after a close and a reopen one tick looks it up by its key through the platform's `lookup` and settles it; nothing is sent twice; a platform that cannot tell is asked once (`a_send_whose_service_gave_no_answer_is_unknown_and_after_a_reopen_one_tick_looks_it_up_by_its_key_and_settles_it_and_nothing_is_sent_twice`; `a_send_whose_outcome_the_platform_cannot_tell_rests_unknown_and_is_never_sent_again`; `a_look_up_that_comes_before_the_outcome_was_heard_asks_again_and_the_delivery_is_settled_once_it_was`). Not built: the pull job. The look-up of the tests' platforms is a read of the platform pack's own rows, not a provider's route. |
| 4 | NOT PASSED as worded | Proved: with two platforms the thread's row picks the filler, and NO entry of the other is called, `describe` included; a word the filler does not carry is refused with the words it offers (`with_two_platforms_the_threads_row_picks_the_filler_and_the_other_is_not_called_and_a_word_it_does_not_carry_is_refused_with_the_words_it_offers`). Who speaks is `identity.select`'s answer, and where none fits nothing is sent (`who_speaks_in_a_thread_is_the_answer_of_identity_select_and_where_none_fits_nothing_is_sent`). Blocked: "the identity's row picks the filler" needs the real selector, the pack `channel-identity`, which is NOT BUILT; the tests answer `identity.select` with a stand-in that proves the pack asks, not how an identity is chosen. |
| 5 | NOT PASSED as a whole | Proved: a member who is not in the thread's place reads no thread and no delivery of it and sends nothing into it (`a_member_who_is_not_in_the_threads_place_reads_no_thread_and_no_delivery_of_it`); inside one world, a member of one room reads no thread and no delivery of the sibling room's thread (`a_member_of_one_room_reads_no_thread_and_no_delivery_of_the_thread_in_the_sibling_room`); a turn of a sibling room is not sent into the thread (`a_turn_of_a_sibling_room_is_not_sent_into_the_chosen_thread_by_a_call_at_the_place_that_holds_both`); a send is taken only for the thread's own contacts (`a_send_whose_frame_names_other_recipients_than_the_threads_contacts_is_refused_before_the_platform_is_called`). Blocked, the second half: the Gate reads a frame's recipients only to compare an envelope with them; it resolves no address to a person or a contact and judges no source against them, so a send whose frame names the true audience is applied whatever its sources (request CHAN-R4, need G87). Events and reactions are not built. |
| 6 | NOT PASSED as a whole | Proved: an erase of the turn removes its delivery row with the body switched off, and no stored row holds the turn's words (`an_erase_of_the_turn_removes_its_delivery_row_with_the_body_switched_off_and_no_row_holds_its_words`). Blocked: a reaction is a claim about a turn, and a claim cannot name a record (request CHAN-R3); no event is landed. |
| 7 | NOT PASSED | A contact and its stop marks (need G87); the landing of an event is not built. The stop word's own rules are tested as pure functions only. |
| 8 | NOT PASSED as a whole | Proved, a secret leaving: the platform's login is kept by the Owner with the core's verb, the platform pack's row holds its handle, the broker places it as a bearer in the one request that leaves, and no stored row holds a byte of it (`the_platforms_login_is_placed_by_the_broker_and_is_in_no_stored_row_and_in_nothing_this_pack_holds`). Blocked: money, a filler's own quote (need G73); text that comes in: the landing is not built. |
| 9 | NOT PASSED | The landing of a tap is not built; `channels.ask.answer_over_platform` is not declared (no code would read it). No test stands in for it. |
| owed | PASSED for what is built | "An erase reaches every stored word": a turn, a thread (its conversation's id and its contacts' addresses), a turn whose send waits at the send's own ask, a turn whose send is held at the platform pack's own ask (`an_erase_of_a_turn_whose_send_is_held_at_the_platforms_own_ask_leaves_no_word_and_nothing_is_sent`), and a turn whose request was journalled and has not left (`a_turn_erased_between_the_call_and_the_tick_stops_the_request_and_nothing_reaches_the_service`). |

Beside the gate: nothing waits in a row of the pack and a release or a cancel by hand finds no verb
(`no_send_waits_in_a_row_of_the_pack_and_a_release_or_a_cancel_by_hand_finds_no_verb`); a member's send, with no
power given by hand, asks the Owner exactly twice (request CHAN-R1) and leaves once
(`a_members_send_is_held_for_the_owner_and_leaves_once_after_his_two_yeses_with_no_power_given_by_hand`); a word
about a message names the delivery that created it, and a bare or misfit word is refused
(`a_word_about_a_message_names_the_delivery_that_created_it_and_a_bare_or_misfit_word_is_refused_before_it_leaves`).

## What a second reader should look at first
1. THE STAND-IN OF `identity.select` (`tests/channels/identity.rs`) answers by the thread's platform from a list
   its test gives it. The forms `SelectArgs` and `Selected` are this pack's reading of the channel-identity brief,
   section 2 (`NAMES[channel-identity]`): when that pack publishes its names, the call changes to them.
2. A member's one send asks the Owner twice (CHAN-R1). One request leaves.
3. The contacts of a thread are addresses the binder wrote. They decide who the Gate is TOLD the send reaches;
   the Gate does not yet judge a source against them (CHAN-R4).
4. `channels.thread.bind` cannot bind again or unbind: Memory's `put_record` only inserts, and the record's id is
   the fingerprint of the platform and the conversation. Not mended in this run (see "Not done").
5. If the act of a send is refused AFTER the platform's entry was applied (a stale row, a refused write), a
   message left and no delivery row says so. The same call again gives the platform's answer again and writes the
   row; a platform pack sends once under one key (the tests' wire platform keeps it).
6. After the erase of a turn whose request was journalled, the ticks that follow show one refusal
   `memory.not_shown` whose act this run did not trace (the tests' wire platform's outcome entry, or the core).
7. `channels.read` by state scans the delivery table whole; by turn it reads a prefix.

## From the old code
| Piece (the brief, section 3) | Old lines | New lines | State |
| --- | --- | --- | --- |
| A send: the delivery row and its states, the outcome (`reaction/outbound.rs`; cases `outbound/send_lookup.rs`) | 142 + 143 | 282 (`body/send.rs`) | built; the cancel waits for the core's undo-send window |
| The vocabulary of sends and what a platform carries (`outbound/manifests/channels.rs`, `outbound/manifests.rs`) | 845 | 11 (`vocabulary.rs`) and the forms of `describe` | built: the eleven builders in code are data each platform pack answers with, now with each word's payload |
| The declaration (`reaction/mod.rs`, `surface_event/mod.rs`, the verb-wire and record forms) | 507 | 108 + 199 + 486 (`declaration.rs`, `lib.rs`, `forms.rs`) | built for what the body does |
| The five PORT rows (the reaction's chain, reading reactions, a mirrored reaction, an event's checks, a stop word) | 2,513 | 482 (and 477 of their tests) | pure rules ported; no verb calls them; the second reading's eight lines on them (27 to 34) are the NEXT run's |
| A landed event becomes a turn and wakes an agent (`surface_event/handoff.rs` and three more) | 1,735 | 0 | not started |
| The four DROP rows and the two files placed on 1 Dec | 1,888 | 0 | not carried |

The stand-ins. The tests' wire platform speaks the old Slack adapter's wire, copied from the old code: the route
`POST /api/chat.postMessage` and the bearer login from `crates/oneiron/src/outbound/served_sink.rs` (`slack_send`)
and `outbound/served_sink/host.rs` (`SLACK_API_BASE`); the request's `channel` and `text` from
`crates/oneiron/src/channel_identity_provider/slack_adapter.rs` (`persona_outbound_body`); the answers as
`slack_send` reads them (`ok` with `channel` and `ts`: the message `slack:<channel>:<ts>`; `ok` false with `error`:
failed `slack_<error>`; a success that does not read: nobody can tell; status 429 with `retry-after`: a rate
limit). It advertises one word, `send`, the one route it carries. The rate limit's wait cannot be read by a pack
today (request CHAN-R6), so the old rule of FIX 8818 (a rate-limited send stays queued for the wait) is a real
Slack platform pack's to keep once it can. The rows platform of the tests (`tests/channels/platform.rs`) is no
wire: it writes one row for each send it took and logs every call of every entry; its words are those of the old
Telegram manifest.

## What stays after an erase, and why
- Of a turn: no row of this pack. Its delivery rows name it as their source and go with it; a held fill and a
  journalled request that rest on it are dropped with what the Gate kept of them. The Gate keeps the answer of
  `channels.send` for a repeat of the call: the delivery's key, a state and the service's id, no word.
- Of a thread: no row of this pack. Its deliveries stay: they name the thread by its key and hold no address and
  no id of the conversation. The platform pack's own rows are that pack's.

## Not done, each with its reason
- UNDO SEND waits for the core's window (request CHAN-R2): no cancel, no wait.
- `channels.thread.bind` binding again or to nothing (the second reading's line 26): not done in this run; it
  needs a move of Memory's that replaces or archives a record under the same id.
- The eight lines of the second reading on the five ported modules (27 to 34): the next run's.
- `channels.land`, the job `channels.pull`, the kind `channels.event` and their keys: not declared, not started
  (the pack `talk`, the names of `agent-dispatch`, needs G24, G5, G87).
- `channels.reaction` and the reads of pills and signals: request CHAN-R3. The word `react` reaches the platform
  with its mark and writes no claim.
- `channels.settle` as the brief says it: request CHAN-R7. The audience judged by the Gate: CHAN-R4. One ask for
  one send: CHAN-R1. The wait of a rate limit: CHAN-R6. Money: need G73. The notifier: need G84.
- `decode`, `sender_check` and `pull_plan` are declared operations of the port that no verb calls yet.

## The names other packs lean on
The send `channels.send` (input `SendArgs` and the frame's recipients, answer `Sent`; refusals
`channels.word_not_carried`, `channels.no_platform`, `channels.no_identity`, `channels.not_bound`,
`channels.no_such_turn`, `channels.no_such_delivery`, `channels.no_target`, `channels.recipients_differ`); the row
`channels.delivery` (form `Delivery`; key: the fingerprints of its turn's and its thread's keys, then the id of the
act of its send; states `DeliveryState`); the record `channels.thread` (form `Thread`); the key
`channels.lookup.after_ms`; the job `channels.look_up`; the receipt word `channels.delivered_to_channel`; the port
`channels.platform` with `describe`, `encode`, `decode`, `sender_check`, `pull_plan`, `lookup`. Every form is in
`src/forms.rs`, postcard, fields in the order written, every field always written. A platform pack: one verb per
operation it fills; its `encode` entry is a write of the class of a send that sends once under one key, BINDS its
request outside to `EncodeRequest::source` at `source_revision`, and keeps what became of it for `lookup`
(`tests/channels/wire.rs` is a model of such a pack with a request on loopback).

Files opened outside the crate in this run: about 30 (the guide, the mail pack's send, the contract's body and
declaration, the Gate's effect and nested call, the test set-up, the shared pages on the core, four old files).
