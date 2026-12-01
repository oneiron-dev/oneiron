# pack-mail: notes of the build (builder m1-mail-1, mail wave, Tue 1 Dec 2026)

Three numbers: `cargo check -p pack-mail` after a warm one-line edit **0.25 s** | `cargo test -p pack-mail` **6.1 s** (three test binaries built and run; the runs alone take 4.9 s) | **5,630** lines of Rust: 2,014 of the pack's own, 1,513 of its tests, 2,103 of the parsers with their tests (`src/parse/`, the second builder's port).
Measured with `JOBS=6 RUNS=5 tools/crate_seconds.sh pack-mail` on the builders' host with other builders building beside it (load 7): the check's median was 0.24 s before the parsers were merged, then 0.26, 0.31, 0.27, 0.30, 0.28 and 0.25 s over the afternoon; the tests took 5.95 to 8.46 s.

No core file changed. `CORE-CHANGE-REQUESTS.md` is empty: no request was filed. Four things the build met in the core are
written below as points (mb-1, mb-2, mb-13, mb-14, mb-16) for the lead to weigh; none stops a sentence of the gate.

## Gate G2, sentence by sentence (`tests/gate_g2.rs`, through the base host against a Gmail-shaped service on loopback)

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
| its check after a one-line edit is near 0.25 seconds | passed (0.25 s at the last measurement; 0.24 to 0.31 over seven on a loaded host) | the first number above |
| IMAP and SMTP | NOT PASSED | not carried: the seams have no account-bound session; `mail.account.connect` refuses another service with `mail.wire_not_carried` (`imap_and_smtp_are_not_carried_and_an_account_of_another_service_is_refused`) |

What the tests do by hand, and what they do not: nothing gives the pack a Grant and nothing lifts a hold (`pack.install`,
one tick). The Owner keeps the login with `secret.put`, lets a second person in and gives her a Grant with the core's own
verbs, and confirms with `checkin.open_asks` and `checkin.answer`.

Two things a reader of the table should know:
- "drafts, confirms": by Check-in's shipped table an Owner's own send goes with no ask, and a member's always asks. So the
  one who drafts and asks for the send in these tests is a member of the mailbox's place, and the Owner confirms. The
  member holds the powers of mail's own preset for a member by `grant.give` (mb-2 below).
- The look-up of a send whose outcome is unknown is declared (`mail.service.send`, `look_up`), is asked in the old
  wire's shape and settles a send whose answer was lost, once (`a_send_whose_answer_is_lost_is_looked_up_and_settles_once`
  in `tests/real_vault.rs`). But the base host asks it by the act's id and reads its answer by status alone; Gmail knows a
  sent message by its Message-ID and answers 200 with no message for one it does not hold (mb-1 below). No sentence of
  the gate needs the look-up.
- "a second reader does not see hidden mail": the second reader is a member of ANOTHER place who holds the powers of
  mail's reads. At the mailbox's place he is refused; at his own his reads run and give him an empty list; a draft and
  the account of the mailbox's place, asked by their ids, are answered exactly as things that are not there.
- "an erase leaves no message content": proved by a scan of every stored row for the message's words, the draft's
  words, the recipient's address and the bytes the send carried, after first asserting where those bytes sat.

What else is proved through the Gate (`tests/real_vault.rs`, 18 tests): the core alone finds and erases a message with
the pack switched off; a replay and a stale anchor; an interrupted step; the pace of a copy; a copy the service deleted,
kept and labelled, or forgotten; the estimate of a copy's time; a refused step shown on its account; the import of an
archive with an escaped From line, resumed; a reply to its sender in
its thread; a lost answer looked up; a refused send; the account's life and the copy policy; two messages with one
Message-ID; an attachment's description; threads and a discarded draft; with "search only", a search of the service
that lands what it finds once; the rest after "too many requests"; forget by Memory's delete after the Owner's word;
the search across every mailbox, off until the Owner opens it and logged; an attachment's bytes read on open and
kept in no row; a send's recipients by role, Bcc included; a login that opens another mailbox than the account's.

## The lines of old code the crate stands for (old paths, lines at fc850abbb26)

| piece | new | old |
|---|---|---|
| the declaration, the names, the forms | `lib.rs` 226, `declaration.rs` 176, `forms.rs` 351 | `crates/oneiron-verb-wire/src/mail_pack/` 1,022; `mail_pack/pack.rs` 57; `mail_pack/mod.rs` 162; `crates/oneiron-mail-pack/` 175; `mail_pack/tables.rs` 162; `mail_pack/state.rs` 379; `mail_pack/setting_keys.rs` 185 |
| the account | `body/account.rs` 57 | `mail_pack/source.rs` 144; `mail_pack/doors.rs` 637 |
| the Gmail wire | `wire/gmail.rs` 262 | `mail_pack/gmail.rs` 880; `channel_identity_provider/gmail/http.rs` 327; the request and look-up of `channel_identity_provider/gmail/send.rs` 1,133 |
| the fetch job, landing, the pace, the provider's delete, the attachment description, the estimate of a copy's time, the search of the service | `body/fetch.rs` 393 | `mail_pack/importer.rs` 783; `mail_pack/landing.rs` 724; `mail_pack/local_sync.rs` 126; `channel_identity_provider/mailbox_cursor.rs` 169; `mail_pack/provider_delete.rs` 310; `crates/oneiron-server/src/mail_host.rs` 86 |
| find, the reads, the search across every mailbox, an attachment on open | `body/read.rs` 118 | `mail_pack/search.rs` 223; `mail_pack/inbox.rs` 184 |
| draft, send, the outcome | `body/send.rs` 177 | `mail_pack/reply.rs` 1,704; `mail_pack/reply_send.rs` 419; `mail_pack/reply_custody.rs` 406; `mail_pack/reply_ask.rs` 202; `outbound_intent_ledger/settlement.rs` 541 |
| the import of an archive | `body/import.rs` 41 | `mail_pack/mbox_import.rs` 649; `crates/oneiron-verb-wire/src/mail_pack/mbox_import.rs` 27 |
| the body's frame and helpers | `body/mod.rs` 205 | (the lifted Vault facade of `mail_pack/pack.rs` and `mail_pack/mod.rs`, counted above) |
| a login that renews itself | none: the broker's and the host's | `mail_pack/credential.rs` 312; `connector_key/setup/google_code.rs` 110 |

The pack's own code, its tests and the parsers apart, is 2,014 lines for about 12,000 lines of old code named above.
Not counted: the parsers (`src/parse/`, the second builder's port of `mail_pack/mime.rs`, `rest.rs`, `reply_mime.rs`,
`reply_recipients.rs`, `mbox.rs` and the thread key), and what is dropped with the one Check-in and the one Grant
(the old folder of the ask before a send, 14,172 lines; `outbound_chokepoint/` 6,031; `outbound_grant/` 2,659).

## The names others lean on

A pack that leans on mail names these and nothing else of it.

- The send verb: `mail.message.send`. Its arguments (`forms::SendArgs`) name the outgoing row's id and the VERSION of that
  row that is approved (`forms::DraftView::version`, from `mail.draft.read`); the recipients are in the frame
  (`ActInput::recipients`), exactly the recipients of the current draft revision.
- The entry that hears a send's outcome (only the core calls it): `mail.message.outcome`.
- The outgoing row: kind `mail.outgoing`, table `mail.outgoing`, keyed by the outgoing id (`RowKey::by_id`), form
  `forms::OutgoingRow`. It holds no content (ids, a state, moments). Its delivery fields: `state` (`Drafted`, `Sending`,
  `Sent`, `Failed`, `NotConfirmed`, `Discarded`), `sent_under` (the act and the number of its request), `message_id`
  (the RFC Message-ID the send carries, drawn from the act's id), `provider_id` and `provider_thread` (what the mail
  service named the sent message), `failed_with` (the word a failed send ended in), `settled_at`.
- The kinds others hear: `mail.message` (a message landed: a record of Memory's, fields `thread`, `subject`,
  `message_id`, `references`, `from`, `reply_to`, `to`, `cc` (the address headers as the message names them, one
  mailbox a line), `date`, `attachments` (one a line: part, name, type, length)), `mail.message_state` (the labelled state of one
  copy, form `forms::MessageStateRow`: `Present`, `DeletedAtService`, `Forgotten`, `ForgetAsked`; this is the fact a re-judging of
  claims starts from, and mail walks no claim), `mail.outgoing` (a send and its settlement), `mail.account`.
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

## The controlled service: which old file each route's shape was read from (`tests/harness/mod.rs`)

| route | answers | read from |
|---|---|---|
| `GET /gmail/v1/users/me/profile` | `emailAddress`, `historyId` | `crates/oneiron/src/mail_pack/gmail.rs` (`profile`, `current_anchor`) |
| `GET /gmail/v1/users/me/messages` with `maxResults`, `q`, `pageToken` | `messages[].id`, `threadId`, `nextPageToken`; Trash and spam left out | the same file (`listed_ids`, `list_page`) |
| `GET /gmail/v1/users/me/messages/<id>?format=raw` | `id`, `threadId`, `labelIds`, `raw` (base64url); 404 when gone | the same file (`raw_address_headers`, `labels_of`, `found_or_gone`) |
| `GET /gmail/v1/users/me/history` with `startHistoryId` | `history[].messagesAdded`, `messagesDeleted`, `historyId`; 404 for an anchor too old | the same file (`history`) |
| `POST /gmail/v1/users/me/messages/send` with `raw`, `threadId` | `id`, `threadId` | `crates/oneiron/src/channel_identity_provider/gmail/http.rs` (`send_message`, `post_send`) |
| `GET /gmail/v1/users/me/messages?q=rfc822msgid:<id>&labelIds=SENT&maxResults=1` | the request is the old one; the ANSWER is the base host's look-up contract (200 taken, 404 not there), not Gmail's | the same file (`search_sent`); mb-1 |
| a refused login | 401 with Gmail's error object | the same file (the 401 branch of `post_send`) |
| `POST /token` at the issuer | `access_token`, `expires_in` | the base host's own test of a renewed login (`hosts/node/tests/outside/renewal.rs`) |

## What stays after an erase, and why

Everything of a message and of a draft that is content sits in its record (the words, the address headers, the
descriptions of attachments, a draft's recipients), so Memory's erase takes it with no code of the pack (mb-13). Two
rows of `mail.message_state` stay after the erase of a message, on purpose: the one keyed by the id the service names
the message by, and the one keyed by a fingerprint of its RFC Message-ID and words. They hold the erased record's id, a
label and a moment: no word of the message. They are the fence that keeps an erased message erased when the account is
copied again or an archive is imported again (proved in `the_whole_path_in_one_vault_in_order`). The outgoing row stays
after the erase of its draft's record and holds no content; with "keep what was sent" on, the send's intent keeps the
message's bytes until the Owner erases the outgoing row, which the envelope is bound to (proved in the erase test).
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
- A copy policy per account: the copy keys are read as the job gets them (the vault's values); a value set at a person
  is not looked up per account.
- What the parsers do not carry (their builder's list): the HTML alternative of a send, files under multipart/mixed in
  a send, the zipped archive (old `mbox_import/takeout.rs`), charsets beyond UTF-8 and the Latin ones.
- Forget asks once for each message (a delete is one-way and the pack's own act of it is held for the Owner's word)
  unless a mode row of the Owner's for `checkin.class.delete_items` says otherwise.
- The re-judging of claims drawn from a copy the service deleted (the old pull request 7672): not mail's. Mail writes
  the fact (`mail.message_state`, `DeletedAtService`) in the commit that learns it and walks no claim.

## Points (`id | kind | weight | one line`)

mb-1 | CONTRACT-GAP | heavy | The base host's look-up asks by the act's id and reads the far side's status alone (200 taken, 404 not there). Gmail knows a sent message by its Message-ID (the pack draws it from the act, but it is not the act's id) and answers a search with 200 and no message when it holds none. So real Gmail would be read as "taken" for a send that never arrived; and the Gate sends again on "not there". The controlled service remembers the id each send went under, which Gmail does not. The wire's reader of Gmail's own answer exists (`wire::gmail::read_found_sent`); the outcome entry uses it for the answer a look-up found.
mb-2 | CROSS-NOTION | medium | A pack's role presets do not join the role table in force: a member is refused `grant.missing_power` for `mail.draft.put` until the Owner gives the powers by `grant.give`. The tests give exactly the preset's powers, with the member role, in one Grant.
mb-3 | DOCS-DIFFER | medium | `BoundEnvelope::account` is documented as "the id of the kept login" and is compared with the ACCOUNT of the request's `LoginUse`. Built: the account's id.
mb-4 | CONTRACT-GAP | medium | The pack's own tables are not narrowed by the reader's scope (a plain table gets nothing from Memory). The body cuts every read by an id and every listing to the call's place, and answers a row out of reach exactly as one that is not there. The outcome entry and the job read all rows of the pack.
mb-5 | TYPE-GAP | medium | A record's origin may not hold its content (`memory.id_from_content`), so a message cannot be deduplicated by Memory's own id: the dedupe by RFC Message-ID and words is a row of the pack's own (`mail.message_state`, keyed by a fingerprint), which an erase does not reach. It is kept as the fence; see "What stays after an erase".
mb-6 | SILENT | medium | The outcome entry finds its outgoing row by scanning `mail.outgoing` for the request's key: one scan per send's outcome. A second row keyed by the request would make it one read.
mb-7 | SILENT | light | The reads (`mail.thread.list`, `mail.thread.read`) read every message record inside the call's place and group in memory; `mail.attachment.read` finds the service's id of a message by a scan of `mail.message_state`.
mb-8 | CONTRACT-GAP | light | A body cannot end a receipt in a word of its own, so the pack declares no receipt words; "sent", "failed" and "not confirmed" are the outgoing row's state.
mb-9 | ORDER | light | `pack-mail` names one outside crate beside `serde` and `postcard`: `serde_json`, already in the workspace, for the Gmail wire's JSON.
mb-10 | CONTRACT-GAP | light | A draft is written with the writer class "agent" and the label "generated": the context does not say whether the actor is a human (the notes pack's notes-13).
mb-11 | SILENT | light | An account whose step the service refuses (a login refused, an answer that does not read) lands nothing; its cursor keeps the word, `mail.account.list` shows it, and the job goes on with the other accounts. Nothing notifies a person: the word is there when they look.
mb-12 | TABLE-GAP | medium | What a request costs of the service's quota is the key `mail.pace.request_units` (profile 1, list 5, message 5, history 2: the provider's table as the builder knew it). The old pull requests count the copy of one message as 80 or 60 units; their code is not in the old tree at the pinned commit, so the defaults are to be checked against it.
mb-13 | CONTRACT-GAP | medium | `KindDecl::erased_with` is read by nothing in the core: a row of a pack's own table keyed under an erased record stays (tried with an attachment row). Built: content lives in records, the pack's table rows hold ids, states and moments.
mb-14 | CONTRACT-GAP | light | A pack cannot ask for an earlier firing of its job: a copy whose minute is spent goes on at the next cadence (300 s by default), not when its window reopens. The moment is in the cursor (`rests_until`).
mb-16 | CROSS-NOTION | medium | The Gate keeps a write verb's answer with its bytes (`gate.call`), and the erase of a record does not reach a kept answer that quotes it (measured with the search across every mailbox before it was declared "answer not kept"). Built: no write of mail answers with words.
mb-18 | SILENT | light | The fetch job, the search of the service and a send check that the login opens the mailbox the account names: the job and the search at their first step, a send by one read of the profile when no step has checked the account yet. The old send also proved the From address as a send-as alias of the mailbox; that is not carried.
mb-17 | SILENT | light | A held act keeps its input until it is decided (measured: while a member's send waits for the Owner, the Gate's row of the held act holds the frame's recipients; after the confirm no row does).
mb-15 | SILENT | light | The two test binaries (`tests/gate_g2.rs`, `tests/real_vault.rs`, named by the brief) each link the Gate and the base host: one binary would take about a second off the 6 s of the tests after an edit.

## Where a meter would hang (not built)

`body/fetch.rs` `Landing::from_service` (requests and bytes per account and step), `Pace::fits` (steps ended by the pace),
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
