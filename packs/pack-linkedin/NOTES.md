# pack-linkedin: notes of the first build and the first mend run

## The three numbers
- Lines of Rust: 1,818 of code (`src/`, tests apart; the first build had 1,291: the mend run added 527), 1,390 of
  tests (892 before); the old rows it stands for: 4,344 lines (the table below), of which 855 more are dropped.
- Seconds, on the builders' machine shared with other builders: see `HAND-IN.md` of the run for the check after a
  one-line edit and the tests (`tools/test_change.py`: the tests this change reaches ran in 0.8 s, built in 0.2 s).
- Tests: 38 (31 in `src/`, 7 doors in `tests/linkedin/`), all passing; 0 ignored.

## What the pack is, as built
It fills `channels.platform` (entries `linkedin.describe`, `.encode`, `.lookup`, `.pull_plan`, `.decode`) and runs
verbs of its own: `linkedin.seat.set` (which seat of the box a LinkedIn address of the caller's is signed in at),
`linkedin.seat.unset` (the member takes it back: the row is UNBOUND at its key, a put that travels) and
`linkedin.journal.put` (the journal of one send, called by `encode` as an inner act; in no role preset).

The send (`encode`), in its order (the first mend run, from the second reading's HIGH lines):
1. The words: a message's nonblank and at most 16 KiB (old `verified_send.rs`), a connect's empty.
2. More than one recipient while `linkedin.sweeps` is off: refused, naming the key.
3. A journal row of ANOTHER act under the send's key: answered from it, nothing pressed; a row still `Asked` (an end
   nobody knows) answers `Unknown`: not confirmed, never sent again.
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
7. THE TYPE PROVED: `browser.act` `Type` into the message box; its step must show `browser.acted` in
   `browser.step.list`, and a fresh look the same conversation, the same account and exactly the words in the message
   box. Otherwise the box is cleared, the journal says `NotPressed { reason }`, and the send fails with the reason.
8. A PRESS IS TWO CALLS: `browser.press.prepare`, then `browser.press.send` with the prepared step. Every call that
   may be held names the turn and the seat's row in `ActInput::binds`, the press its step's record too. Held: the act
   waits; the same act after the yes goes on (its inner calls find their first answers); the journal says `Pressed`.
It answers `Leaving`; the outcome is the read-back (`lookup`), asked by the channels pack's look-up, of the SAME
identity and word only: a message is proved by the box's attributed rows (BA-1: exactly one message from the member's
own profile with the words whose id was not seen before); a connect only by the TARGET's own control read fresh
(pending). Otherwise "cannot tell", or a person holds the seat; never "not there".

The pull hands on an allowlist: the conversation's id and, of each message of another member, its id (LinkedIn's own
where the box attributes the row, else the page's fallback id), the member's profile key and the words; at most 10,000;
never the box's look. A display name two members share binds no message. The cursor moves only over what is handed on.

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
| 1 | one ask, one press, one read-back; delivered | NOT PASSED: G74 (a fill's call of another pack's verb is judged against every pack on the way: `grant.missing_power`); LI-C1 (the fill gets no recipients: refused, fail closed); "one ask" for a member's send: G174; waits for browser-automation's landing | door pin `today_a_send_through_this_filler_is_refused_at_the_look_at_the_members_seat_need_g74`; bench `a_send_journals_what_it_saw_types_and_presses_once_and_a_repeat_under_its_key_presses_nothing`, `the_read_back_is_proved_only_by_the_attributed_message_and_only_for_its_own_identity` |
| 2 | swallowed: unknown; after close, reopen, tick one look-up, no second press | NOT PASSED: G74; waits for browser-automation's landing | bench: `the_journal_is_committed_before_the_page_is_touched_and_a_send_without_it_presses_nothing` (a row left `Asked` answers `Unknown`, no second press), `a_held_press_makes_the_send_wait_on_it_with_its_journal_committed` |
| 3 | the sixteenth waits by the row; after the owner raises it, it goes | NOT PASSED: LI-N1, and the delivery pack applies no pace yet (its G33) | half: `sentence_3_the_pace_rows_of_linkedin_are_taken_by_the_key_of_the_delivery_pack` |
| 4 | first pull of 7 days; one `channels.event` per message by LinkedIn's ids; a second pull lands nothing; a session that ends stops the pull and the cursor does not move | NOT PASSED: `channels.pull` and `channels.land` are not declared by the channels pack; G74 for the pull's look | bench: `a_pull_hands_on_only_the_messages_of_other_members_and_they_decode_the_same_twice`, `a_pull_takes_linkedins_own_ids_and_a_display_name_two_members_share_names_nobody`, `a_session_that_ended_presses_nothing_and_the_send_and_the_pull_are_refused_with_linkedin_session_ended` |
| 5 | a request to connect to someone pending or connected presses nothing and reports what exists | NOT PASSED: G74; waits for browser-automation's landing; a connected member presses nothing but is reported `connection_state_not_shown` | bench: `a_request_to_connect_to_a_pending_member_presses_nothing_and_reports_already_pending`, `a_connect_presses_the_targets_own_control_and_is_settled_only_by_it` |
| 6 | a member not in the thread reads no event; after an erase of the thread nothing of it is left in this pack | NOT PASSED: no event lands (`channels.land` not declared); no journal row through the door (G74); the journal names only the turn as its source (the thread's row key is not in `EncodeRequest`: NAMES-GAP[channels] LI-C2) | bench: the journal holds no word (first bench test); the pull hands on no value of the look |
| 7a | a secret leaving: the session is in no body, row, receipt or runner; the member types the password in a takeover | NOT PASSED as a door: G5 and G74; the pack reads, keeps and logs no credential, and a row the box marks secret reaches no answer of the pull | bench: `a_session_that_ended_...`, `a_pull_hands_on_only_...` |
| 7b | `linkedin.sweeps` off: a send to a list of people is refused naming the key; on: it goes, in the list of changes | NOT PASSED: NAMES-GAP[channels] LI-C1 | bench: `with_sweeps_off_a_send_to_a_list_of_people_is_refused_naming_the_key_and_with_the_key_on_it_goes` |

The four every pack owes:
- Installed and used with no step by hand: every door installs with the core's verb and one tick;
  `the_channels_pack_reads_what_linkedin_carries_through_its_describe` reads the filler through the real channels pack.
- Close, reopen, tick with the same result once: NOT PASSED through the door (G74); on the bench a repeat under the
  same key presses nothing, and the seat taken back stays unbound on both machines of a vault
  (`a_seat_taken_back_on_one_machine_is_unbound_on_the_other_after_an_exchange_and_a_send_finds_no_seat`).
- A reader who must not see: `a_member_with_the_packs_powers_at_the_same_place_names_and_takes_back_no_seat_of_another_member`
  (a real member at the same place with the pack's member powers: their seat.set of the Owner's address and seat is
  refused, their seat.unset takes back nothing, the Owner's mapping stands; a send at another place finds no seat).
  The declared rule for the seat's kind: G95. A journal row or a pulled event read by that member: NOT PASSED (G74).
- An erase reaches everything with the body switched off: NOT PASSED through the door (no journal row can be made:
  G74). The journal names the turn as its source; the seat row holds ids and is taken back by its own verb.

## The old code, row by row
| piece (brief) | old lines | new | lines |
|---|---|---|---|
| COPY `page_text.rs` | 193 | `src/page_text.rs` (edge: the page's text, not the tool's JSON; no production call reaches its counts: evidence only, the reading's LOW page_text.rs:17) | 89 |
| PORT `conversation_parse.rs`, `normalize_keys.rs`, `mod.rs` (parts), `profile_member` | 250 + 205 + 446 | `src/conversation.rs` | 271 |
| PORT `verified_send.rs`, `verified_connect.rs` | 767 + 445 | `src/proof.rs` and the encode and look-up of `src/body.rs` | 80 + about 330 |
| REWRITE declaration: `setting_keys.rs`, `tables.rs`, policy `lib.rs`, records | 247 + 14 + 224 + 57 | `src/declaration.rs`, `src/lib.rs` | 238 |
| REWRITE the pull: `inbox_sync.rs`, `served_inbox_sync.rs`, `connector_call_transport.rs` | 757 + 158 + 328 | `pull_plan`, `decode` in `src/body.rs` | about 60 |
| REWRITE the seat: `sandbox_host.rs` | 310 | `linkedin.seat.set`, `.unset`; PACK.md | about 40 |
| DROP the seat's caps and kill switch | 608 + 56 + 191 | none: the pace is `delivery.pace`'s rows; the kill switch is the pack switched off | 0 |
| (new) the forms of the port, the box and the identity read, spelled again | none | `src/forms.rs` | 541 |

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
- Every sentence through the base host: G74 (above). The entries' rules are proved on the bench (`src/tests_body.rs`,
  a real store in memory and a scripted box that answers as the browser-automation names page says; the pack's own
  inner journal act commits at once, as an inner act does under the Gate).
- The doors against the real box: browser-automation has not landed; `tests/linkedin/the_box.rs` is its stand-in
  (a seat answers only its run; a press is two calls; it keeps no driver, no outbox and no receipt of a site).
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
`NAMES.md`; the forms are `src/forms.rs`, compared byte for byte with the channels pack's in
`the_forms_of_the_port_read_byte_for_byte_as_the_channels_packs_own` and with the channel-identity pack's in
`the_forms_of_the_identity_read_read_byte_for_byte_as_the_channel_identity_packs_own`.
