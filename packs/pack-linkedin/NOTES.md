# pack-linkedin: notes of the first build and the mend runs

## What this build does, and what it refuses (the fifth run: FAIL CLOSED)
- IT SENDS NOTHING. `channels.platform.encode` (a direct message and a request to connect, a first try and a run
  again alike) is refused `linkedin.send_not_offered` BEFORE the box is called: no look, no Type, no prepare, no press,
  no clear, no journal row. Why: the send path does not fit the real box. It types, looks, prepares and presses in ONE
  act, but an outside effect leaves only after its act is written, so on the real box the typed words are still unknown
  when the body checks them; the box's prepared press freezes the control, the page and the generation, not the
  draft's words or its recipients; the turn and the seat's mapping are checked at the hold, not when the driver's
  request leaves; and a delivery is proved by a message at the right place, not by the press's own id. The send waits
  for: a press the box binds to the draft's words and its recipients (NAMES-GAP[browser-automation]); the send built as
  work over the box's outcomes, one step a try; and G74. The code of the send stays behind one function,
  `body::send_built_to_the_real_box` (false in every shipped build; only the pack's own bench, `cfg(test)`, opens it,
  so its doors keep proving that code for the next wave).
- THE LOOK-UP TAKES NOTHING AS SENT: a journal row that says a press was asked (a bench's, an earlier build's) answers
  "cannot tell", and the page is not looked at: the press's own id is not known.
- IT PULLS only messages that carry LinkedIn's own ids (the box's item id and sender) from the open conversation's own
  part of the look (the subtree of its one ARIA `log` row), and only those of other members. No id is made from a time
  label, the words or a count. A message with no id of the site's own is not handed on and the cursor is not moved past
  it (the pull stops there; `Pulled` has no word to say "incomplete": NAMES-GAP[channels]). A look that does not show
  which part of the page is the conversation refuses the pull `linkedin.conversation_not_shown`. The look names no
  section of a page (NAMES-GAP[browser-automation]): a live page whose conversation is not one `log` row refuses.
- IT NAMES A MEMBER'S SEAT (`linkedin.seat.set`, `.unset`) and describes what LinkedIn carries.
- THE JOURNAL (HIGH 8, LI-C2): this build writes no journal row. When sends are built, the journal's row must carry
  the channels thread's row key beside the turn, both as its sources, so that an erase of the thread alone takes it;
  it waits for the channels pack's key in `EncodeRequest` (NAMES-GAP[channels] LI-C2).
- `describe` still lists the two words: the form of `channels.platform` has no place to say that a word is not offered
  (NAMES-GAP[channels]); every send is refused at `encode` with the word above.

## The three numbers
- CHANGED, the fifth run: 2,056 lines of code (2,005 before it: 51 added for the refusal, the look-up's guard, the
  conversation's part and the pull by the site's ids), 2,029 of tests (1,945 before: 84 added). Earlier:
- Lines of Rust: 1,950 of code (`src/`, tests apart; the first build had 1,291, the first mend run 1,846, the second
  1,909: the third added 41), 1,820 of tests (1,689 before: 131 added); the old rows it stands for: 4,344 lines (the table below), of
  which 855 more are dropped.
- Seconds, on the builders' machine shared with other builders (CHANGED, the third mend run): the check after a
  touch of `src/lib.rs` 0.4 s; the tests (`tools/test_change.py`) build 0.3 s, run 1.0 s.
- Tests: 50 (42 in `src/`, 8 doors in `tests/linkedin/`), all passing; 0 ignored.

## What the pack is, as built
It fills `channels.platform` (entries `linkedin.describe`, `.encode`, `.lookup`, `.pull_plan`, `.decode`) and runs
verbs of its own: `linkedin.seat.set` (which seat of the box a LinkedIn address of the caller's is signed in at),
`linkedin.seat.unset` (the member takes it back: the row is UNBOUND at its key, a put that travels) and
`linkedin.journal.put` (the journal of one send, called by `encode` as an inner act; in no role preset. CHANGED, the
second mend run: it answers ONLY a call made by this pack's own body, `CoreCalls::calling_pack`, and refuses a put
over the row of another act, `linkedin.not_own_journal`).

The send (`encode`), in its order (the first mend run, from the second reading's HIGH lines):
1. The words, TRIMMED once (old `crates/oneiron-linkedin-policy/src/lib.rs`; CHANGED, the second mend run): a
   message's nonblank and at most 16 KiB (old `verified_send.rs`), a connect's empty. The trimmed words are typed and
   read back.
2. More than one recipient while `linkedin.sweeps` is off: refused, naming the key.
3. A journal row of ANOTHER act under the send's key: answered from it, nothing pressed; a row still `Asked` (an end
   nobody knows) answers `Unknown`: not confirmed, never sent again. ON A RUN AGAIN WHOSE ROW HOLDS THE PREPARED STEP
   NO PRESS IS ASKED, EVER (CHANGED, the third mend run, the lead's ruling): the Gate names an inner call by the outer
   act, ITS NUMBER IN THE RUN (from 0 at every run) and the verb (core-gate `call/nested.rs`), NOT by its frame, so a
   press asked again by a run that skips the looks is a new inner act, asked anew (the second mend run's claim that
   the Gate answers it from a kept answer was wrong). The SAME act run again (after the Owner's yes or no on its held
   press) whose row holds the prepared step reads what became of it from the box's own record (`browser.step.list`,
   a read) and nothing else: still `browser.prepared` (the ask was refused or ran out): `NotPressed
   { press_not_made_after_ask }` and `Failed`; `browser.not_made`: `NotPressed { press_not_made }`; any other state (the
   press went): `Pressed` (the ids seen before stay those of the first look) and `Leaving`; no answer at hand, or a
   step the box does not know: `NotKnown { step_not_told }` and `Unknown`; the look-up reads it back as a press
   (CHANGED, the fourth mend run: taken only on proof, waits while a person holds the seat, else cannot tell). Still
   prepared or not made: the message box is cleared, found again by its exact name on a fresh look of the same
   conversation (the fourth mend run: A REFUSED SEND LEAVES NOTHING TYPED). `press_not_made_after_ask` is neutral: the
   Owner's no, an ask that ran out, or a yes whose resumed press the box refused. The last journal write after a press
   that went, refused or held: `Unknown` (never `Leaving` over a row left `Asked`), and the look-up reads an asked
   press (a row with its prepared step) back.
   A row of the same act whose press was never asked goes on from the start.
4. WHO SENDS: the member's own bound seat row (keyed by the member first, then the identity); `identity.read.own`
   must answer the identity as a live `Delegated` LinkedIn address that speaks for the person the act is for, and the
   request must speak from it; the page must be a signed-in LinkedIn page whose navigation shows THAT account (a link
   named `Me` or `View profile` to its profile). Any mismatch: refused, nothing typed or pressed.
5. TO WHOM, fail closed: the frame's recipients, as profile keys, must be exactly the other members the live
   conversation shows (a connect: exactly the profile's member). The channels pack's fill hands none today
   (NAMES-GAP[channels] LI-C1), so every send through it is refused `linkedin.recipients_not_matched` until it does.
6. NO PRESS WITHOUT ITS JOURNAL: the row (the act, the word, the identity, fingerprints of the member, the
   destination, the words and the ids seen before) is written by the inner act `linkedin.journal.put`, which commits
   by itself before anything reaches the page. Refused: the send is refused.
7. THE TYPE PROVED: `browser.act` `Type` into the message box (CHANGED, the second mend run: the ONE text box named
   "Write a message…"; the list's "Search messages" is not it, and two boxes of that name are none); its step must
   show `browser.acted` in
   `browser.step.list`, and a fresh look the same conversation, the same account and exactly the words in the message
   box. Otherwise the box is cleared, the journal says `NotPressed { reason }`, and the send fails with the reason.
   When the clearing act is refused or held, or the box is not found again, the reason ends `+words_may_stand_in_the_box`
   in the answer, the journal and the look-up: never "nothing typed".
   A connect looks again too (CHANGED, the second mend run): the target's own profile, the member's account and the
   same control of the target's; else `NotPressed { control_differs }`.
8. A PRESS IS TWO CALLS: `browser.press.prepare`, then (CHANGED, the second mend run) the journal is written again
   saying the press is asked, with its prepared step (refused: nothing pressed, the box cleared, `journal_not_written`),
   then `browser.press.send` with the prepared step. Every call that may be held names the turn and the seat's row in
   `ActInput::binds`, the press its step's record too. Held: the act waits; the same act run again reads the step
   (step 3) and asks no press.
It answers `Leaving`; the outcome is the read-back (`lookup`), asked by the channels pack's look-up, of the SAME
identity and word only: a message is proved by the box's attributed rows (BA-1: exactly one message from the member's
own profile with the words whose id was not seen before); a connect only by the TARGET's own control read fresh
(pending). Otherwise "cannot tell", or a person holds the seat; never "not there".

The pull hands on an allowlist: the conversation's id and, of each message of another member, its id (LinkedIn's own
where the box attributes the row, else the page's fallback id), the member's profile key and the words; at most 10,000;
never the box's look. A display name two members share binds no message. CHANGED, the second mend run: an attributed
message is handed on only when its sender is the profile key of another member the conversation shows (the seat's own
turn read by its display name is not); the pull skips what stands up to the LAST copy of its cursor on the page, and a page cut at 10,000
answers `more` with the cursor at the cut. The cursor moves only over what is handed on. A PULL NEVER STALLS IN
SILENCE (CHANGED, the fourth mend run; the third run's "hands on nothing and stays" is taken back): a cursor the page
does not show (its message deleted, more new messages than one look shows) hands on the page as it stands and moves
the cursor to the page's last id, as old LC/inbox_sync.rs hands a message on once BY ITS ID. Dropping a message handed
on twice is `channels.land`'s, by its id: UNTIL `channels.land` STANDS, A LOST CURSOR HANDS A PAGE AGAIN. `Pulled` has no
word for a lost cursor (NAMES-GAP[channels], beside LI-PULL-MORE).

The page-text fallback id (CHANGED, the fourth mend run) holds the thread, the SENDER's line, the time label, the words
and the count of equal earlier messages of the page (old FIX 12329: the recipient can write the same words), so equal
lines of one minute from two members, or twice from one, are two ids. Labels KEPT in an id: a clock time (`10:42 AM`)
and a date (`Mar 4`, `March 4, 2025`). Labels LEFT OUT (they drift as the page is read again): `<n> ago`, `today`,
`yesterday`. A message whose label turns from a clock time into a date gets a new id: its cursor is lost and its page
handed on again (above). The count is of the page as it stands (the same page gives the same ids), so an equal earlier
line that scrolls off the page shifts the count of the copies after it: their ids change in the same way. LinkedIn's
own ids (BA-1, where the box attributes the rows) have neither limit.

Where it differs from its brief, and why:
- KINDS: the brief said "no kind". It has two plain tables: `linkedin.seat` (ids: which seat a member's LinkedIn
  address speaks through; the box gives no way to find a seat by an identity or an origin, its names page says to keep
  the seat in a row of one's own) and `linkedin.send` (the journal of one send; fingerprints only; reader rule
  `ReadersOfSources`, source the turn). The reading's MED declaration.rs:30 asks the box and identity to own the
  mapping: neither offers it (BA-2 is not in the box's run); kept, with the lead's line for the journal.
- `linkedin.seat` declares no reader rule: `SubjectAndOwner` does not fit a plain table (`pack.reader_rule_unfit`),
  need G95. No read but this pack's body is given its rows, and the body reads only the member's own key.
- VALUES: the 15 + 15 a day for `delivery.pace` are NOT declared: request LI-N1. PACK.md tells the Owner to set them.
- `linkedin.inbox.first_read` is NOT declared: no code of the pack can apply it until the channels pack declares
  its pull.
- The check-in mode "always ask" at a LinkedIn identity: not built (the brief's need NEW; no form for it).
- The D10 row of the use `session` (origin `https://www.linkedin.com`, class send): not declared, need G5.
- A connected member is not read from a word (a `1st` anywhere proved it before): no control of a profile names the
  connection, so a connect to a connected member presses nothing and answers `connection_state_not_shown`.

## The gate (the brief, section 6)
| # | sentence | result | test |
|---|---|---|---|
| 1 | one ask, one press, one read-back; delivered | NOT PASSED: THIS BUILD SENDS NOTHING (`linkedin.send_not_offered`, the fifth run): a press the box binds to the draft's words and recipients (NAMES-GAP[browser-automation]), the send as work over the box's outcomes, one step a try; G74 (a fill's call of another pack's verb is judged against every pack on the way: `grant.missing_power`); LI-C1 (the fill gets no recipients: refused, fail closed); "one ask" for a member's send: G174; CHANGED, the third mend run: with the REAL box the member's own seat IS named now (LI-RB1 turned round: the Grant asks the core's read), and the send then stops at G74 as with the stand-in | doors of the refusal `a_send_and_a_connect_through_the_base_host_are_refused_with_linkedin_send_not_offered_before_the_box_is_called` (stand-in box), `with_the_real_box_the_members_own_seat_is_named_and_a_send_is_refused_with_linkedin_send_not_offered` (real box), `as_shipped_a_send_and_a_connect_are_refused_with_linkedin_send_not_offered_before_the_box_is_called`, `as_shipped_the_look_up_never_answers_taken_on_a_message_that_merely_stands_at_the_right_place`; behind the refusal, bench `a_send_journals_what_it_saw_types_and_presses_once_and_a_repeat_under_its_key_presses_nothing`, `after_the_yes_on_a_held_press_the_run_again_asks_no_press_reads_the_step_and_one_message_goes`, `after_the_no_on_a_held_press_the_run_again_asks_no_press_fails_and_a_later_yes_sends_nothing`, `when_the_box_tells_nothing_of_the_step_the_run_again_answers_not_known_and_presses_nothing_again` (bench only), `the_read_back_is_proved_only_by_the_attributed_message_and_only_for_its_own_identity` |
| 2 | swallowed: unknown; after close, reopen, tick one look-up, no second press | NOT PASSED: this build sends nothing (as 1); G74 | bench: `the_journal_is_committed_before_the_page_is_touched_and_a_send_without_it_presses_nothing` (a row left `Asked` answers `Unknown`, no second press), `a_swallowed_send_stays_unknown_to_every_look_up_and_a_repeat_presses_nothing`, `a_held_press_makes_the_send_wait_on_it_with_its_journal_committed`, `the_journal_is_written_only_by_the_packs_own_send_and_never_over_another_acts_row` |
| 3 | the sixteenth waits by the row; after the owner raises it, it goes | NOT PASSED: LI-N1, and the delivery pack applies no pace yet (its G33) | half: `sentence_3_the_pace_rows_of_linkedin_are_taken_by_the_key_of_the_delivery_pack` |
| 4 | first pull of 7 days; one `channels.event` per message by LinkedIn's ids; a second pull lands nothing; a session that ends stops the pull and the cursor does not move | NOT PASSED: `channels.pull` and `channels.land` are not declared by the channels pack; G74 for the pull's look | bench: `a_pull_hands_on_only_the_messages_of_other_members_and_they_decode_the_same_twice`, `a_pull_takes_linkedins_own_ids_and_each_senders_profile_key`, `a_pull_hands_on_only_messages_with_linkedins_own_ids_and_its_cursor_stops_before_one_it_cannot_identify` (the fifth run), `a_sidebar_row_and_a_foreign_profile_are_never_handed_on_and_a_look_without_the_conversation_refuses_the_pull` (the fifth run), `a_pull_hands_on_no_message_whose_sender_is_not_another_members_profile_key`, `a_pull_skips_up_to_its_cursor_and_a_page_past_the_ceiling_says_more`, `a_pull_finds_its_cursor_by_its_last_copy_and_a_cursor_off_the_page_hands_on_nothing`, `a_session_that_ended_presses_nothing_and_the_send_and_the_pull_are_refused_with_linkedin_session_ended` |
| 5 | a request to connect to someone pending or connected presses nothing and reports what exists | NOT PASSED: this build sends no request to connect (as 1); G74; a connected member presses nothing but is reported `connection_state_not_shown` | bench: `a_request_to_connect_to_a_pending_member_presses_nothing_and_reports_already_pending`, `a_connect_presses_the_targets_own_control_and_is_settled_only_by_it`, `after_the_yes_on_a_held_connect_the_run_again_answers_the_press_not_already_pending`, `a_connect_reads_the_targets_control_again_before_the_press_and_a_changed_one_is_not_pressed` |
| 6 | a member not in the thread reads no event; after an erase of the thread nothing of it is left in this pack | NOT PASSED: no event lands (`channels.land` not declared); no journal row through the door (G74); the journal names only the turn as its source (the thread's row key is not in `EncodeRequest`: NAMES-GAP[channels] LI-C2) | bench: the journal holds no word (first bench test); the pull hands on no value of the look |
| 7a | a secret leaving: the session is in no body, row, receipt or runner; the member types the password in a takeover | NOT PASSED as a door: G5 and G74; the pack reads, keeps and logs no credential, and a row the box marks secret reaches no answer of the pull | bench: `a_session_that_ended_...`, `a_pull_hands_on_only_...` |
| 7b | `linkedin.sweeps` off: a send to a list of people is refused naming the key; on: it goes, in the list of changes | NOT PASSED: this build sends nothing (as 1); NAMES-GAP[channels] LI-C1 | bench: `with_sweeps_off_a_send_to_a_list_of_people_is_refused_naming_the_key_and_with_the_key_on_it_goes` |

The four every pack owes:
- Installed and used with no step by hand: every door installs with the core's verb and one tick;
  `the_channels_pack_reads_what_linkedin_carries_through_its_describe` reads the filler through the real channels pack.
- Close, reopen, tick with the same result once: NOT PASSED through the door (G74); on the bench a repeat under the
  same key presses nothing, and the seat taken back stays unbound on both machines of a vault
  (`a_seat_taken_back_on_one_machine_is_unbound_on_the_other_after_an_exchange`; that a send then finds no seat is
  proved on the bench, behind the refusal).
- A reader who must not see: NOT PASSED (CHANGED, the second mend run: the earlier hand-in said PASSED for the seat's
  mapping, but its door proves refused WRITES, not a refused read).
  `a_member_with_the_packs_powers_at_the_same_place_names_and_takes_back_no_seat_of_another_member` proves that a real
  member at the same place with the pack's member powers cannot name or take back the Owner's seat; no READ by that
  member of a seat row, a journal row or a pulled event is tried yet (the seat's kind declares no reader rule: G95; no
  journal row or event through the door: G74).
- An erase reaches everything with the body switched off: NOT PASSED through the door (no journal row can be made:
  G74). The journal names the turn as its source; the seat row holds ids and is taken back by its own verb.

## The old code, row by row
| piece (brief) | old lines | new | lines |
|---|---|---|---|
| COPY `page_text.rs` | 193 | `src/page_text.rs`: the whitespace rule alone (its counts of a page's text are not kept: no code called them) | 7 |
| PORT `conversation_parse.rs`, `normalize_keys.rs`, `mod.rs` (parts), `profile_member` | 250 + 205 + 446 | `src/conversation.rs` | 271 |
| PORT `verified_send.rs`, `verified_connect.rs` | 767 + 445 | `src/proof.rs` and the encode and look-up of `src/body.rs` | 80 + about 330 |
| REWRITE declaration: `setting_keys.rs`, `tables.rs`, policy `lib.rs`, records | 247 + 14 + 224 + 57 | `src/declaration.rs`, `src/lib.rs` | 238 |
| REWRITE the pull: `inbox_sync.rs`, `served_inbox_sync.rs`, `connector_call_transport.rs` | 757 + 158 + 328 | `pull_plan`, `decode` in `src/body.rs` | about 60 |
| REWRITE the seat: `sandbox_host.rs` | 310 | `linkedin.seat.set`, `.unset`; PACK.md | about 40 |
| DROP the seat's caps and kill switch | 608 + 56 + 191 | none: the pace is `delivery.pace`'s rows; the kill switch is the pack switched off | 0 |
| (new) the forms of the port, the box and the identity read, each from its publisher's crate (`forms-channels`, `forms-browser`, `forms-channel-identity`) | none | `src/forms.rs` | 211 |

Rules of the old files kept, and where: LI-I1 (one new message of this seat with the words proves a send; text,
an older id, two new ones do not) in `proof::judge_send`, now fed by the box's attributed rows; FIX 12329 in
`page_text.rs`; FIX 8790 (ids from addresses, bounded at 256 and 512 bytes, no delimiter; now read only from the path
of a LinkedIn address) in `conversation.rs`; FIX 8791 (a missing or ambiguous connection state is never connectable;
nothing is pressed again; now the target's own control only) in `proof::connect_before`, `conversation::connection`;
the old content bound of 16 KiB and the refusal of blank words (`verified_send.rs`) in `body::check_text`; the fallback
id of a page message in `conversation::page_messages`. NOT carried (the brief, section 9): the loop of 3 to 25 reads,
the 250 threads and 1,000 messages of a pull, the ceiling of 366 days, the cap's midnight. Ceilings in code keep the
process alive on a hostile page (`MAX_ROWS_READ`, 100,000 rows; `MAX_PULLED_MESSAGES`, 10,000).

## What stays after an erase, and why
- `linkedin.send`: goes with the erase of the turn it was written from (`ReadersOfSources`, source the turn). It holds
  fingerprints of the member, the destination, the words and the ids seen before; never a word. An erase of the
  channels thread alone does not take it yet: the thread's row key is not in `EncodeRequest` (LI-C2).
- `linkedin.seat`: stays after an erase. It holds ids (the seat; its key: the member and the identity) and, once taken
  back, the moment; no word, no address. The member takes it back with `linkedin.seat.unset`, which unbinds it on every
  machine of the vault.

## What is NOT done, each with its reason
- THE SEND PATH ITSELF (the fifth run left it as it stood, behind the refusal): the outside reader's HIGH 1 to 5 and
  its 21 MED and 5 LOW stand open, most of them behind the refusal. The look-up under the bench's switch still takes a
  message by its place after the anchor: the next wave binds it to the press's own id.
- Every sentence through the base host: G74 (above). The entries' rules are proved on the bench (`src/tests_body.rs`,
  a real store in memory and a scripted box that answers as the browser-automation names page says; the pack's own
  inner journal act commits at once, as an inner act does under the Gate).
- The doors against the real box (CHANGED, the third mend run): browser-automation is a dev-dependency. LI-RB1 had
  its root in THIS PACK'S GRANT: an inner act's view is narrowed to the reader of every holder on the way, the
  calling pack included, and the seat's row takes the readers of its run's private record, so without the core's
  `read` the real `browser.seat.read` answered the member's own seat `browser.no_such_seat`. The Grant now asks the
  core's `read`: a pack that drives a member's seat is shown the member's pages anyway (every look hands it the
  page), so the read adds no sight it does not have. With it `linkedin.seat.set` reads and names the seat the Owner
  opened; the send is then refused before the box is called (the fifth run), pinned by
  `with_the_real_box_the_members_own_seat_is_named_and_a_send_is_refused_with_linkedin_send_not_offered`. What the real
  box proves: the member's own seat is named through it; no sentence past that.
- `Declaration::never_sent_again` (landing 70): not declared here. The core reads it from the pack whose body sends
  the outside request, or from the port's offerer (`core-gate`, `call/nested.rs`, `never_sent_again`); the press
  leaves through `browser.driver`'s `.press`, sent and offered by browser-automation, which lists none. A line here
  would be read by nobody; a line for browser-automation is in the lead's file.
- A prepared step whose press the Owner refused is NOT GIVEN UP: the box has no verb that gives a prepared step up
  (NAMES-GAP[browser-automation], in the lead's file). What stands between it and a later press today: only this act
  knows its id; a press of it is `browser.press.send` naming its record in the frame, asked anew (an outbound send
  asks every time); the driver compares the page's generation at dispatch and refuses a step prepared before a
  takeover (`browser.page_changed`). The run again never asks it.
- The held press through the base host with the real Gate: NOT REACHED today (G74, with the stand-in and with the
  real box).
  The run again after a yes, a no and no answer at hand is proved on the bench only (`src/tests_body/run_again_and_pull.rs`,
  whose box names an inner call as the Gate does: the outer act, the call's number in the run, the verb).
- Opening the conversation before a send: the seat must already show it (`Failed { seat_not_at_conversation }`):
  the box gives one act no step chain (open, then look) (BA-3).
- A note with a request to connect: refused `linkedin.text_not_sendable`; `describe` says a connect carries no text.
- The journal written from the channels thread too (LI-C2) and the recipients reaching the fill (LI-C1): the channels
  pack's forms.
- The destination in the ask: the box's prepared step freezes whom the press reaches only as the page's origin, not
  the conversation (a line for browser-automation, BA-5).
- The inbox page (the list of conversations) and the first read's window: the pull reads the conversation the seat
  shows (every page of its look, `Observed.next`, up to 1,000 pages).
- The table of outside requests' row of the use `session`: G5.

## Names others lean on
None (no pack leans on this one). The port's entries, the verbs, the kinds, the key and the words are in the job's
`NAMES.md`; the forms are `src/forms.rs`, other packs' among them the types of their crates (`forms-channels`,
`forms-browser`, `forms-channel-identity`), compared byte for byte with the channels pack's in
`the_forms_of_the_port_read_byte_for_byte_as_the_channels_packs_own` and with the channel-identity pack's in
`the_forms_of_the_identity_read_read_byte_for_byte_as_the_channel_identity_packs_own`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A pull proceeds only when the page shows the member's own LinkedIn account signed in. Guard: `tests_body::a_pull_is_refused_when_the_page_shows_another_account_signed_in`. Break: in `src/body.rs`, `signed_in_as`, `Some(shown) if shown.eq_ignore_ascii_case(member) => Ok(()),` becomes `Some(shown) if shown.eq_ignore_ascii_case(member) || true => Ok(()),`.
