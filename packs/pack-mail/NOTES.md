# pack-mail: notes of the build (mail wave, Tue 1 Dec 2026; six runs)

Second core wave, the pack's three owed things (Wed 2 Dec 2026): check **0.46 s** | tests **9.9 s** | **7,461** lines, measured once with `JOBS=5 RUNS=3 tools/crate_seconds.sh pack-mail` on the builders' host while other builds ran beside it (load 24 to 76; `cargo check --workspace` after the same edit 0.61 s). The run added 4 lines of code and removed 2, and added 8 lines of tests and removed 7.
Three numbers (sixth run): `cargo check -p pack-mail` after a warm one-line edit **0.31 s** | `cargo test -p pack-mail` **6.3 s** (the unit tests and ONE binary of the tests through the Gate; 72 and 70 tests) | **7,492** lines of Rust: 2,436 of the pack's own, 2,554 of its tests, 2,502 of the parsers with their tests (`src/parse/`).
Measured three times with `JOBS=6 RUNS=5 tools/crate_seconds.sh pack-mail` on the builders' host at load 5 to 9: the check 0.31, 0.31 and 0.31 s (`cargo check --workspace` after the same edit 0.36 s each time), the tests 6.33, 6.19 and 6.40 s. The sixth run added 14 lines of code and removed 7, and added 30 lines of tests and removed 10.
The fifth run's numbers: check **0.30 s**, tests **6.3 s**, **7,465** lines (2,429 of the pack's own, 2,534 of its tests, 2,502 of the parsers).
Its three measurements, taken with `JOBS=6 RUNS=5 tools/crate_seconds.sh pack-mail` on the builders' host at load 3 to 5: the check 0.30, 0.30 and 0.31 s (`cargo check --workspace` after the same edit 0.37, 0.36 and 0.37 s), the tests 6.26, 6.27 and 6.19 s. The fifth run added 30 lines of code and removed 22, and added 49 lines of tests and removed 1.
The fourth run's numbers: check **0.30 s**, tests **6.1 s**, **7,409** lines (2,414 of the pack's own, 2,486 of its tests, 2,509 of the parsers).
Its three measurements, at load 2 to 4: the check 0.30, 0.30 and 0.30 s (`cargo check --workspace` after the same edit 0.36, 0.38 and 0.37 s), the tests 6.12, 6.16 and 6.14 s. The fourth run added 56 lines of code and removed 44, and added 116 lines of tests and removed 6.
The third run's numbers: check **0.27 s**, tests **5.8 s**, **7,287** lines (2,402 of the pack's own, 2,376 of its tests, 2,509 of the parsers).
Its three measurements, taken with `JOBS=6 RUNS=5 tools/crate_seconds.sh pack-mail` on the builders' host at load 9 to 11: the check 0.27, 0.27 and 0.27 s (`cargo check --workspace` after the same edit 0.36, 0.33 and 0.33 s), the tests 5.79, 5.78 and 5.85 s. The third run added 151 lines of code and removed 84, and added 218 lines of tests and removed 42 (the measurements were taken four lines of tests before the end).
The second run's numbers: check **0.26 s**, tests **5.5 s**, **7,044** lines (2,335 of the pack's own, 2,200 of its tests, 2,509 of the parsers).
Its three measurements, at load 9 to 11: the check 0.26, 0.26 and 0.26 s (`cargo check --workspace` after the same edit 0.32 s each time), the tests 5.27, 5.62 and 5.53 s (a fourth measurement, with other builds running beside it: 0.47 s and 11.8 s). With three test binaries and 16 tests fewer, earlier in this run: 6.3 to 6.5 s, and 14.6 s once at load 40; the first run measured 0.24 to 0.31 s for the check and 5.95 to 8.46 s for the tests.

No core file was changed by the pack's builder, and `CORE-CHANGE-REQUESTS.md` is empty. The first run filed no
request; the second filed one and took it out again on the lead's word (below). The first run's gate was counted with two needs of the core all the same, and the core carries both now; the second
run takes them up and runs the gate again:
- The look-up of a send whose answer nobody heard is the pack's own question and the pack's own reading (the contract's
  `RequestFrame::look_up` and `CompiledBody::read_look_up`). The controlled service answers it as Gmail answers a search.
  See "The look-up of a send" below.
- A pack's role presets join the role table in force: the tests give a member the role and no power of mail's by name.
One request was filed in the second run (a send bound to more than one row) and taken out again when the lead took
back the word that needed it; see "What stops a send". The second run also merged the parsers' second run, mended the
lines of two second readings (of the parsers and of the first run's pack) that the lead marked, and went through every
route of the controlled service again. The reading's lines on the copy were built by another builder beside this
run (`src/body/fetch.rs`, `src/wire/gmail.rs`, `tests/mail/fetch_rules.rs`) and merged at its end; see "The copy's
rules". The tests through the Gate and the base host are one test binary now (`tests/mail/`).

The third run mended the lines of one more reading of the pack, by a second reader, and changed nothing outside
`packs/pack-mail/`: no core file, no request (`CORE-CHANGE-REQUESTS.md` is empty). Its two heavy lines, each with a
test that was red before the mend: a look-up of a send that finds nothing is no proof (see "The look-up of a send"),
and the mailbox is checked at every use of the login (see "What stops a send"). Eight lighter lines are in "The copy's
rules" and in the wire's readers (a send's answer is held to the look-up's id check: cases written first, not run red); what of that reading is NOT done is listed under "Not built, and why".

The fourth run, a short one, mended the lines of the second reading of the third run and changed nothing outside
`packs/pack-mail/`: no core file, no request (`CORE-CHANGE-REQUESTS.md` is empty). Its three medium lines, each with a
test: a file name cannot forge a line of the record, and a refused step counts its requests and rests (both tests red
on the third run's head), and the open of an attachment has the test of its mailbox check (red with the check taken
out of the open). Its light lines are in "The copy's rules"; what of that reading is NOT done is under "Not built, and why".

## Gate G2, sentence by sentence (`tests/mail/gate_g2.rs`, through the base host against a Gmail-shaped service on loopback)

| sentence | state | test |
|---|---|---|
| mail is installed | passed | `mail_is_installed` |
| imports a mailbox | passed | `it_imports_a_mailbox` |
| finds a message | passed | `it_finds_a_message` |
| drafts, confirms | passed | `it_drafts_and_confirms` |
| exactly one send is seen at the provider and its settlement is heard in mail | passed | `exactly_one_send_is_seen_at_the_provider_and_its_settlement_is_heard_in_mail` |
| after close, reopen and tick, still one send | passed | `after_close_reopen_and_tick_still_one_send` |
| a changed envelope is not sent under the earlier approval | passed | `a_changed_envelope_is_not_sent_under_the_earlier_approval` |
| a forced renewal of the login leaves no token in any row | passed | `a_forced_renewal_of_the_login_leaves_no_token_in_any_row` |
| a second reader does not see hidden mail | passed | `a_second_reader_does_not_see_hidden_mail` |
| an erase leaves no message content in intent or answer rows | passed | `an_erase_leaves_no_message_content_in_intent_or_answer_rows` |
| the whole path in one vault, in order | passed | `the_whole_path_in_one_vault_in_order` |
| its check after a one-line edit is near 0.25 seconds | passed (sixth run: 0.31 s in each of three measurements; fifth run: 0.30, 0.30 and 0.31 s; fourth run: 0.30 s in each of three measurements; third run: 0.27 s in each of three; second run: 0.26 s in each of the last three, 0.39 s once with the host at load 40) | the first number above |
| IMAP and SMTP | NOT PASSED | not carried: the seams have no account-bound session; `mail.account.connect` refuses another service with `mail.wire_not_carried` (`imap_and_smtp_are_not_carried_and_an_account_of_another_service_is_refused`) |

Run again at the end of the sixth run, in the whole gate: 12 of 12 pass, unchanged. Run again at the end of the third run: 12 of 12 tests of `tests/mail/gate_g2.rs` pass, unchanged. Run again in the second run, after the core's two changes were merged: 12 of 12 pass, and three of them prove more than before ("still one send" counts the send before the close too; the second reader is also tried from one facet of the mailbox's own world and, with no role, in the mailbox's own place; the issuer's route takes a refresh grant alone).

What the tests do by hand, and what they do not: nothing gives the pack a Grant and nothing lifts a hold (`pack.install`,
one tick). The Owner keeps the login with `secret.put`, lets a second person in and gives her the ROLE of a member with
the core's own verb (`grant.give` with the role and no power by name), and confirms with `checkin.open_asks` and
`checkin.answer`. What a member may do with mail is what mail's preset for the role lists; a person with no role is
refused (`a_person_with_no_role_is_refused_and_a_member_holds_what_mails_preset_gives` in `tests/mail/real_vault.rs`).

Five things a reader of the table should know:
- "drafts, confirms": by Check-in's shipped table an Owner's own send goes with no ask, and a member's always asks. So the
  one who drafts and asks for the send in these tests is a member of the mailbox's place, and the Owner confirms.
- The look-up of a send whose outcome is unknown is declared (`mail.service.send`, `look_up`) and carried by the send's
  own request; no sentence of the gate needs it, and `tests/mail/real_vault.rs` proves it (three tests, below).
- "a changed envelope is not sent under the earlier approval": a new revision put while the send is held is refused by
  the pack's own check of the approved version of the outgoing row (`mail.draft_changed`); the Gate's fence guards the
  record that holds the words (a change after the approval: the erase of the record while the send is journalled).
- "a second reader does not see hidden mail": the second reader is a member of ANOTHER place: the role, by mail's preset, gives
  him mail's reads. At the mailbox's place he is refused; at his own his reads run and give him an empty list; a draft and
  the account of the mailbox's place, asked by their ids, are answered exactly as things that are not there.
- "an erase leaves no message content": proved by a scan of every stored row for the message's words, the draft's
  words, the recipient's address and the bytes the send carried, after first asserting where those bytes sat.

What else is proved through the Gate (`tests/mail/real_vault.rs`, 31 tests): the core alone finds and erases a message with
the pack switched off; a replay and a stale anchor; an interrupted step; the pace of a copy; a copy the service deleted,
kept and labelled, or forgotten; the estimate of a copy's time; a refused step shown on its account; the import of an
archive with an escaped From line, resumed; a message of an archive past the size bound, counted and not landed; a reply
to its sender in its thread; a lost answer looked up and settled once with no second send; a look-up that finds nothing
although the service took the send (no second request to the send's route, not recorded as sent, the Owner asked,
before and after a reopen); a look-up that cannot tell (the Owner is asked, nothing is sent
again); a success that names no message, settled as not confirmed; a refused
send; the erase of a draft's record while its send is journalled and has not left (nothing leaves, nothing is kept) and
while it is held; a login taken back between the journal and the tick; a send resumed after its account was
disconnected or connected again with another login; a reply resumed after the message it answers is gone; the account's
life and the copy policy; a reconnect with another login, checked again before anything is copied or sent; two messages
with one Message-ID; an attachment's description, and its bytes only from a connected and checked account; threads and a
discarded draft; with "search only", a search of the service that lands what it finds once; the rest after "too many
requests"; forget by Memory's delete after the Owner's word; the search across every mailbox, off until the Owner opens
it and logged; a send's recipients by role, Bcc included; a login that opens another mailbox than the account's; a
login rotated to another mailbox between two steps of a copy (nothing more is copied, found or opened) and between
the ask and the approval of a send (nothing leaves); a
person with no role refused and a member's powers by the preset alone.

The sixth run, the last and a short one, mended two medium and two light lines of the second reading of the fifth
run and changed nothing outside `packs/pack-mail/`: no core file, no request (`CORE-CHANGE-REQUESTS.md` is empty). The
first medium line, with a test that was red on the fifth run's head (`another_packs_holder_is_not_mails_own_act`):
the pack's own act is the act of THIS pack's holder, by its kind and by the pack's name, so another pack's job that
holds `mail.fetch` and calls it calls by hand. No seam offers the Gate's rule for a pack's holder (the core's
`core-gate-read`, `judge::pack_holder`), so the pack writes its purpose a second time (`PACK_HOLDER` in
`body/fetch.rs`); the tests that run the pack's own job through the Gate hold the two together. The second medium
line was NOT DONE in that run (no call of `mail.fetch` by a machine or by another pack went through the Gate in a
test) and is DONE IN PART since the second core wave (`tests/mail/fetch_callers.rs`, on the helpers of
`proofs/proofs-host`): another pack's nested call is proved through the Gate, a machine's as far as the Gate's hold
(see "Not built, and why"); the test of `own_act` is named for what it proves, the function. The
two light lines: the import's count `unreadable` is asserted (0, and 1 for an archive message with no header field),
and the reason written for the four vault-only copy keys is the true one.

The fifth run, a short one, mended three medium and two light lines of the second reading of the fourth run and
changed nothing outside `packs/pack-mail/`: no core file, no request (`CORE-CHANGE-REQUESTS.md` is empty). The three
medium lines, each with a test that was red on the fourth run's head: the pack's own act is the act whose actor is
the pack (a machine's call is a call by hand, as a person's); a server's error has a word of its own and does not
rest; the four copy keys are offered at the vault alone. The test of the first is of the value function alone: the
pack's harness has one machine, so no machine's call goes through the Gate there (see "Not built, and why"). The two
light lines: the import's answer counts a message that does not read as mail (`unreadable`), and
`parse::normal_address` is the address module's function re-exported.

## The copy's rules (`body/fetch.rs`; `tests/mail/fetch_rules.rs`, 26 tests)

What the fetch step keeps of the old importer (old `mail_pack/importer.rs`, `landing.rs`, `provider_delete.rs`), each
held by a test of its own: two messages that differ in a recipient or in an attachment's bytes are two; a duplicate on
one page keeps its own state row, and its delete is seen; forgetting one occurrence keeps a record another live
occurrence points to; a held message's label change is read (its labels alone) and a move to Trash labels the copy, a
move back makes it present again; the change feed lands no draft until it is sent; after a lost anchor the copy lists
again and then SETTLES: each copy the listing did not name is asked for by its id, and absence from the listing alone
labels nothing (the cursor's `relist_since` and `settled_to`); the state row follows the record (a record already gone
is "forgotten" with no second delete and no ask, and a held delete the Owner approved is "forgotten" at the next step);
a call of the job by hand copies only the accounts inside its place (by hand is every actor but the holder of this
pack's own Grant: a person, a machine, and another pack that holds the power `mail.fetch`; `own_act`), and a record
such a caller is not shown is not
"gone"; every request counts against the pace
(`Pace::take`), a whole message as 60 units and its labels alone as 5 (the default table of `mail.pace.request_units`),
and a minute that cannot pay for a request asks nothing; a 403 whose reason is a rate limit and a 429 both read as a
rest; a change feed whose list is no list is refused and the cursor stays. A search answered "too many requests" stores
the rest and tells its caller; a person's search is refused inside a rest the service set and is NOT held by the
copy's own spent minute or day (new mail still reads while a big mailbox copies).

Added in the third run, each with a test. Seven were run red on the code before the mend; the cases of the one on an
entry that does not read (the second line below) were written before its mend and not run on the old code:
- The profile is read first at every step and every search, counted against the pace as the table's cheapest request
  (`check_mailbox`); with nothing new a firing makes two requests, the profile and the change feed.
- A page of the change feed with one entry that does not read (a record that is no object, a change that names no
  message, a page token of another type) is refused whole, and the cursor stays (the pure reader's cases, and through
  the Gate `a_change_feed_whose_list_is_no_list_is_refused_and_the_cursor_stays` with a nested entry that names none).
- A page of the change feed that one window of the pace does not pay for is worked through across firings: the cursor
  keeps how many of the page's added messages and label changes are applied (`feed_done`), committed with them, and no
  label change is asked for twice. The feed only grows at its end, which is what the two counts lean on.
- Every restoration of a page is staged before any of its deletes: a record one occurrence came back to is not
  forgotten for another occurrence that left on the same page (within one window of the pace).
- A copy labelled as deleted that the listing after a lost anchor names again is asked for at the service (its labels)
  and is present again; an erased or forgotten copy keeps its fence.
- Two copies are one message only when Reply-To, In-Reply-To and References agree as well: a reply is routed by them.
- A search by hand that the minute's units stop, before its listing or while its messages land, answers with the
  moment the account rests until (`SearchOutput::rests_until`), never as "the service found nothing".
- An attachment is opened from an occurrence that is present, and only as a part the record describes as an attachment.

The fourth run's lines (the second reading of the third run):
- A file name cannot forge a line of the record. The record describes its attachments one a line, the fields a tab
  apart; where the line is written, each control character of the name and of the type is one space. One function
  (`body/read.rs`, `attachments_of`) reads those lines, for the read of a message and for the open of an attachment,
  and a line that is not exactly four fields describes nothing.
- A refused step counts and rests. The units of the requests a refused step made stay on the cursor, whatever word it
  ends in; nothing of it lands and the cursor's place stays. After `mail.wrong_mailbox` (a login rotated to another
  mailbox) and `mail.answer_unreadable` (a page that does not read) the account rests for
  `mail.pace.rest_after_rate_limit_ms`, the Setting the rate limit's rest reads: no new key. The word stays on the
  cursor through the rest, where the account's person sees it. A search by hand is held by a rate limit's rest alone
  and checks the mailbox itself. A server's error (a 500, a 503) is neither: it reads as `mail.service_error`, a word
  of its own, is counted and shown, and the account does not rest (the next firing asks again).
- How an account leaves a page of the change feed it cannot read: it does not pass it. It asks for the page again once
  after each rest and goes on when the answer reads; when the anchor has grown too old meanwhile, the listing after a
  lost anchor takes over. Nothing skips the page.
- At the defaults the rest (60 s) ends before the job's next firing (every 300 s, `FETCH_EVERY_MS`), so a refusal that
  lasts is asked for once a firing, counted against the pace; the rest holds firings back where the Setting is longer
  than the job's interval (the test sets three intervals). Whether the default should be longer is the Owner's value
  to set and the lead's line to weigh.
- The change feed restores a copy labelled deleted only when its record is still there, as the listing after a lost
  anchor does; a copy whose record was erased keeps its label and the service is asked nothing for it (its test was
  red with the guard taken out).
- The count of the added messages of a page of the change feed has its test: one message a window, and a message
  that arrives between two firings lands last, none read twice.

A message the service and an archive both gave (`Landing::keep_handed_in`):
- The person handed it in, so the erase of the account's row leaves it, whichever of the two gave it first. Memory
  takes no source off a record (need MAIL-SOURCE-OFF), so where the service gave it first the import puts a record
  with the same words and fields, written from nothing, in the old one's place and deletes the old one in the same
  batch: the message is found once all the while, and the import counts it as `already_here`
  (`a_message_an_archive_also_gave_outlives_the_erase_of_the_account_whose_service_gave_it`).
- The message has another id from then on. The state rows of the service's copies name the new record, and one more, by
  the old record's id, leads a reply that was drafted before to it (`in_place_of`), under the approval the reply has
  (`a_reply_drafted_before_an_archive_gave_its_message_too_still_goes_in_its_thread`).
- THE PRICE: what was written FROM the old record before the import goes on naming it: a stage of `pack-crm`, a draft
  that carries a file of the message. The erase of the account's row still takes such a row; the erase of the message
  alone, which is the new record, no longer does. Such a draft takes no new words either (`memory.source_not_shown`)
  until its parts are put again. Nothing in the pack can mend this: it is what MAIL-SOURCE-OFF asks for.
- Left with the account, as before this rule: a message the one who imports is not shown, and one that was put away.
  A message of an archive that was imported before this rule is kept from the next import of it on.
- An import that replaces many records is slow: see mb-26.

## The lines of old code the crate stands for (old paths, lines at fc850abbb26)

| piece | new | old |
|---|---|---|
| the declaration, the names, the forms | `lib.rs` 240, `declaration.rs` 187, `forms.rs` 377 | `crates/oneiron-verb-wire/src/mail_pack/` 1,022; `mail_pack/pack.rs` 57; `mail_pack/mod.rs` 162; `crates/oneiron-mail-pack/` 175; `mail_pack/tables.rs` 162; `mail_pack/state.rs` 379; `mail_pack/setting_keys.rs` 185 |
| the account | `body/account.rs` 75 | `mail_pack/source.rs` 144; `mail_pack/doors.rs` 637 |
| the Gmail wire | `wire/gmail.rs` 306 | `mail_pack/gmail.rs` 880; `channel_identity_provider/gmail/http.rs` 327; the request and look-up of `channel_identity_provider/gmail/send.rs` 1,133 |
| the fetch job, landing, the pace, the provider's delete, the attachment description, the estimate of a copy's time, the search of the service | `body/fetch.rs` 656 | `mail_pack/importer.rs` 783; `mail_pack/landing.rs` 724; `mail_pack/local_sync.rs` 126; `channel_identity_provider/mailbox_cursor.rs` 169; `mail_pack/provider_delete.rs` 310; `crates/oneiron-server/src/mail_host.rs` 86 |
| find, the reads, the search across every mailbox, an attachment on open | `body/read.rs` 123 | `mail_pack/search.rs` 223; `mail_pack/inbox.rs` 184 |
| draft, send, the outcome | `body/send.rs` 201 | `mail_pack/reply.rs` 1,704; `mail_pack/reply_send.rs` 419; `mail_pack/reply_custody.rs` 406; `mail_pack/reply_ask.rs` 202; `outbound_intent_ledger/settlement.rs` 541 |
| the import of an archive | `body/import.rs` 41 | `mail_pack/mbox_import.rs` 649; `crates/oneiron-verb-wire/src/mail_pack/mbox_import.rs` 27 |
| the body's frame and helpers | `body/mod.rs` 218 | (the lifted Vault facade of `mail_pack/pack.rs` and `mail_pack/mod.rs`, counted above) |
| a login that renews itself | none: the broker's and the host's | `mail_pack/credential.rs` 312; `connector_key/setup/google_code.rs` 110 |

The pack's own code, its tests and the parsers apart, is 2,335 lines for about 12,000 lines of old code named above.
Not counted: the parsers (`src/parse/`, the second builder's port of `mail_pack/mime.rs`, `rest.rs`, `reply_mime.rs`,
`reply_recipients.rs`, `mbox.rs` and the thread key), and what is dropped with the one Check-in and the one Grant
(the old folder of the ask before a send, 14,172 lines; `outbound_chokepoint/` 6,031; `outbound_grant/` 2,659).

## The names others lean on

A pack that leans on mail names these and nothing else of it.

- The send verb: `mail.message.send`. Its arguments (`forms::SendArgs`) name the outgoing row's id, the VERSION of that
  row that is approved and the version of the draft revision's record (`forms::DraftView::version` and `draft_version`,
  from `mail.draft.read`); the recipients are in the frame
  (`ActInput::recipients`), exactly the recipients of the current draft revision.
- The entry that hears a send's outcome (only the core calls it): `mail.message.outcome`.
- The outgoing row: kind `mail.outgoing`, table `mail.outgoing`, keyed by the outgoing id (`RowKey::by_id`), form
  `forms::OutgoingRow`. It holds no content (ids, a state, moments). Its delivery fields: `state` (`Drafted`, `Sending`,
  `Sent`, `Failed`, `NotConfirmed`, `Discarded`), `sent_under` (the act and the number of its request), `message_id`
  (the RFC Message-ID the send carries, drawn from the act's id and the revision), `provider_id` and `provider_thread` (what the mail
  service named the sent message; "sent" is written only with a `provider_id`), `failed_with` (the word a failed or
  unconfirmed send ended in), `settled_at`, and `login` (the handle of the kept login the revision was drafted under).
- WHO READS AN OUTGOING ROW, AND WHAT A HEARER OF `mail.outgoing` IS TOLD: the kind declares
  `ReaderRule::ReadersOfSources`, and every outgoing row is written (by `mail.draft.put`, through Memory's
  `put_table_row_in_batch`) FROM ITS ACCOUNT'S ROW (`mail.account`, `RowKey::by_id("mail.account", account)`). Whoever may
  read the row's place and that account row may read it. A pack that lists `mail.outgoing` in `hears` is handed a
  `HeardChange { key, kind: "mail.outgoing", how }` (`how`: `Changed` at each write: drafted, sending, sent, failed, not
  confirmed, discarded; `Erased` when it goes) at each change, only where EVERY reader of its own entry may read the
  row by that rule; it reads the row through its own act's view (`view.get(&key)`, `row.read::<OutgoingRow>()`): all
  of the fields above, and nothing of the draft's words, subject or recipients (they are in the revision's record, read
  by the record's own rules). The end of a send is `state` `Sent` (with `provider_id`), `Failed` (with `failed_with`) or
  `NotConfirmed`. Proved through the base host in `tests/mail/outgoing_heard.rs`. Who ASKED the send decides nothing:
  the hearer is judged by its own Grant (its entry runs under it), as every heard row is. A row written before this rule
  names no source and is read by the Owner alone.
- The kinds others hear: `mail.message` (a message landed: a record of Memory's, fields `thread`, `subject`,
  `message_id`, `references`, `from`, `reply_to`, `to`, `cc` (the address headers as the message names them, one
  mailbox a line), `date`, `attachments` (one a line: part, name, type, length)), `mail.message_state` (the labelled state of one
  copy, form `forms::MessageStateRow`: `Present`, `DeletedAtService`, `Forgotten`, `ForgetAsked`; this is the fact a re-judging of
  claims starts from, and mail walks no claim), `mail.outgoing` (a send and its settlement), `mail.account`.
- WHERE A MESSAGE CAME FROM: one that the account's own service gave is written FROM the account's row
  (`RowKey::by_id("mail.account", account)`), its one direct source, and is read by whoever may read its place and that
  row. One of an archive a person handed in names no account, whatever its headers say, and neither does one that both
  gave (see "The copy's rules") nor one that landed before this rule. How far ONE account is trusted as a source is
  the Setting `mail.source.level` at that row: a name, `standard` until it is set, normal, no permission; nothing of
  mail reads it.
- The search of the service: `mail.message.search` (`forms::SearchArgs`: the account and a query in the service's
  own language); it lands what it finds and answers counts; the messages are read with `mail.message.find`.
- The draft: `mail.draft.put` (`forms::DraftArgs`), one record of kind `mail.draft` per revision: its text is the words,
  its fields are `subject`, `revision`, and `to`, `cc`, `bcc` (one address a line).
- The account's id: `pack_mail::account_id(service, address)`. The Owner binds the account's kept login to this id, to
  the mail service's host, and to the four verbs that use it: `mail.fetch`, `mail.message.send`,
  `mail.message.search` and `mail.attachment.read` (the purpose of a use is the verb's name).
- The port a request to the mail service leaves through: `mail.service`, with the operations `mail.service.anchor`,
  `mail.service.list`, `mail.service.get`, `mail.service.history` (reads outside) and `mail.service.send` (an effect
  outside that declares a look-up). Its request and answer are the contract's `RequestFrame` and `FarAnswer`.

## The controlled service: every route, the old file its shapes were read from, and where it differs from the provider (`tests/mail/harness.rs`)

Each route was gone through again in the second run. "Old file" is where the request the pack makes and the fields it
reads of the answer were read from; the last column names every way the route answers that Gmail does not.

| route | answers | old file | differs from Gmail |
|---|---|---|---|
| `GET /gmail/v1/users/me/profile` | 200 `emailAddress` (the mailbox the login in use opens), `messagesTotal`, `threadsTotal`, `historyId` | `crates/oneiron/src/mail_pack/gmail.rs` (`profile`, `current_anchor`, `reads_mailbox`) | no |
| `GET /gmail/v1/users/me/messages` with `maxResults`, `q`, `pageToken` | 200 `messages[].id`, `threadId`, `nextPageToken`, `resultSizeEstimate`; no `messages` for an empty page (mended in the second run: it wrote an empty list); Trash and spam left out | the same file (`listed_ids`, `list_page`, `search_page`) | the page token is a number (Gmail's is opaque; the pack hands it back unread); `q` is read as far as the tests need it: the words of a search's group are matched against the raw message, `-in:drafts` and `after:` are not applied (the mailbox holds no draft and no test dates its messages) |
| `GET /gmail/v1/users/me/messages/<id>?format=raw` | 200 `id`, `threadId`, `labelIds`, `historyId`, `internalDate`, `sizeEstimate`, and `raw` (base64url) only when `format=raw` is asked (mended in the second run); 404 with Gmail's error object when gone; 500 for a message a test breaks | the same file (`raw_address_headers`, `labels_of`, `found_or_gone`) | `internalDate` is one constant (the pack reads the Date header, not this field); no `snippet` |
| `GET /gmail/v1/users/me/history` with `startHistoryId` | 200 `history[].id`, `messagesAdded`, `messagesDeleted`, `historyId`; no `history` when nothing changed (mended in the second run); 404 for an anchor too old | the same file (`history`) | one page always (`maxResults` and `pageToken` are not applied); `historyTypes` is not applied (the tests record only the kinds the pack asks for); label changes are not recorded |
| `POST /gmail/v1/users/me/messages/send` with `raw`, `threadId` | 200 `id`, `threadId` (the one asked for, or a new one), `labelIds: ["SENT"]`; 400 for a body that is not declared JSON or a `raw` that is no base64url (both mended in the second run); 403 with Gmail's error object when a test has it refuse | `crates/oneiron/src/channel_identity_provider/gmail/http.rs` (`send_message`, `post_send`) | `raw` is decoded with the pack's own strict reader; one switch of the tests makes it answer a send it took with 200 and `{}`, which no provider does: the door of a success that names no message |
| `GET /gmail/v1/users/me/messages?q=rfc822msgid:<id>&labelIds=SENT&maxResults=1` (the look-up of a send) | 200 `messages: [{id, threadId}]`, `resultSizeEstimate: 1` when its sent mail holds a message with that Message-ID; 200 `resultSizeEstimate: 0` and no `messages` when it holds none; 503 with Gmail's error object when a test puts the search out of service | the same file (`search_sent`) | one switch of the tests makes the search find nothing although the sent mail holds the message: an index behind the mailbox, which is the door of "a miss is no proof" (third run). Otherwise no (mended in the second run: it answered 404 for none and knew a send by a header of the host's) |
| `GET /gmail/v1/users/me/messages/<id>?format=minimal` (a held message's labels) | 200 `id`, `threadId`, `labelIds` and no `raw`; 404 when gone | the same file (`history`, the minimal read of a changed message) | no |
| a refused login, on every route | 401 with Gmail's error object | the same file (the 401 branch of `post_send`) | no `WWW-Authenticate` header (the pack reads the status) |
| "too many requests", on the reads | 429 with Gmail's error object | none: the old wire read no rate limit apart (`mail_pack/gmail.rs` `get` fails on any status that is no success) | Gmail also answers 403 with the reason `rateLimitExceeded` or `userRateLimitExceeded`; the pack reads that 403 as a rest too and any other 403 as a refused login (proved on the wire's pure reader; this service answers only the 429) |
| `POST /token` at the issuer | 200 `access_token`, `expires_in`, `token_type` for a form with `grant_type=refresh_token` and the kept refresh value; 400 `invalid_grant` for any other body (mended in the second run: it took any body) | the base host's own test of a renewed login (`hosts/node/tests/outside/renewal.rs`) and the broker's request (`core-secret`, the renewal) | Google's endpoint also wants a `client_id`, which the broker does not send: the core's, not mail's |
| any other `GET` | 404 with Gmail's error object | | |

## The look-up of a send whose answer nobody heard (`body/send.rs`, `body/mod.rs` `read_look_up`, the wire's `find_sent` and `read_found_sent`)

The send's request carries its look-up: `GET /gmail/v1/users/me/messages?q=rfc822msgid:<Message-ID>&labelIds=SENT&maxResults=1`,
the search the old wire asked (old `channel_identity_provider/gmail/http.rs`, `search_sent`). The Message-ID is drawn
from the act and the revision, so every try of one act asks for the same id. The Gate asks it with the send's login when
a send ends unknown, and hands the answer to the pack's pure reader. Each case is decided as the old reconciliation
decided it (old `channel_identity_provider/gmail/send.rs`, `lookup_sent`: "a timeout after dispatch is unknown, not a
failed send: authoritative lookup or owner decision before another attempt"):

| the service's answer | reading | why |
|---|---|---|
| 2xx, `messages` holds a message whose `id` is a message id | taken: the answer stands as the send's | the mailbox's sent mail holds the Message-ID: the service took the send. The outcome entry reads the service's id of the message and of its thread from it and writes "sent" |
| everything else: 2xx with no `messages`, an empty list, an estimate or a next page with no message, a body that is no object or no JSON, `messages` that is no list, a first entry whose id is empty or is not a message id, a status that is no success (401 included: a look-up does not renew a login) | cannot tell | the Owner is asked, and he says "send again" or "leave it"; nothing is sent again on the pack's reading |

The rule (third run; it replaces the old code's "an empty answer from a search that answered is not sent"): mail's
reading answers "taken" only for a match that names the message with a valid id, and "cannot tell" for everything
else; it never answers "not there". The reason: the Gate sends an unknown send again on "not there", and a search that
does not find a message is no proof that the service did not take it (a search reads an index, and an index can be
behind the mailbox), so two mails would leave where the gate's first promise is exactly one send.

What that costs: every send whose answer is lost and whose look-up does not find it asks the Owner once, also when the
service truly never took it. "Sent" is written only when an answer names the message with a valid id, the send's own
or the look-up's match: a success that names none, or names it with an empty or malformed id, settles as "not
confirmed" with the word `mail.sent_not_proved`. Proved by `a_send_whose_look_up_finds_nothing_is_not_recorded_as_sent`
(on the second run's code: two requests to the send's route and two messages at the far side).

## What stops a send, and what a send was approved with (`body/send.rs`)

A disconnect of the account stops a send that is held (the resumed send is refused `mail.not_connected`) and every
later send; it does not stop a send that was approved and journalled while the account was connected, which leaves at
the next tick. What stops a journalled send is the erase of its words (the envelope is bound to the draft revision's
record, so the Gate's fence refuses the request and its erase sweep drops what the intent kept) and the Owner's
take-back of the kept login (the broker judges every use of a login when the request is about to leave).

The mailbox is checked at every use (third run). A kept login can be rotated under the same handle to a token of
another mailbox, and the pack cannot see a rotation: no row of mail's changes. So no saved anchor is proof for the
login of now: every step of the copy, every search of the service, every open of an attachment and every send reads
the profile first and is refused `mail.wrong_mailbox` when it names another mailbox than the account does; nothing is
copied, found, opened or sent before that check. A send is checked at its call and again when an approved send is
taken up. Two limits, both the core's to close and neither asked of it here: between the moment a send is journalled
and the tick its request leaves at, the pack does not run, so a rotation in that gap is not seen (the broker knows the
version of what it keeps; the pack does not); and the profile read of a send and of an attachment's open is not
counted in the copy's cursor, because those two verbs write no cursor (a step's and a search's are counted).

What an approval covers is named by the caller or frozen in the outgoing row, never read "as found" at a resume: the
outgoing row at the version the send names (another act's write since is refused by the body, `mail.draft_changed`);
the draft's record at the version the send names (the Gate's bound row); the recipients (the frame's, compared by the
Gate); the account's login handle as it was when the revision was drafted (`mail.account_changed`); and the message a
reply answers, which must still be there (`mail.answered_message_gone`).

## What stays after an erase, and why

Everything of a message and of a draft that is content sits in its record (the words, the address headers, the
descriptions of attachments, a draft's recipients), so Memory's erase takes it with no code of the pack (mb-13). Two
rows of `mail.message_state` stay after the erase of a message, on purpose: the one keyed by the id the service names
the message by, and the one keyed by a fingerprint of its RFC Message-ID and words. They hold the erased record's id, a
label and a moment: no word of the message. They are the fence that keeps an erased message erased when the account is
copied again or an archive is imported again (proved in `the_whole_path_in_one_vault_in_order`). The erase of an
account's row closes its key: the address is not connected again (`memory.row_erased`) and an archive for it is refused
(`mail.no_such_account`), so nobody is answered with a record that went with it; handed in for another account, the
archive lands (`an_archive_brings_back_nothing_an_erase_took_and_lands_under_another_account`). The outgoing row stays
after the erase of its draft's record and holds no content (it is written from its account's row, not from the
record, so that it stays and keeps the end of its send; the erase of the account's row takes its outgoing rows and
their parts, and the messages its service alone gave; a disconnect takes nothing, and a message an archive gave, alone
or beside the service, stays, see "The copy's rules"); with
"keep what was sent" on, the send's intent keeps the
message's bytes until the Owner erases the draft's record, which the envelope is bound to (proved in the erase test). A draft's
parts are the one exception to "content sits in its record": they stand in the current revision's row of
`mail.draft_parts`, written in the batch of that revision's record and FROM it, which goes with the erase of the draft's
outgoing row (`erased_with`), of the current revision's record and of any row a part was written from (its lineage)
(`parts::the_erase_of_a_drafts_current_revision_record_takes_its_parts`; need MAIL-PARTS-IN-BATCH, landed 41). What
rests on the caller's word: see "The sources of a part" below.
The Gate keeps a write verb's answer for a repeat of its call (mb-16): every write of mail answers ids, counts and
states, and the one that must answer mail's words (`mail.search.organisation`) is declared "answer not kept".

## Not built, and why (each is a later run's work, none is worked round)

- IMAP and SMTP: need an account-bound session the seams do not carry. NOT PASSED.
- The bytes of an attachment are kept nowhere: large bytes are refused by the core (`stage_blob`), so an attachment is
  its description, and `mail.attachment.read` reads the bytes from the service each time it is opened (the whole
  message is read again and the part cut out). A send carries no file (the parsers render none).
- The thread as an Entity: a body writes a Record and archives it; the thread is the ported key, a field of each message.
- Export: NOT STARTED, and not a body of mail's: the whole-vault export is the core's, and the rules of the old pull
  requests 7760 and 7761 (a member's own mailbox in an Owner's export) need the core's export to read mail's key
  `mail.export.members_mailboxes` (declared, risky, off; nothing reads it) and to know whose a mailbox's place is.
- The search across every mailbox (`mail.search.organisation`) is built as far as a pack carries it: every place the
  caller's OWN scope reaches. A search beyond the caller's scope (an organisation's Owner reading a member's private
  mailbox for compliance) needs a release by the core and is not built.
- The push channel (the host's side) and a copy that goes on the moment its window reopens (mb-14): NOT STARTED.
- That a member cannot change the two risky keys is not shown through the Gate: a change of a vault's Setting is
  signed, and the base host's tests hold the Owner's key alone. The mark is proved on the declaration.
- A copy policy per account, the known need G80 (a Setting at an account): the one fetch job reads `mail.copy.keep`,
  `mail.copy.recent_days`, `mail.copy.skip_labels` and `mail.copy.forget_when_service_deletes` from its own act's
  context for every account, so the four are offered at the vault alone (fifth run). A value at a person's place
  was applied to that person's calls by hand (`mail.fetch`, `mail.message.search`) and NOT by the job, so one
  account was copied by two rules. What is lost until G80: a person can no longer set a value of their own that
  their calls by hand read (the keep rule a `mail.fetch` by hand read, the skipped labels a search read); every
  call copies by the vault's values. They come back per account with G80.
- What the parsers do not carry: files under multipart/mixed in a send, the zipped archive (old
  `mbox_import/takeout.rs`). The HTML alternative of a send is ported in the parsers (`parse::draft_bytes_with_html`)
  and NOT called by the send: a draft holds text alone (no new breadth in the second run).
- A reply to all: `mail.draft.put` has no argument for it, so a reply goes to the sender (`reply_recipients_retained`
  is called with "not to all"; its refusal for a record that kept no lists cannot occur yet).
- Forget asks once for each message (a delete is one-way and the pack's own act of it is held for the Owner's word)
  unless a mode row of the Owner's for `checkin.class.delete_items` says otherwise.
- NOT DONE of the second reading of the pack (third run), each left as it is: the class of
  `mail.search.organisation` (`checkin.class.reversible_work` with a one-way undo: no class of the core fits a read
  that leaves a log row; reported, not bent; the outcome entry names `checkin.class.standing_grant_work` since the
  second core wave, see mb-21); the copy keys per account (the
  line above); the forget's delete, which is an act of its own beside the step's commit (the state row follows the
  record at the next step, as built); the issuer's route, which takes no client id (the broker sends none); the test
  of a forced renewal, whose stand-in service reflects no token in an answer, so it does not prove that an answer is
  scrubbed; the workspace's lockfile, which is the integrator's to own; and the reading's light lines on the stand-in
  service (page tokens, formats, `internalDate` as the fallback of a missing Date, the thread key's scope by account,
  two unused exports of the parsers), except the table's line on a 403, which is corrected above.
- NOT DONE of the second reading of the third run (fourth run): the pace of the profile read of a send and of an open,
  and of the open's read of its message (neither opens a pace; the lead holds that line as open); a rest after the other words a step can be refused with (a refused login, a server's
  error): they are counted now and do not rest, since the lead's word names the two that do (true of a server's error
  since the fifth run gave it the word `mail.service_error`: before, a 500 or a 503 read as an answer that does not
  read, and rested); a search by hand that is
  refused commits nothing, so its requests are still not counted.
- The door of `own_act` through the real Gate (NOT DONE in the sixth run, written in the second core wave,
  `tests/mail/fetch_callers.rs`). Another pack's nested call, DONE: a second pack with a job of its own that holds
  `mail.fetch` calls it; the Gate holds the fetch for the Owner; with his yes it runs with that pack as its actor
  and, by hand at the vault's own place, steps no account, while mail's own job still fetches with no ask. A second
  paired machine, IN PART: the machine is proved by its key, holds the power and its call is HELD for a person, so
  no account is stepped; what it does after a person's yes is not proved, because the ask its hold opens reaches no
  person (a fault of the core, kept as the ignored test
  `the_ask_of_a_paired_machines_held_fetch_reaches_the_owner_and_his_yes_lets_it_run_by_hand`). The second machine
  and the calling pack are helpers of `proofs/proofs-host`.
- NOT DONE of the second reading of the fourth run (fifth run): a machine's call of `mail.fetch` through the real
  Gate (the rule is proved on the value function `own_act`; the test that pairs a second machine and gives it the
  power is written since the second core wave and proves the Gate's hold, see the line above; that its call, once a
  person said yes, steps no account outside its place and writes no copy "forgotten" is still not shown); the
  thread reads, which read every message record of the place at each call (the lead holds that line as open); and
  the reading's other light lines, each left as it is: the open of an attachment scans every account's state rows
  and reads the key's layout by its numbers, the outcome of a send scans every outgoing row, the judgement "this
  profile opens the account's own mailbox" sits beside the read of the profile, one parser test asserts no bound,
  four helpers of the body's frame exist in the other pack too (shared only through the seam), and the outside
  packages under the HTML reader (27 in the lockfile; the lead's choice).
- The re-judging of claims drawn from a copy the service deleted (the old pull request 7672): not mail's. Mail writes
  the fact (`mail.message_state`, `DeletedAtService`) in the commit that learns it and walks no claim.

## Points (`id | kind | weight | one line`)

mb-1 | CONTRACT-GAP | heavy | SETTLED in the second run: the look-up is the pack's own request and reading (see "The look-up of a send"); the host table names no look-up path for mail, and the controlled service answers the search as Gmail does.
mb-2 | CROSS-NOTION | medium | SETTLED in the second run: a pack's role presets join the role table in force; the tests give a member the role and no power by name.
mb-19 | SILENT | medium | "Not there" from the look-up makes the Gate send the same request again. The reading holds when the provider's search sees a sent message at once; an index that is behind would give a second copy with the same Message-ID. Kept as the old code had it; see "The look-up of a send".
mb-21 | TABLE-GAP | medium | The logged search across every mailbox is declared `checkin.class.reversible_work` with the undo "one-way": no class of Check-in's fits a read that leaves a log row. Not bent to another class; reported to the lead. The outcome entry had the same gap and names `checkin.class.standing_grant_work` since the second core wave (need G2: the class of an entry only the core calls); its undo stays "one-way" (a settlement is written once and no verb takes it back), which the Gate does not judge for an entry that hears an outcome: only a guarded effect keeps an outcome from being told, and the entry reaches none. `mail.account.connect`, `mail.account.disconnect`, `mail.draft.put` and `mail.draft.discard` declare no undo (none restores the state before): an act of theirs that is asked "when unsure" holds on silence; with the shipped mode table a member's draft goes with no ask.
mb-22 | SILENT | light | A draft made before the account was connected again with another login is refused at its send (`mail.account_changed`) until a new revision is put: the approval covers the login the revision was drafted under.
mb-23 | TYPE-GAP | medium | The pack's rows are written positionally (`Draft::of`, read with `Row::read`): a field added to one is always written. With `skip_serializing_if` on an empty field the row no longer read back (tried with the cursor's two new fields: 11 tests failed). A row of the pack that must grow in a vault that already holds it needs the core's form with a version, which a pack's `Draft::of` does not use.
mb-24 | SILENT | light | A rest the service set is told apart from the copy's own spent window by the cursor's word (`refused_with` is `mail.rate_limited` during such a rest); `mail.account.list` shows that word until the rest is over.
mb-20 | SILENT | light | An archive's message past the size bound is counted in the import's answer (`too_large`) and not landed; nothing else tells a person. The bound is the entry `message` of the Setting `mail.import.bounds`, which is not set by default.
mb-3 | DOCS-DIFFER | medium | `BoundEnvelope::account` is documented as "the id of the kept login" and is compared with the ACCOUNT of the request's `LoginUse`. Built: the account's id.
mb-4 | CONTRACT-GAP | medium | The pack's own tables are not narrowed by the reader's scope (a plain table gets nothing from Memory). The body cuts every read by an id and every listing to the call's place, and answers a row out of reach exactly as one that is not there. The outcome entry and the job read all rows of the pack.
mb-5 | TYPE-GAP | medium | A record's origin may not hold its content (`memory.id_from_content`), so a message cannot be deduplicated by Memory's own id: the dedupe by RFC Message-ID and words is a row of the pack's own (`mail.message_state`, keyed by a fingerprint), which an erase does not reach. It is kept as the fence; see "What stays after an erase".
mb-6 | SILENT | medium | The outcome entry finds its outgoing row by scanning `mail.outgoing` for the request's key: one scan per send's outcome. A second row keyed by the request would make it one read.
mb-7 | SILENT | light | The reads (`mail.thread.list`, `mail.thread.read`) read every message record inside the call's place and group in memory; `mail.attachment.read` finds the service's id of a message by a scan of `mail.message_state`.
mb-8 | CONTRACT-GAP | light | A body cannot end a receipt in a word of its own, so the pack declares no receipt words; "sent", "failed" and "not confirmed" are the outgoing row's state.
mb-9 | ORDER | light | `pack-mail` names one outside crate beside `serde` and `postcard`: `serde_json`, already in the workspace, for the Gmail wire's JSON.
mb-10 | CONTRACT-GAP | light | A draft is written with the writer class "agent" and the label "generated": the context does not say whether the actor is a human (the notes pack's notes-13).
mb-11 | SILENT | light | An account whose step the service refuses (a login refused, an answer that does not read) lands nothing; its cursor keeps the word, `mail.account.list` shows it, and the job goes on with the other accounts. Nothing notifies a person: the word is there when they look.
mb-12 | TABLE-GAP | medium | SETTLED in the second run: the default of `mail.pace.request_units` is the provider's table as the old pull request 7973 counts it (profile 1, list 5, a whole message 60, history 2, a message's labels alone 5); one table for the declaration and the pace.
mb-13 | CONTRACT-GAP | medium | `KindDecl::erased_with` is read by nothing in the core: a row of a pack's own table keyed under an erased record stays (tried with an attachment row). Built: content lives in records, the pack's table rows hold ids, states and moments.
mb-14 | CONTRACT-GAP | light | A pack cannot ask for an earlier firing of its job: a copy whose minute is spent goes on at the next cadence (300 s by default), not when its window reopens. The moment is in the cursor (`rests_until`).
mb-16 | CROSS-NOTION | medium | The Gate keeps a write verb's answer with its bytes (`gate.call`), and the erase of a record does not reach a kept answer that quotes it (measured with the search across every mailbox before it was declared "answer not kept"). Built: no write of mail answers with words.
mb-18 | SILENT | light | The fetch job, the search of the service and a send check that the login opens the mailbox the account names: the job and the search at their first step, a send by one read of the profile when no step has checked the account yet. The old send also proved the From address as a send-as alias of the mailbox; that is not carried.
mb-17 | SILENT | light | A held act keeps its input until it is decided (measured: while a member's send waits for the Owner, the Gate's row of the held act holds the frame's recipients; after the confirm no row does).
mb-25 | CONTRACT-GAP | heavy | No move of Memory's takes a source off a record: a message that an archive gives after the service did gets a new record in the old one's place, and the erase of that message alone does not reach what was written from the old one before the import (need MAIL-SOURCE-OFF; "The copy's rules" says what follows the new record and what does not).
mb-26 | CONTRACT-GAP | heavy | The Gate checks each step of a delete against every step of its batch, for each step again (need MAIL-DELETE-STEPS). An import that replaces n records of s index entries each compares about n²·s³/2 steps while it holds the Gate: 14 million for one mail of 300 entries, 1.4 thousand million for ten, 135 thousand million for a hundred (read from the code, not measured). Until that check changes a host hands in an archive of mail the service gave a few messages a stretch. No host in the tree calls `mail.archive.import` yet.
mb-15 | SILENT | light | SETTLED in the second run: the tests through the Gate and the base host are one binary (`tests/mail/main.rs` names the harness and the three test files as modules).

## Where a meter would hang (not built)

`body/fetch.rs` `Landing::from_service` (requests and bytes per account and step), `Pace::take` (steps ended by the pace),
`body/send.rs` `outcome` (outcomes by kind).

## The parsers (`src/parse/`): the rules of the old mail code they do not hold, and whose each is

- Files in a send (old `crates/oneiron/src/mail_pack/reply_mime.rs`, files under `multipart/mixed`, FIX row 17645): not rendered. The core hands a verb's body no large bytes yet; the renderer takes them when it does.
- The hygiene headers of a dispatch and the content reference an approval names (old `reply_mime.rs`): the spine's, through the core's fingerprint over the frozen fields. The renderer writes neither.
- The thread key's namespace: `thread_key` writes `service:<id>` where the old engine wrote `provider:<id>`. Keys of old bytes are a matter for the reader of old bytes, not for this function.
- The zipped archive an mbox export comes in (old `mbox_import/takeout.rs`): not read. `MboxReader` and `mbox_messages` read the mbox stream inside it.
- An empty service id for a message: `thread_key` cannot refuse (it answers a key); the wire refuses an empty id before it asks for a key, as the old Gmail wire did.
- A ceiling above `ParseBounds`: the depth, part and field bounds are the values handed in; nothing in the parser caps a Setting that raises them.
- The case of a local part: `addr_spec` writes both sides of an address in ASCII lower case, as the old validator did (old `channel_identity_provider/shared_validate.rs`, `split_email_address`). Two mailboxes that differ only in the case of the local part are one address to the pack. The change, if it is wanted, is one expression in `addr_spec`.
- The purposes `mail.message_id` and `mail.body_boundary` (`parse::MESSAGE_ID`, `parse::BODY_BOUNDARY`) are in the pack's list of purposes (`purposes::ALL` in `src/lib.rs`).

## The parts of a draft (CAL-MAIL-PART)

A draft can carry parts beside its text: ONE calendar part (method REQUEST, CANCEL or REPLY, and the calendar text's
bytes) and attachments (a file name, a media type, bytes). `calendar`, `booking` and `e-sign` build on it.

- **Where they stand: a verb of their own, a row of the revision.** `mail.draft.put_parts` (form
  `mail.form.draft_parts`, answer `mail.form.draft_output`) names a draft by its `outgoing` id and the revision the
  caller read, and makes the NEXT revision with the same words and exactly the parts handed in; it takes a Drafted or
  a Failed draft and refuses a Discarded one `mail.wrong_state` (a put of words takes a set-aside draft up again,
  never a put of parts). Each revision's parts stand in a row of the table `mail.draft_parts` at the key of the
  outgoing message's id followed by the id of the revision's record, written in the batch that writes that record
  (`put_table_row_in_batch`) FROM that record and from the rows its own parts name, no others. The batch deletes the
  earlier revision's row, so the parts stand ONCE whatever the count of revisions, and a key an erase shut is never
  asked for again: the next revision's parts land at a new key. None handed in: the draft's parts are taken away and
  no row is written. Each revision's record names its row by its hash (field `parts`, hex; a revision with no part
  has no such field, so its record holds the bytes of before). `mail.draft.read_parts` answers the
  parts of the current revision, each with its sources. `DraftArgs` did NOT take a field at its end: six tests of the
  pack build it with a full struct literal, and the arguments are positional (postcard).
- **A put carries the parts forward.** `mail.draft.put` of an existing draft moves the current revision's parts to
  the new revision's row (same hash, written from the new record and the parts' sources) and deletes the earlier
  row in the same batch: no copy stands
  (`parts::a_put_of_new_words_after_the_parts_sends_the_new_words_with_the_parts`). Parts an erase took are not
  carried: after the erase of a part's source a put of words makes a revision with no part, and the draft then takes
  parts again (`parts::after_the_erase_of_a_parts_source_the_draft_takes_parts_again`). The erase of a REPLACED
  file's source takes the revisions that held it and leaves the current parts and their send
  (`parts::the_erase_of_a_replaced_files_source_leaves_the_current_parts_and_their_send`).
- **The sources of a part.** `CalendarPart` and `AttachedFile` carry `written_from: Vec<RowKey>`: the rows the
  caller made the bytes from (an empty list for bytes from nowhere in the vault; at most 64 rows for all parts,
  `mail.parts_too_large`). The parts' row is written from them, so the erase of a source takes the
  row. Each revision that names the parts is written from the same rows (by `put_parts`, and by a put that carries
  them forward), so the erase of a source also takes that revision, the row the send's envelope is bound to, as the
  old send path ended a draft whose source was erased: the send is refused at the call
  (`parts::the_erase_of_the_row_a_file_was_written_from_stops_the_send`) and a send already journalled does not
  leave (`parts::the_erase_of_a_files_source_after_the_journal_stops_the_send`, which failed, 1 request with the
  file, while only the parts' row was written from them). It never leaves WITH the file. THE FORM IS NOT LANDED: it
  may change.
  WHAT THIS RULE RESTS ON: `written_from` is the CALLER'S word. The pack does not check it against the bytes: a
  caller who holds `mail.attachment.read` and `mail.draft.put_parts` (the drafting preset holds both) can read a
  message's attachment and put its bytes back with `written_from: []`, and that copy outlives the message's erase:
  it stays in the parts' row and the draft still sends it. An erase reaches a part only when the caller named its
  source. A file as an exact version of an artifact is NOT DONE (below).
- **What an approval covers, and what it shows.** The send reads the parts' row and refuses `mail.draft_changed`
  when it is gone or hashes otherwise than the revision names; a put of parts after an approval is a new revision,
  and the approved send does not leave (`parts::a_part_changed_after_the_approval_stops_the_send`). The bound
  envelope's `attachments` names each part by its hash and length (`AttachmentEvidence`: the core's form takes no
  name and no media type), and `mail.draft.read` answers, at the END of `DraftView`, the calendar method and each
  file's name, media type and size (`calendar_method`, `files`): what an approval surface shows. The erase of the
  draft's outgoing row takes the parts' row (`erased_with`), so no table holds the bytes after three revisions and
  the erase (`parts::a_drafts_parts_stand_once_through_its_revisions_and_its_erase_takes_them`).
- **On the wire.** The calendar part is the last alternative of `multipart/alternative` (text, HTML where one is
  sent, then `text/calendar; method=...; charset=UTF-8`), its bytes as handed in: base64 carries them unchanged and
  gives the wire its line ends. Files follow the body under `multipart/mixed`, each with `Content-Type: <type>;
  name="..."` and `Content-Disposition: attachment; filename="..."`. A name that is not plain ASCII, holds a quote or
  an encoded word's mark stands as RFC 2231's extended parameter (`filename*=UTF-8''...`, percent-encoded) beside a
  plain ASCII `filename=` (each other character written `_`), never as encoded words in quotes. The pack's reader
  takes a name from the extended form as it decodes (no encoded words in it, RFC 2047 5), and decodes encoded words in
  a plain one only, so every name reads back as itself. A draft with
  no part renders to the bytes recorded from the renderer at df54e13a
  (`parse::send::tests::a_draft_with_no_part_renders_the_bytes_recorded_before_parts`).
- **The ceilings: constants in code** (`parse::PartBounds::DEFAULT`), each refusing with its own word before a row
  is written: 8 attachments (`mail.too_many_attachments`), 1,048,576 bytes a part (`mail.part_too_large`), 2,097,152
  bytes all parts (`mail.parts_too_large`), 255 bytes a file name (`mail.bad_file_name`: also empty, a control
  character, a mark, embedding, override or isolate of direction, only dots and spaces, `/` or `\`), 255 bytes a
  media type (`mail.bad_media_type`: also anything but two RFC 6838 names around one `/`, or `multipart` or `message`), and `mail.bad_calendar_text` (empty, or not UTF-8). NONE is the old engine's number and
  none is a key: the old send path (`crates/oneiron/src/mail_pack/reply_attachments.rs`) held files in a custody of
  large bytes and bounded the whole message by its rail (35 MiB for Gmail's raw message, 4,000,000 bytes for Graph),
  constants there too, never a policy. Here the bytes travel INLINE, in the record and in the one send request, so
  the ceilings are small on purpose; they rise when the send goes through the core's large-bytes row.
- **A read of a received message** answers what it answered: a `text/calendar` part with no file name is neither
  its text nor an attachment. The reader gained `MimeMessage::calendar` (the method and the bytes of the first
  calendar part), which the tests of the far side use and a calendar pack can use on an invitation that arrives.
- **Proved at the door.** Two files of exactly the most one part holds (together the most one draft holds) are
  drafted, sent and arrive whole through the base host, and one byte more or a third file is refused
  (`parts::files_at_the_ceilings_are_sent_whole_and_one_byte_more_is_refused_at_the_door`); the other rules in
  `parts::a_part_past_a_ceiling_or_a_rule_is_refused_by_its_word_before_a_row_is_written`. The bytes of a
  `mail.draft.put` of before read as before (`parts::the_recorded_bytes_of_a_draft_put_still_read_as_the_same_draft`).
- **NOT done.** NOT DONE: the old rule that every To and Cc recipient is cleared for each file (the old
  `disclosure_refusal_in`, `crates/oneiron/src/mail_pack/reply_attachments.rs`): no recipient is judged against a
  file. NOT DONE: a file as an exact version of an artifact through the core's large-bytes row (the old "never inline
  bytes"): the bytes travel inline, in the parts' row and the one request. Why: the pack keeps no row of a received
  attachment (`mail.attachment.read` asks the service each time), so there is no version a part could name; the tie
  that does not rest on the caller's word needs a part handed as a reference (a message and its part, read by the
  pack itself and written from that message) or a received attachment kept as large bytes bound to its message's
  record. Both change `AttachedFile` and the send path; this run was ordered to build no check for it. Until then the
  sources rule rests on the caller's word (above). No key for a ceiling. No HTML alternative
  on the send path (as before). An earlier revision's record keeps its words after a later one (as before parts); it
  holds no part's bytes. IMAP and SMTP stay not carried.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A send leaves only under the exact outgoing-row version the approver named. Guard: `tests/mail/main.rs::gate_g2::a_send_naming_an_earlier_outgoing_version_than_the_approved_one_is_refused`. Break: in `src/body/send.rs`, `send`, `if stored.version() != args.version {` becomes `if false && stored.version() != args.version {`.
- **read/write beyond grant**: A send or copy uses the kept login only when the mailbox it opens is the mailbox the account names. Guard: `tests/mail/main.rs::real_vault::a_login_rotated_to_another_mailbox_between_two_steps_copies_nothing_more`. Break: in `src/body/fetch.rs`, `own_mailbox`, `false => Err(Refusal::new(words::WRONG_MAILBOX, "the kept login opens another mailbox than the one this account names")),` becomes `false => Ok(profile),`.
- **read/write beyond grant**: A draft leaves only under the kept login it was drafted under. Guard: `tests/mail/main.rs::real_vault::a_send_after_the_account_login_changed_is_refused_account_changed`. Break: in `src/body/send.rs`, `send`, `if account.login != row.login {` becomes `if false && account.login != row.login {`.
- **read/write beyond grant**: A message that has left is not sent again; exactly one send reaches the provider for one outgoing message. Guard: `tests/mail/main.rs::gate_g2::a_message_that_has_left_is_not_sent_again`. Break: in `src/body/send.rs`, `send`, `if row.state != OutgoingState::Drafted {` becomes `if row.state != OutgoingState::Drafted && row.state != OutgoingState::Sent {`.
- **read/write beyond grant**: A reply whose answered message is gone is refused and nothing leaves. Guard: `tests/mail/main.rs::real_vault::a_reply_sent_after_the_message_it_answers_is_gone_is_refused_and_nothing_leaves`. Break: in `src/body/send.rs`, `send`, `.map(|record| answered_message(view, core, record).ok_or_else(gone)) .transpose()?;` becomes `.and_then(|record| answered_message(view, core, record)); let _ = &gone;`.
- **sole-copy data lost**: A send success naming no message settles as not confirmed, never as sent. Guard: `tests/mail/main.rs::real_vault::a_send_answered_with_a_success_that_names_no_message_settles_as_not_confirmed`. Break: in `src/body/send.rs`, `outcome`, `None => (row.state, row.failed_with) = (OutgoingState::NotConfirmed, Some(words::SENT_NOT_PROVED)),` becomes `None => (row.state, row.failed_with) = (OutgoingState::Sent, Some(words::SENT_NOT_PROVED)),`.
