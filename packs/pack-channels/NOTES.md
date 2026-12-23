# pack-channels: notes after the fourth mend run

Three numbers, measured on the builders' machine (shared with other builders, load about 30); the fifth mend
run measured each once: `cargo check -p pack-channels` after a one-line edit 1.2 s; the pack's tests 2.8 s to
build and 2.3 s to run (85 tests: 43 unit, 42 through the base host); 5,048 lines of Rust in the crate (3,303
under `src/`, 1,745 under `tests/`). The fifth mend run changed, under `src/`, 31 lines (17 taken out), and
added 127 lines of tests (the two doors of `tests/channels/audience.rs` and the test pack that writes their turns).

## The reaction is one kind, and Talk's (row talk-reactions-put-take-back-and-read-with-each-message)
- A MARK PUT IN A ROOM AND A MARK A PLATFORM MIRRORS ARE ONE KIND AND ONE LIST: the claim kind `talk.reaction` that
  `pack-talk` declares (`kinds::REACTION` names it here), stated about a turn or one message of it through
  `MemoryCalls::state_claim_about_record` (need CHAN-R3, answered). This pack declares no kind of its own for it and
  keeps no second store.
- THE CHAIN'S RULES AND THEIR TWO FORMS (`ReactionEntry`, `Reactor`) MOVED to `core_pack_api::reaction_chain`, word
  for word, because two packs call them. `reaction_chain` and `forms` name them again here, and the rules' tests
  stand in this pack as they stood.
- STILL NOT BUILT: a mark sent to a platform, and a platform's mark landed (G24). `reaction_mirror.rs` (where
  a mirrored fact may land) and `reaction_read.rs` (the pills and the names of a line) wait for it.

## OPEN after the fourth mend run (read this first)
- THE TURN IS EDITED (not erased) WHILE A SEND WAITS FOR THE OWNER'S ANSWER: his yes is not stopped by it
  (request CHAN-R9). SINCE THE THIRD MEND RUN the fill's envelope names ONE row, the thread's binding row; before
  it, it named the turn's row, and an edit of the turn ended a held fill. So an EDIT of the turn while its fill
  waits no longer ends the fill: where the send itself is held (a member's send), its body runs after the yes and
  reads the turn as it stands then; where a fill is held, the request the Gate kept leaves. Either way the words
  that leave need not be the turn's words as he was asked about them. An ERASE of the turn still ends it, by the
  core's rule for a row the act read. OF THE TWO, THE ERASE IS CHECKED IN A TEST
  (`an_erase_of_a_turn_whose_sends_fill_waits_for_the_owner_leaves_no_word_and_nothing_is_sent`, and at the
  send's own ask `a_turn_erased_while_its_send_waits_for_the_owners_answer_is_not_sent_and_no_row_holds_its_words`);
  THE EDIT IS NOT: the turn of the tests is a note, and no verb of that pack edits one; said here from the code,
  not seen. Waits for an envelope of more than one row (the core's newest page still names it as not built).
- THE AUDIENCE IS NOT JUDGED BY THE GATE FOR THE THREAD'S CONTACTS (request CHAN-R4); SINCE THE FOURTH MEND RUN
  THE SEND FAILS CLOSED ON THE PLACE. The send declares what the mail pack's send declares (`reads_recipients`,
  and `ShownTo::Caller` by default): the Gate judges the source turn for the caller. The body's check that the
  frame's recipients are exactly the contacts of the binding is an equality of addresses, not a judgement of what
  a contact may be shown. Until the Gate judges a named audience of contacts, the body sends a turn only when it
  is kept AT the thread's own place and refuses one kept at a narrower place inside it
  (`channels.narrower_turn`, before the platform is asked anything). SINCE THE FIFTH MEND RUN THE LEVEL AND THE
  SOURCE ARE COMPARED TOO, with the same word: a turn above the level a row with no stamp has
  (`level::UNSTAMPED`; restricted and sealed) is refused, and so is a turn whose direct source
  (`MemoryCalls::sources_of`) is not a record at the thread's own place at such a level, or is not shown to the
  act. These are rules of the row's place, level and direct sources and prove no more: whether each contact may
  read a plain turn kept at the thread's own place is still not judged by anyone, a source of a source is not
  followed, and the Gate's sight of a member reaches the restricted level, so the body refuses more than the
  Gate would show a member (it fails closed).
- THE DESTINATION IN USE IS HELD BY NO ROW (the second reading's line 25): a thread's key is still made from its
  first destination, two threads can be bound to one destination by a bind again, and a first destination let go
  cannot start a new thread. Not built in this run: the row keyed by the destination has to go with its thread's
  erase, which asks for a row and its source in one batch; that call's way through the Gate was not proved in this
  run, and a half-built reservation would leave rows an erase misses.
- A FILLER'S KEPT ANSWER OUTLIVES THE THREAD'S ERASE (request CHAN-R10, new). The Gate keeps the answer of the
  platform pack's `encode` entry for a repeat; the erase of the thread does not take it (seen: `gate.call` held the
  platform's id of the message, which holds the conversation's id, after a confirmed erase and eight ticks). Until
  the core takes it, the port's rule is that a platform pack declares that entry's answer as not kept
  (`answer_not_kept: true`). The rule is stated in `PACK.md` under the port, which a platform's builder reads;
  both of the tests' platforms declare it, and with it no table of the Gate's holds the id.
- A WIRE'S FILLER CANNOT SAY "THE OWNER IS ASKED": the new answer of the look-up, "waits for a person", is proved on
  the tests' row platform. A platform that owns a wire does not read that the Gate holds an ask about its request
  (the read of the outcome of a held act is not in the core), so on the tests' wire platform a send whose answer
  was lost still reads `sending` and is asked again every 60 seconds.
- A METERED WORD IS REFUSED, NOT CARRIED (the second reading's line 28): the send of a word the platform says costs
  money ends `channels.metered_word` before the platform's send entry is called. Carrying it waits for the core's
  hold of a platform's quote (need G73) and for the undo-send window (CHAN-R2).
- NOT REACHED, each as the second reading left it (its line numbers): 21,
  20, 22, 23, 30, 18, 19 (the old rules of the pure modules the reading names: none carried in this run), 17 (the
  wire stand-in still accepts any body and a call with no bearer, and its recovery of a send reads the fixture's
  own rows, not the provider), 24 (the quadratic fold over a turn's reactions: no code for speed now, by the
  beacons), 29 (`turn_at` takes any record of Memory's as a turn: it waits for the names of the pack `talk`), and
  the LOW lines 32 to 37.

## What the fourth mend run changed (the two HIGH lines that stood after the third, and two small ones)
- AN UNBIND IS A STATE OF THE BINDING ROW, NOT A DELETE (`forms::BindingState`, `read::bind`). The row holds
  `Bound(destination, contacts)` or `Unbound { at }`. An unbind writes `Unbound` at the same key, expecting the
  row as the act read it; a row written again travels between the machines of a vault, and a row a body deletes
  came back from the other machine with its contacts, so that a send left to a conversation the Owner had
  unbound. Every reader of a binding goes through `read::binding_at`, which reads `Unbound` as not bound: a send
  is refused with `channels.not_bound`, `channels.read` does not list the thread, a held fill bound to the row's
  version ends. A later bind writes over the state and names contacts, as a bind to a new destination does. The
  state holds its moment and nothing of the destination. The thread's erase takes the row in either state.
  This is built around the core's delete that does not travel, by leave for a row whose return would send. It was
  the pack's only delete.
- A TURN KEPT NARROWER THAN ITS THREAD IS NOT SENT (`send::turn_at`, `channels.narrower_turn`): the send fails
  closed until the Gate judges a send's audience (CHAN-R4). See the open line above for what this does not prove.
- A TURN AT A HIGHER LEVEL, OR WRITTEN FROM A NARROWER SOURCE, IS NOT SENT (the fifth mend run; `send::turn_at`,
  the same word): the reading's line on the level and the lineage of a turn kept AT the thread's place. Checked
  at the call and again when the fill's request is made (`request_of`). Tests: `tests/channels/audience.rs`.
- THE PORT'S RULE `answer_not_kept` IS IN `PACK.md`, under a part for a platform pack, and the tests' wire
  platform declares it. A test of the thread's erase on the wire platform was added; it is green with and
  without the declaration (that platform's `encode` answers "leaving" and the id comes by the look-up), so the
  test that is red without the declaration is still the rows platform's.
- Each new door test was run before its mend and seen to fail: the two-machine unbind (the send left), the erase
  of an unbound thread (no row of a state stood), the narrower turn (the send was done). The pinned test of
  today's fault on two machines is gone: it is the first of these, turned round.
- THE STORED FORM OF THE BINDING ROW CHANGED AGAIN (a state where the bare struct stood): the pack has not
  landed and no vault holds a row of it.

## What the third mend run changed (the second reading's lines 2 to 7, 26, 27, 28 and 31)
- A DELIVERY KEEPS ITS ROUTE (`forms::Route`): the version of the thread's binding row as the send read it, the
  conversation, the address that spoke. A word about a message (edit, reply, react) takes its target only from a
  delivery whose platform and route are the thread's binding as it reads now; else `channels.target_elsewhere`,
  and nothing is sent (`send::target_of`). The delivery names its thread as a source beside its turn: the erase of
  either takes the row, with its route and the platform's id of the message.
- A SEND'S FILL IS BOUND TO THE THREAD'S BINDING ROW (`send::send`, `BoundEnvelope::of_row`), no longer to the
  turn's. A bind again or an unbind while a send waits for the Owner sends nothing under his yes; a bind again makes
  the fill ask again, for the binding as it stands. The turn's erase ends a held fill by itself: the body reads the
  turn's row before it calls the port.
- ONCE THE FILLER'S ACT IS DONE THE SEND DOES NOT END REFUSED (`send::carry`): an answer that does not read as the
  port's form is a delivery in the unknown state, with its route, settled by the look-up.
- THE SEND'S ANSWER NAMES NO ID OF THE PLATFORM (`forms::Sent`): the delivery row's key and its state. The id
  stands in the delivery row alone.
- THE CONTACTS BELONG TO THE BINDING (`forms::BindingRow`, `read::bind`): a bind to another destination names that
  destination's contacts in the same act (`channels.no_contacts` when none), an unbind takes them, and a send is
  checked against the audience of the binding its request goes to. The thread's record holds no field.
- A HELD DELIVERY IS TOLD APART FROM ONE IN FLIGHT (`LookedUp::WaitsForAPerson`, the state `Held`, the key
  `channels.lookup.held_after_ms`, 300,000: old `outbound/send_lookup.rs`, `UNCERTAIN_SEND_ANSWER_POLL_SECS`).
- A WORD A PLATFORM DESCRIBES AS METERED IS NOT HANDED TO IT (`WordCarried::metered`, a last field of the port's
  form; `channels.metered_word`): `channels.send` declares no money that leaves and holds none.
- A REACTION THAT COMES IN CARRIES A MARK AS ONE PUT HERE DOES (`event_check::check_event`, `EventFault::NotAMark`):
  1 to 64 printable scalars, by the one rule `reaction_chain::check_mark` (old `reaction/write.rs`,
  `value.validate()`, which a mirrored reaction went through). The first port checked only that it was not empty.
  Not called by a verb yet, like the rest of the intake's rules.
- `Delivery::sender` is gone: nothing read it.
- TWO TESTS WERE TURNED ROUND after the merge of the core's held acts in depth: a member's send asks the Owner once
  (it pinned two asks), and the erase of a turn under a held fill is reached through the fill that asks again after
  a bind again (it was reached through the platform pack's own second ask, which is gone).
- Each new door test was run with its mend taken out and seen to fail: the route's check, the envelope on the
  binding row, the unknown delivery, the thread as a source of the delivery, the filler's answer kept, the held
  pace, the metered word. Two were not seen failing at run time, because without their mend they do not compile:
  the contacts' test names the new word `channels.no_contacts`, the incoming mark's test the new fault
  `EventFault::NotAMark`.
- STORED FORMS CHANGED IN THEIR MIDDLE (`Delivery`: `route` where `sender` stood; the binding row): the pack has
  not landed and no vault holds a row of it. After a landing a field is added only at the end, with a default.

## What the second mend run changed (the second reading's eight lines on the ported modules, and the binding)
- ONE RULE SAYS WHICH PUT OF A REACTION STANDS (`reaction_chain::standing_puts`), for the write, the pills and the
  mirror. A put made here stands beside the puts that stand (two machines that were apart can each have put the
  mark); a take-back made here takes back EVERY put that stands; a mirrored add takes the place of the newest; a
  platform's removal takes back the one put its id names. The first port read "the newest entry is a put".
- A PUT MADE HERE IS JUDGED IN THE OLD ORDER (`reaction_chain::judge_put`): the reactor is the actor, the turn is
  live, the reactor may write in the room, the time is current, a repeat writes nothing, the reactor could read the
  turn AT THE REACTION'S OWN TIME, and an entry that waits for its Owner's confirmation is not mirrored.
- A PUT HAS ONE ID AT ITS PLATFORM (`BoundIds`: one id for one put, by its form); a platform's removal finds the put
  by that id (`standing_puts`). A fact lands only on a turn of a thread bound to the platform that reported it
  (`check_mirror_target`). The move a mirrored fact makes (the first echo saved, a second refused) is not in this
  build: no code called it.
- A LINE NAMES ONLY NAMEABLE REACTORS, and each one named is a source of the read (FIX 1435, `named_reactors`). The
  line's own text, the feed of signals (FIX 15412) and its cursor are not in this build: no code called them.
- AN EVENT REACHES ITS IDENTITY AS THE OLD ROUTE DID (`event_check::route`): the assigned address wins, an address
  no assignment holds reaches the identity whose alias it is; bound to the vault, not live yet and ended are each
  refused with the old receipt's own word; a retiring identity is still delivered to. A push and a pull of one
  event make one key (`event_key`). A tap and a finished card are checked for a target only when they name one.
  The ceiling of an outside id (1,024 bytes, in code: the chief's fifth rule) is refused with a word that names it.
- A STOP AFTER A MENTION COUNTS ONLY WITH THE PLATFORM'S PROOF of the bot that received it
  (`stop_word::mention_is_a_stop`, `MentionProof`); a stop opts out the member who wrote it, never the conversation
  (`stop_target`); only a confirmed send touches its contact (`mark_of_a_send`).
- A THREAD'S BINDING IS A ROW THAT CHANGES IN PLACE (the lead's ruling). `channels.binding`, a row of the pack's
  own table under the thread's stored id (`<id>/binding`), holds the platform and the platform's own id of the
  conversation and nothing else; it is named in the thread kind's `erased_with`. `channels.thread.bind` makes a new
  thread, binds a thread again (the row is written again in place) and unbinds it (the row is deleted); its undo is
  the verb itself. The thread's record holds its contacts.
- THE BODY WRITES AS THE ACT'S PROVED WRITER (`MemoryCalls::writer`), never `Human` of its own.
None of the reaction, event and stop rules is called by a verb of this pack yet: each is marked `WAITS[...]` with the
need it waits for (G24, G87). They are kept with their tests so that the verb that comes calls them. (The chain's rules
are called by `pack-talk`'s two reaction verbs and its reads.)

## What the first mend run changed (a second reader read the first build against the old code)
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
| 1 | NOT PASSED | Proved: `a_send_makes_one_request_at_the_platform_its_delivery_is_delivered_with_the_services_id_and_the_same_call_again_sends_nothing` asserts the caller's receipt, one row and one call of the send entry at the tests' platform, and the stored delivery (delivered, the service's id, its route) after a replay and a reopen; `a_platform_that_owns_its_wire_sends_one_request_after_the_commit_and_the_look_up_settles_the_delivery_with_the_services_id` counts the actual HTTP requests and checks the delivery, not the count of intents or the final receipt. Third run: once the filler's act is done the send does not end refused (`a_filler_that_took_the_send_and_answers_what_does_not_read_leaves_one_unknown_delivery_that_the_look_up_settles`). Waits for: a real contact of a roster (G87) and the delivery settled in the outcome's own commit (CHAN-R7: the outcome is told to the wire's owner). |
| 2 | NOT PASSED | No test in a vault, no pushed door, no `land` entry. `a_push_and_a_pull_of_one_event_make_one_key` tests pure keys. Waits for G24 and G5 (the door in and a signature that came in) and the turn of the pack `talk`; then the event twice through the real door, and a bad signature refused with no rows. |
| 3 | NOT PASSED | Proved: `a_send_whose_service_gave_no_answer_is_unknown_and_after_a_reopen_one_tick_looks_it_up_by_its_key_and_settles_it_and_nothing_is_sent_twice` asserts unknown, then delivered, and one row at the tests' platform; the look-up reads the fixture's rows, not a provider. `a_send_whose_answer_was_lost_on_the_wire_waits_for_the_owner_and_on_his_yes_one_more_request_leaves` and `a_send_whose_answer_was_lost_on_the_wire_is_unknown_once_the_owner_says_leave_it_and_nothing_is_sent_again` count two HTTP requests on the Owner's yes and one on his no; neither recovers the first request from the service: they prove the Owner's decision, a proof of its own. Third run: `a_delivery_that_waits_for_a_persons_answer_is_held_and_is_looked_up_at_the_slower_pace`, on the tests' row platform only. Waits for: a platform's own look-up at the provider, the pull job, and a wire's filler that can read that the Owner is asked. |
| 4 | NOT PASSED | Proved: `with_two_platforms_the_threads_row_picks_the_filler_and_the_other_is_not_called_and_a_word_it_does_not_carry_is_refused_with_the_words_it_offers` asserts the row at B, zero calls and rows at A, and the refusal with the offered words. `who_speaks_in_a_thread_is_the_answer_of_identity_select_and_where_none_fits_nothing_is_sent` uses a list fixture, and the binding has chosen the platform before the selector is asked. Waits for: a real identity row as the selector, proved to determine the filler (the names of `channel-identity`). |
| 5 | NOT PASSED | Proved: `a_member_who_is_not_in_the_threads_place_reads_no_thread_and_no_delivery_of_it` and `a_member_of_one_room_reads_no_thread_and_no_delivery_of_the_thread_in_the_sibling_room` assert that the caller is given nothing or lacks the power, with positive controls; not a nonparticipant in the same room. `a_send_whose_frame_names_other_recipients_than_the_threads_contacts_is_refused_before_the_platform_is_called` asserts the mismatch of addresses and no send, not the source's visibility. Third run: the audience checked is that of the binding the request goes to (`a_bind_to_another_destination_names_that_destinations_contacts_and_a_send_is_checked_against_them`). Fourth run, THE SEND FAILS CLOSED ON THE PLACE: `a_turn_kept_at_a_narrower_place_than_its_threads_is_refused_before_any_fill_and_at_the_threads_place_it_goes` asserts that a turn kept at a person's own place under the thread's place is refused (`channels.narrower_turn`, its sentence names CHAN-R4) with no request at the platform and no delivery row, and that the same words kept at the thread's place go. That proves a rule of places in the body and no more. NOT PROVED, and the reason the sentence is NOT PASSED: that a turn the caller reads and a contact may not be shown is refused BY THE GATE'S JUDGEMENT. The Gate judges the source for the caller alone; it narrows named audiences of people and contact entities, not addresses; for a plain turn kept at the thread's own place nobody judges what each contact may be shown. Waits for CHAN-R4. Fifth run, THE SEND FAILS CLOSED ON THE LEVEL AND THE SOURCE TOO: `a_members_sealed_or_restricted_turn_at_the_threads_place_is_refused_before_any_fill_and_her_plain_turn_goes` asserts that a member's sealed turn and her restricted turn, kept AT the thread's place, are refused to the Owner's send (`channels.narrower_turn`) with no request at the platform and no delivery row, and that her turn at the level of a row with no stamp goes; `a_turn_written_from_a_note_at_a_persons_own_place_is_refused_and_one_written_from_a_turn_of_the_threads_place_goes` asserts the same of a turn written from a note at a person's own place, and that a turn written from a turn of the thread's place goes. That proves rules of the body on the turn's place, level and direct sources, and no more: THE GATE'S OWN JUDGEMENT OF THE AUDIENCE STILL WAITS FOR CHAN-R4. ALSO STOPS THIS SENTENCE: CHAN-R9. The checks run at the call and when the fill's request is made, and the fill's envelope names only the binding row: a turn whose row changes (a new level, a new revision) while the Owner's yes is pending is sent as it reads then. Nothing is built for it in the pack. |
| 6 | NOT PASSED | Proved: `an_erase_of_the_turn_removes_its_delivery_row_with_the_body_switched_off_and_no_row_holds_its_words` asserts the stored words and the delivery before and both gone after. Third run: `an_erase_of_a_thread_leaves_its_conversations_id_and_its_address_in_no_row_of_the_pack_or_of_memory_or_of_the_gate` (the binding, its contacts, the delivery with its route and the platform's id of the message, which holds the conversation's id; no kept answer holds them, with the filler's answer declared not kept: CHAN-R10). `a_pill_stands_while_one_put_of_its_reactor_stands` and `a_take_back_takes_back_every_put_of_the_chain_that_stands` are pure; no event is landed. Waits for CHAN-R3 (a claim's subject is an entity's id, a turn is a record), landed events and real claims; on two machines an unbind does not travel yet. |
| 7 | NOT PASSED | `fix_12101_a_stop_word_is_the_whole_message_folded_and_trimmed`, `fix_12240_a_reply_subject_is_a_stop_after_its_prefixes`, `a_stop_after_a_mention_counts_only_with_the_platforms_proof_of_the_receiving_bot` and `a_stop_opts_out_the_member_who_wrote_it_and_never_the_conversation` test pure rules only: not a committed contact mark, a wake, or the next send. Waits for G87: Memory's seam for a pack offers no move of a contact or a stop, and the send does not consult marks; then a refusal's receipt before the fill. |
| 8 | NOT PASSED | Proved: `the_platforms_login_is_placed_by_the_broker_and_is_in_no_stored_row_and_in_nothing_this_pack_holds` checks the bearer of the HTTP request, every stored row for the login's bytes, and the delivered row. No test of a wake by a contact's authority or of money held and released. Waits for the landing, the dispatch and a platform's quotes (G73). |
| 9 | NOT PASSED | No test of a tap or an ask; only the look-up's two paces are declared keys, and a name constant is not a key that is off by default. Waits for the tap's wiring: declare the key risky with the default false, prove that a tap cannot settle an ask, then answer at the vault. |
| owed | PASSED for what is built | "An erase reaches every stored word": a turn, a thread (its binding row with the conversation's id, and its contacts' addresses: `an_erase_of_a_thread_leaves_its_conversations_id_and_its_address_in_no_row_of_the_pack_or_of_memory_or_of_the_gate`; on a platform that owns a wire `an_erase_of_a_thread_on_a_platform_that_owns_its_wire_leaves_the_conversations_id_in_the_platform_packs_rows_alone`; after a bind again and an unbind `a_thread_is_bound_again_to_another_platform_and_unbound_in_place_and_its_erase_takes_the_binding`; the row of an unbound thread's state `an_erase_of_an_unbound_thread_takes_the_row_of_its_unbound_state`), a turn whose send waits at the send's own ask (`a_turn_erased_while_its_send_waits_for_the_owners_answer_is_not_sent_and_no_row_holds_its_words`), a turn whose send's fill waits for the Owner (`an_erase_of_a_turn_whose_sends_fill_waits_for_the_owner_leaves_no_word_and_nothing_is_sent`), and a turn whose request was journalled and has not left (`a_turn_erased_between_the_call_and_the_tick_stops_the_request_and_nothing_reaches_the_service`). |

Beside the gate: nothing waits in a row of the pack and a release or a cancel by hand finds no verb
(`no_send_waits_in_a_row_of_the_pack_and_a_release_or_a_cancel_by_hand_finds_no_verb`); a member's send, with no
power given by hand, asks the Owner once (request CHAN-R1, built by the core) and leaves once
(`a_members_send_is_held_for_the_owner_and_leaves_once_after_his_one_yes_with_no_power_given_by_hand`); a word
on two machines an unbound thread stays unbound after the exchange, the row of its state holds no id of the
conversation and no address, and a send is refused
(`on_two_machines_an_unbound_thread_stays_unbound_after_the_exchange_and_a_send_is_refused`); a word
about a message names the delivery that created it, and a bare or misfit word is refused
(`a_word_about_a_message_names_the_delivery_that_created_it_and_a_bare_or_misfit_word_is_refused_before_it_leaves`).

## What a second reader should look at first
1. THE STAND-IN OF `identity.select` (`tests/channels/identity.rs`) answers by the thread's platform from a list
   its test gives it. The forms `SelectArgs` and `Selected` are that pack's own, of `forms-channel-identity`; the call
   names no relationship (`relationship: None`), so a real selector answers from the thread's passport alone.
2. A member's one send asks the Owner once (CHAN-R1, built by the core). One request leaves.
3. The contacts of a thread are addresses the binder wrote. They decide who the Gate is TOLD the send reaches;
   the Gate does not yet judge a source against them (CHAN-R4). Until it does, a turn kept at a narrower place
   than the thread's own, at a higher level than a row with no stamp has, or written from a row that is not a
   record at the thread's place at such a level is refused by the body (`channels.narrower_turn`).
4. A thread's record id is still the fingerprint of the platform and the conversation it was FIRST bound to: a
   new bind of that first conversation after the thread was bound elsewhere meets the record that stands and is
   refused by Memory. Two threads can be bound to one conversation by a bind again: which thread an event of that
   conversation lands in is the landing's to settle (not built). A thread's contacts do not change with its binding.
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
| The declaration (`reaction/mod.rs`, `surface_event/mod.rs`, the verb-wire and record forms) | 507 | 112 + 207 + 503 (`declaration.rs`, `lib.rs`, `forms.rs`) | built for what the body does |
| The five PORT rows (the reaction's chain, reading reactions, a mirrored reaction, an event's checks, a stop word) | 2,513 | 841 (and 753 of their tests) | pure rules ported, with the old rules the second reading's eight lines (27 to 34) named; no verb calls them yet (CHAN-R3, G24, G87) |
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
- Of a thread: its record (the contacts) and its binding row (the conversation's id) go. Its deliveries stay:
  they name the thread by its key and the platform by its pack's name, and hold no address and no id of the
  conversation. The platform pack's own rows are that pack's.
- Of an unbind or a bind again: the binding row is written again in place (an unbind writes the state unbound:
  its moment and nothing else); the earlier conversation's id and its contacts' addresses stand in no row (proved
  by a scan of every stored row, on two machines for the unbind). The row of the unbound state stays until the
  thread is erased or bound again.

## Not done, each with its reason
- UNDO SEND waits for the core's window (request CHAN-R2): no cancel, no wait.
- `channels.land`, the job `channels.pull`, the kind `channels.event` and their keys: not declared, not started.
  The landing waits for the names of the pack `talk` (the turn an event becomes; none published) and of
  `channel-identity` (the two look-ups of `event_check::route`; none published); its pushed door for needs G24 and
  G5; the stop mark for need G87. The event's lineage to its turn (sentence 6) comes with the landing and needs
  nothing more of the core. The pull job waits for the landing.
- A LOST ANSWER ON A WIRE (sentence 3) is proved for what the core does with it: the Gate never settles an
  unknown outcome alone, so where the platform's wire has no route that finds a message again THE OWNER IS ASKED.
  Until he answers, one request was made and none again and the delivery rests `sending`; the look-up is armed
  again every `channels.lookup.after_ms`, and no count and no age ends it (the old code had neither: a send held
  for the owner's answer was read again every 300 seconds, `outbound/send_lookup.rs`,
  `UNCERTAIN_SEND_ANSWER_POLL_SECS`; here the one key is the cadence). On his "send again" one more request
  leaves and the delivery is settled; on his "leave it" the platform pack is told "not confirmed" and the
  delivery rests `unknown`. Not built: a platform's own look-up route at the provider (`RequestFrame::look_up`),
  which is a platform pack's.
- The platform's proof of a mention (`MentionProof`) has no field in `EventIn` yet: the landing's run adds it to
  the form (a change of the port's names) when it wires the stop.
- The reads of pills and signals, and a mirrored mark's landing (G24). The word `react` reaches the platform with
  its mark and writes no claim: the claim is `talk.reaction`, put by `pack-talk`'s own verbs.
- An agent's bind has no test: under the installed roles an agent holds no power to bind.
- `channels.settle` as the brief says it: request CHAN-R7. The audience judged by the Gate: CHAN-R4. One ask for
  one send: built by the core (CHAN-R1), proved in the third run. The wait of a rate limit: CHAN-R6. Money: need G73. The notifier: need G84.
- `decode`, `sender_check` and `pull_plan` are declared operations of the port that no verb calls yet.

## The names other packs lean on
The send `channels.send` (input `SendArgs` and the frame's recipients, answer `Sent`; refusals
`channels.word_not_carried`, `channels.no_platform`, `channels.no_identity`, `channels.not_bound`,
`channels.no_such_turn`, `channels.narrower_turn`, `channels.no_such_delivery`, `channels.no_target`,
`channels.recipients_differ`); the row
`channels.delivery` (form `Delivery`; key: the fingerprints of its turn's and its thread's keys, then the id of the
act of its send; states `DeliveryState`); the record `channels.thread` (its contacts) and the row
`channels.binding` under it (form `BindingState`: `Bound(BindingRow)` or `Unbound { at }`; `channels.read` answers a
bound thread as `Thread` and lists no unbound one); `channels.thread.bind`
(input `BindArgs { thread, to, contacts }`: a new thread, a bind again, an unbind); the key
`channels.lookup.after_ms`; the job `channels.look_up`; the receipt word `channels.delivered_to_channel`; the port
`channels.platform` with `describe`, `encode`, `decode`, `sender_check`, `pull_plan`, `lookup`. Every form is in
`src/forms.rs`, postcard, fields in the order written, every field always written; those of the port and of
`channels.delivery`, and the names of the kinds, are written once, in the crate `forms-channels`, where a field or a case
is added at the end and the bytes from before stay in `kept_bytes.tsv`. A platform pack: one verb per
operation it fills; its `encode` entry is a write of the class of a send that sends once under one key, BINDS its
request outside to `EncodeRequest::source` at `source_revision`, and keeps what became of it for `lookup`
(`tests/channels/wire.rs` is a model of such a pack with a request on loopback).

Files opened outside the crate in the second mend run: about 30 (the guide, the twelve shared pages on the core,
the rows seam's memory and store files, the contract's declaration, the test set-up's vault, nine old files).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A send frame must name exactly the thread's contacts, each once as To, before the platform is called. Guard: `tests/channels/main.rs::gate::a_send_naming_outside_recipients_is_refused_before_the_platform_is_called`. Break: in `src/body/send.rs`, `audience_is_the_threads`, `if named == contacts && named.len() == recipients.len() {` becomes `if named.len() == recipients.len() {`.
