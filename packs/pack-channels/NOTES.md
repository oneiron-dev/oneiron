# pack-channels: notes of the first build

Three numbers, measured three times on the builders' machine (shared with other builders, load 37 to 45):
`cargo check -p pack-channels` after a one-line edit 0.46, 0.48, 0.50 s; `cargo test -p pack-channels` 3.5, 3.8, 4.2 s
(48 tests); 3,208 lines of Rust in the crate: 1,708 code (1,226 the declaration, the forms and the body; 482 the
five pure modules ported from the old code) and 1,500 tests.

## What is built
The binding of an outside conversation to a place (`channels.thread.bind`), the send (`channels.send`) with its
delivery row and its eight states, its cancel inside the undo window (`channels.cancel`), its release when the
window closes (`channels.release`), the look-up of an outcome that is not known (`channels.settle`), and the reads
of threads, of a turn's deliveries and of what a platform carries (`channels.read`). The port `channels.platform`
with its six operations and their forms.

How a send works. A platform is a pack that fills the port, and it OWNS ITS WIRE: its own declared outside
requests, its own login rows, its own outcome entry. This pack shapes no outside request (a host it would learn
at run time cannot be declared). `channels.send` asks the thread's platform what it carries (`describe`), then
hands it the word (`encode`): the entry that fills `encode` is the send at the platform, a write of the class of a
send. The delivery is `delivered` only from an answer that names the service's id of the message; `failed` with
the platform's reason; `sending` when the platform journalled its request; `unknown` when no answer came. For
`sending` and `unknown` the job `channels.settle` is armed for that one delivery: it asks the platform's `lookup`
by the send's key and settles the row. It never sends. A platform that cannot tell leaves the delivery `unknown`,
at rest; one whose request is still leaving is asked again.

## The gate, sentence by sentence (the pack brief, section 6)
| # | State | Proved by, or blocked by |
| --- | --- | --- |
| 1 | NOT PASSED as a whole | Proved: one request at the platform, the delivery `delivered` with the service's id, the same call again sends nothing before the close and after the reopen (`a_send_makes_one_request_at_the_platform_its_delivery_is_delivered_with_the_services_id_and_the_same_call_again_sends_nothing`; with a real request on loopback `a_platform_that_owns_its_wire_sends_one_request_after_the_commit_and_the_look_up_settles_the_delivery_with_the_services_id`). Blocked: a body cannot name the word its receipt ends in (need SLATE-CR-3, also filed as CLIP-N3), so no receipt ends in `delivered_to_channel`; a thread has no contact (need G87). |
| 2 | NOT PASSED | The door in (need G24), a secret that verifies a signature that came in (need G5), and a turn of talk: the pack `talk` is not built. |
| 3 | NOT PASSED as a whole | Proved: a send with no answer is `unknown`, and after a close and a reopen one tick looks it up by its key through the platform's `lookup` and settles it; nothing is sent twice (`a_send_whose_service_gave_no_answer_is_unknown_and_after_a_reopen_one_tick_looks_it_up_by_its_key_and_settles_it_and_nothing_is_sent_twice`; `a_send_whose_outcome_the_platform_cannot_tell_rests_unknown_and_is_never_sent_again`; `a_look_up_that_comes_before_the_outcome_was_heard_asks_again_and_the_delivery_is_settled_once_it_was`). Not built: the pull job (see "Not done"). |
| 4 | PASSED, with one name open | `with_two_platforms_the_threads_row_picks_the_filler_and_the_other_is_not_called_and_a_word_it_does_not_carry_is_refused_with_the_words_it_offers`. The row that names the filler is the thread's own: the identity's row is the pack `channel-identity`'s, whose names are not published yet (`NAMES[channel-identity]`). |
| 5 | NOT PASSED as a whole | Proved: a member who is not in the thread's place reads no thread and no delivery of it, and sends nothing into it (`a_member_who_is_not_in_the_threads_place_reads_no_thread_and_no_delivery_of_it`). Blocked: the audience of a send worked out by the Gate from the place's roster (request CHAN-R4); events and reactions are not built. |
| 6 | NOT PASSED as a whole | Proved: an erase of the turn removes its delivery row with the body switched off, and no stored row holds the turn's words (`an_erase_of_the_turn_removes_its_delivery_row_with_the_body_switched_off_and_no_row_holds_its_words`). Blocked: a reaction is a claim about a turn, and a claim cannot name a record (request CHAN-R3). |
| 7 | NOT PASSED | A contact and its stop marks (need G87); the landing of an event is not built. |
| 8 | NOT PASSED as a whole | Proved, a secret leaving: the platform's login is kept by the Owner with the core's verb, the platform pack's row holds its handle, the broker places it in the one request that leaves, and no stored row holds a byte of it; no form of the port and no row of this pack has a field for a login (`the_platforms_login_is_placed_by_the_broker_and_is_in_no_stored_row_and_in_nothing_this_pack_holds`). Blocked: money, a filler's own quote (need G73); text that comes in: the landing is not built. |
| 9 | NOT PASSED | The landing of a tap is not built, and no code of the pack answers an ask from a platform. |
| owed | NOT PASSED at one door | "An erase reaches every stored word": proved for a turn and for a thread with the body switched off, and for a turn whose send waits at the send's own ask (the three tests named below). NOT PASSED for a member's send held at the platform pack's own ask (request CHAN-R5, point 1 below). |

Beside the gate, 48 tests in all (20 through the base host, 28 of the pure parts and the declaration): the undo of a send is true (`inside_the_undo_window_a_send_waits_and_its_cancel_takes_it_back_and_nothing_reaches_the_platform`, `when_the_undo_window_closes_the_word_leaves_once`, `an_edit_that_waited_inside_the_undo_window_still_names_its_message_when_it_leaves`); a member's send is held and leaves once (`a_members_send_is_held_for_the_owner_and_leaves_once_after_his_yes`); a turn erased while its send waits is not sent (`a_turn_erased_while_its_send_waits_for_the_owners_answer_is_not_sent_and_no_row_holds_its_words`); an erase of a thread (`an_erase_of_a_thread_leaves_its_conversations_id_and_its_address_in_no_row_of_the_pack_or_of_memory`); a word about a message the platform never got is refused (`an_edit_names_the_services_id_of_the_message_its_turn_became_in_the_same_thread`); a waiting send whose thread was erased fails with no route (`a_waiting_send_whose_thread_was_erased_fails_with_no_route_and_nothing_is_sent`).

## What a second reader should look at first
1. AN ERASED TURN'S WORDS CAN STILL LEAVE (request CHAN-R5). A member's send is asked twice today: for
   `channels.send`, and again for the platform pack's own send entry (request CHAN-R1). While the second ask is
   open the fill's request, with the turn's words, is a row of the Gate's held acts. An erase of the turn does not
   reach it, and after the yes the fill runs: the platform takes the message, then `channels.send` ends refused
   and no delivery row stands. Steps: a member sends; yes; erase the turn; yes. At the first ask the erase holds
   (the test above). No way round is built.
2. A member's one send asks the Owner twice (CHAN-R1). One request leaves.
3. The undo window is this pack's own key. The core has one undo-send window, but a body is handed only the keys
   its own pack declared, and the Gate holds no send for a window; naming the core's key would declare an undo
   the body cannot apply. With `channels.undo_window` above 0 the release is the pack's own act of the class of a
   send and the Owner is asked again when the window closes (request CHAN-R2). A reaction does not wait.
4. If the act of a send or of a release is refused AFTER the platform's entry was applied (a stale row, a refused
   write), a message left and no delivery row says so. The same call again gives the platform's answer again and
   writes the row; a release that fires again reaches the platform under the same key, and a platform pack sends
   once under one key (the rule is in the port's forms; the tests' wire platform keeps it; no door of the tests
   makes a second call under one key, so it is not proved by a count).
5. The reads scan the delivery table whole and filter by turn. Nothing is built for speed. Two of the eight
   states of a delivery are written by no code today: `held` (the Gate holds the act itself, and no row is
   written while it waits) and `suppressed` (every thread names a platform).
6. `channels.thread.bind` names no undo (a thread is a record: Memory's archive or erase takes it back), so a
   member's binding is asked.

## From the old code
| Piece (the brief, section 3) | Old lines | New lines | State |
| --- | --- | --- | --- |
| A send: the delivery row and its states, the cancel, the outcome (`reaction/outbound.rs`; cases `outbound/send_lookup.rs`) | 142 + 143 | 233 (`body/send.rs`) | built |
| The vocabulary of sends and what a platform carries (`outbound/manifests/channels.rs`, `outbound/manifests.rs`) | 845 | 19 (`vocabulary.rs`) and the forms of `describe` | built: the eleven builders in code are data each platform pack answers with |
| The declaration (`reaction/mod.rs`, `surface_event/mod.rs`, the verb-wire and record forms) | 507 | 110 + 180 + 450 (`declaration.rs`, `lib.rs`, `forms.rs`) | built for what the body does |
| The reaction as a claim; reading reactions; a mirrored reaction; an event's checks; a stop word (the five PORT rows) | 2,513 | 482 (and 477 of their tests) | the pure rules are ported by a second builder and merged, with four rules put right after the merge; no verb calls them yet |
| A landed event becomes a turn and wakes an agent (`surface_event/handoff.rs` and three more) | 1,735 | 0 | not started |
| The four DROP rows and the two files placed on 1 Dec | 1,888 | 0 | not carried |

Rules of `outbound/send_lookup.rs` and where each went: the wait of 60 seconds before the look-up of a send with
no answer is the default of `channels.lookup.after_ms`; "sent" is `Taken` with the service's id; "the provider
has no such send" is `NotThere` and settles `failed`; "nobody can tell" leaves `unknown`; "the provider drops a
resend for now" has no answer of its own because this pack never sends again: it is `CannotTell`. The bound of
10 seconds on one look-up's request is the platform pack's wire. "A later executor first looks itself up" is the
rule that a platform pack sends once under one key. The engine's send id is the id of the act of `channels.send`.

## What stays after an erase, and why
- Of a turn: no row of this pack. Its delivery rows name it as their source and go with it. The Gate keeps the
  answer of `channels.send` for a repeat of the call: the delivery's key, a state and the service's id of the
  message, no word. The platform pack's own rows are that pack's.
- Of a thread: no row of this pack. Its deliveries stay: they name the thread by its key and hold no address and
  no id of the conversation.
- Not reached today: the request of a fill held at a platform's ask (point 1 above).

## Not done, each with its reason
- `channels.land`, the job `channels.pull`, the kind `channels.event` and their keys (`channels.pull.every`,
  `channels.stop.words`, `channels.ask.answer_over_platform`): not declared, not started. The checks of an event
  and the stop word are ported and wait for it; the turn a message becomes is `talk`'s, which is not built; the
  wake is `agent-dispatch`'s, whose names are not published; the contact and its stop mark are need G87. The
  forms of the landing are fixed in `forms.rs`. It is the next piece.
- An erase of a turn whose send is held at the platform pack's own ask: request CHAN-R5 (point 1 above).
- The guard of the old FIX 15412 for an imported message (it names who its source says spoke, so it is not the
  reader's own turn) is the rule of the body that picks a reader's own turns: not built.
- `channels.reaction` and the reads of pills and signals: request CHAN-R3. The word `react` reaches the platform
  and writes no claim.
- The words a receipt ends in: need SLATE-CR-3. The state is in the answer and in the delivery row.
- The notifier's fill and a notice that is no ask (need G84); the pull armed for one identity (G81) and a
  Setting at one identity (G80) wait for the pull job; the mode of a send by the identity that speaks (G172).
- `decode`, `sender_check` and `pull_plan` are declared operations of the port that no verb calls yet.

## The names other packs lean on
The send `channels.send` (input `SendArgs`, answer `Sent`, refusals `channels.word_not_carried`,
`channels.no_platform`, `channels.not_bound`, `channels.no_such_turn`); the row `channels.delivery` (form
`Delivery`, key: the id of the act of its send, states `DeliveryState`); the record `channels.thread`; the keys
`channels.undo_window` and `channels.lookup.after_ms`; the port `channels.platform` with `describe`, `encode`,
`decode`, `sender_check`, `pull_plan`, `lookup`. Every form is in `src/forms.rs`, postcard, fields in the order
written, every field always written. A platform pack: one verb per operation it fills; its `encode` entry is a
write of the class of a send that sends once under one key and keeps what became of it for `lookup`
(`tests/channels/wire.rs` is a model of such a pack with a request on loopback).

The stand-ins. The words the test platforms carry and their facts are those of the old Telegram manifest. The
loopback service answers as that service's `sendMessage` does by its own pages: status 200 and a JSON object with
`ok` and a `result` that holds the `message_id`. Its look-up has the two shapes the old code names: a service that
finds a message by the sender's own key, and one that cannot tell.

Files opened outside the crate: about 40 (the guide, the two living packs, the example packs and the set-up of
`proofs-host`, the contract `core-pack-api` with the rows and declarations it names again, five files of the Gate
and of Setting read to settle what the core does with an undo window and with a held fill).
