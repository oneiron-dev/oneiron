# pack-linkedin: notes of the first build

## The three numbers
- Lines of Rust: 1,291 of code (`src/`, tests apart), 892 of tests; the old rows it stands for: 4,344 lines (the
  table below), of which 855 more are dropped.
- Seconds, on the builders' machine shared with other builders (`tools/crate_seconds.sh`, three runs): the check
  after a one-line edit 0.37, 0.87, 0.70 s; the tests 4.97, 4.88, 4.34 s (measured at 2,128 lines, before the last two commits added 55).
- Tests: 22 (16 in `src/`, 6 doors in `tests/linkedin/`), all passing; 0 ignored.
- The composer is the text box named as the message box: the page's search box above it is never typed into (found by
  this build's own reading; the bench's page carries a search box first).

## What the pack is, as built
It fills `channels.platform` (entries `linkedin.describe`, `.encode`, `.lookup`, `.pull_plan`, `.decode`) and runs one
verb of its own, `linkedin.seat.set` (which seat of the box a LinkedIn address of the caller's is signed in at), and
`linkedin.seat.unset` (the member takes it back). The
send (`encode`) reads the seat's page through `browser.observe`, journals what the conversation showed before (the
fingerprints of every message id on the page) in a row of its own, types the words with `browser.act` and presses the
Send control with `browser.press.send`, in ONE commit: the journal stands before the press leaves, and a repeat under
the same key answers from the journal and presses nothing. It answers `Leaving`; the outcome is the read-back
(`lookup`), asked by the channels pack's look-up: proved, cannot tell, or a person holds the seat; never "not there"
(a page that does not show the words proves nothing).

Where it differs from its brief, and why:
- KINDS: the brief said "no kind". It has two plain tables: `linkedin.seat` (two ids: which seat a person's LinkedIn
  address speaks through; the box gives no way to find a seat by an identity or an origin) and `linkedin.send` (the
  journal of one send; fingerprints only; reader rule `ReadersOfSources`, source the turn, so the turn's readers read
  it and the turn's erase takes it). The lead's line for this pack asks the journal ("journal the request before the
  press; on a run again read the outcome first").
- VALUES: the 15 + 15 a day for `delivery.pace` are NOT declared: the core refuses a pack's value for another pack's
  key (`pack.not_under_own_name`), request LI-N1. `pace_rows()` gives the value; PACK.md tells the Owner to set it.
- `linkedin.inbox.first_read` is NOT declared: no code of the pack can apply it until the channels pack declares
  its pull (`channels.pull` is not declared), and a page's time labels are read as text (the guide, part 3).
- The check-in mode "always ask" at a LinkedIn identity: not built (the brief's need NEW; no form for it).
- The D10 row of the use `session` (origin `https://www.linkedin.com`, class send): not declared, need G5.

## The gate (the brief, section 6)
| # | sentence | result | test |
|---|---|---|---|
| 1 | one ask, one press, one read-back; delivered | NOT PASSED: G74 (the fill's call of `browser.observe` is judged against every pack on the way, and the channels pack's Grant names no verb of the box: `grant.missing_power`); then "delivered" needs the box's look to carry a message's id and sender (NAMES-GAP[browser-automation] BA-1: page text proves nothing, so a send through the box as published rests `unknown`); "one ask" for a member's send: G174; waits for browser-automation's landing | door pin `today_a_send_through_this_filler_is_refused_at_the_look_at_the_members_seat_need_g74`; bench `a_send_journals_what_it_saw_types_and_presses_once_and_a_repeat_under_its_key_presses_nothing` |
| 2 | swallowed: unknown; after close, reopen, tick one look-up, no second press | NOT PASSED: G74; waits for browser-automation's landing | bench: the test above (repeat presses nothing) and `the_read_back_of_page_text_cannot_tell_and_never_says_not_there_and_a_seat_a_person_holds_waits_for_them` |
| 3 | the sixteenth waits by the row; after the owner raises it, it goes | NOT PASSED: LI-N1 (the row cannot ship with the pack), and the delivery pack applies no pace yet (its G33) | half: `sentence_3_the_pace_rows_of_linkedin_are_taken_by_the_key_of_the_delivery_pack` |
| 4 | first pull of 7 days; one `channels.event` per message by LinkedIn's ids; a second pull lands nothing; a session that ends stops the pull and the cursor does not move | NOT PASSED: `channels.pull` and `channels.land` are not declared by the channels pack; G74 for the pull's look | bench: `a_pulled_page_decodes_into_one_event_per_message_of_another_member_and_the_same_page_gives_the_same_events`, `a_session_that_ended_presses_nothing_and_the_send_and_the_pull_are_refused_with_linkedin_session_ended` |
| 5 | a request to connect to someone pending or connected presses nothing and reports what exists | NOT PASSED: G74; waits for browser-automation's landing (and BA-4: which press verb a Connect control goes under) | bench: `a_request_to_connect_to_a_pending_member_presses_nothing_and_reports_already_pending` |
| 6 | a member not in the thread reads no event; after an erase of the thread nothing of it is left in this pack | NOT PASSED: no event lands (`channels.land` not declared); no journal row can be made through the door (G74) | bench: the journal holds no word (first bench test); the kind's reader rule and source are declared |
| 7a | a secret leaving: the session is in no body, row, receipt or runner; the member types the password in a takeover | NOT PASSED as a door: G5 (the session in custody, lent into the box) and G74; the pack reads, keeps and logs no credential (no code path takes one) | bench: `a_session_that_ended_...` (a checkpoint page refuses `linkedin.session_ended`, nothing pressed, nothing written) |
| 7b | `linkedin.sweeps` off: a send to a list of people is refused naming the key; on: it goes, in the list of changes | NOT PASSED: NAMES-GAP[channels] LI-C1: the fill is not handed the send's recipients (probed through the base host: a thread of two contacts passes the rule and stops at G74) | bench: `with_sweeps_off_a_send_to_a_list_of_people_is_refused_naming_the_key_and_with_the_key_on_it_goes` |

The four every pack owes:
- Installed and used with no step by hand: every door installs with the core's verb and one tick;
  `the_channels_pack_reads_what_linkedin_carries_through_its_describe` reads the filler through the real channels pack.
- Close, reopen, tick with the same result once: NOT PASSED through the door (G74); on the bench a repeat under the
  same key presses nothing.
- A reader who must not see: `a_member_without_the_power_names_no_seat_and_a_send_elsewhere_finds_no_seat` (an agent
  with no power names no seat; a send at another place finds no seat and presses nothing).
- An erase reaches everything with the body switched off: NOT PASSED through the door (no journal row can be made:
  G74). The journal names the turn as its source; the seat row stays and its own verb removes it (below).

## The old code, row by row
| piece (brief) | old lines | new | lines |
|---|---|---|---|
| COPY `page_text.rs` | 193 | `src/page_text.rs` (edge: the page's text, not the tool's JSON; the brief said "no import of the engine": it had five) | 89 |
| PORT `conversation_parse.rs`, `normalize_keys.rs`, `mod.rs` (parts), `profile_member` | 250 + 205 + 446 | `src/conversation.rs` | 211 |
| PORT `verified_send.rs`, `verified_connect.rs` | 767 + 445 | `src/proof.rs` and the encode and look-up of `src/body.rs` | 80 + about 150 |
| REWRITE declaration: `setting_keys.rs`, `tables.rs`, policy `lib.rs`, records | 247 + 14 + 224 + 57 | `src/declaration.rs`, `src/lib.rs` | 196 |
| REWRITE the pull: `inbox_sync.rs`, `served_inbox_sync.rs`, `connector_call_transport.rs` | 757 + 158 + 328 | `pull_plan`, `decode` in `src/body.rs` | about 45 |
| REWRITE the seat: `sandbox_host.rs` | 310 | `linkedin.seat.set`; PACK.md | about 15 |
| DROP the seat's caps and kill switch | 608 + 56 + 191 | none: the pace is `delivery.pace`'s rows; the kill switch is the pack switched off | 0 |
| (new) the forms of the port and the box, spelled again | none | `src/forms.rs` | 339 |

Rules of the old files kept, and where: LI-I1 (one new message of this seat with the words proves a send; text,
an older id, two new ones do not) in `proof::judge_send`; FIX 12329 (the counterparty's turns are not counted; a
match is a run of whole lines; page text is evidence, no proof) in `page_text.rs`; FIX 8790 (ids from addresses,
bounded at 256 and 512 bytes, no delimiter) in `conversation.rs`; FIX 8791 (a missing or ambiguous connection state
is never connectable; nothing is pressed again) in `proof::connect_before`, `conversation::connection`; the fallback
id of a page message (thread, time label, body) in `conversation::page_messages`. NOT carried (the brief, section 9):
the loop of 3 to 25 reads, the 250 threads and 1,000 messages of a pull, the ceiling of 366 days, the cap's midnight.
A ceiling in code keeps the process alive on a hostile page (`MAX_ROWS_READ`, 100,000 rows).

## What stays after an erase, and why
- `linkedin.send`: goes with the erase of the turn it was written from (`ReadersOfSources`, source the turn). It holds
  fingerprints of the conversation's id, of the words and of the ids seen before; never a word.
- `linkedin.seat`: stays after an erase. It holds two ids (the seat, under a fingerprint of the identity and the
  person), no word, no address. The member takes it back with `linkedin.seat.unset` (the core's delete refuses a row
  of a pack's own table): `a_member_takes_back_the_seat_they_named_and_the_row_goes`.

## What is NOT done, each with its reason
- Every sentence through the base host: G74 (above). The entries' rules are proved on the bench (`src/tests_body.rs`,
  a real store in memory and a scripted box that answers as the browser-automation names page says).
- The doors against the real box: browser-automation has not landed; `tests/linkedin/the_box.rs` is its stand-in.
- Opening the conversation before a send: the seat must already show it (`Failed { seat_not_at_conversation }`):
  the box gives one act no step chain (open, then look) (BA-3).
- A note with a request to connect: refused `note_not_carried_yet` (the note is typed into a dialog the press opens).
- A check that the identity of `linkedin.seat.set` speaks for the caller (through `identity.read.own`; the row is
  keyed by the person the act is for, so a seat one person names is pressed only in sends made for that person).
- The inbox page (the list of conversations) and the first read's window: the pull reads the page the seat shows.
- The table of outside requests' row of the use `session`: G5.

## Names others lean on
None (no pack leans on this one). The port's entries, the verb, the kinds, the key and the words are in the job's
`NAMES.md`; the forms are `src/forms.rs`, compared byte for byte with the channels pack's in
`the_forms_of_the_port_read_byte_for_byte_as_the_channels_packs_own`.
