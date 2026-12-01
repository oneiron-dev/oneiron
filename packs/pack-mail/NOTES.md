# pack-mail: notes of the build (builder m1-mail-1, mail wave, Tue 1 Dec 2026)

Three numbers: `cargo check -p pack-mail` after a warm one-line edit **0.24 s** | `cargo test -p pack-mail` **3.36 s** | **3,561** lines of Rust (1,118 of them tests; 743 are the trial's parser behind `src/parse/`, which the port of the old parsers replaces).
Measured with `JOBS=6 tools/crate_seconds.sh pack-mail` on the builders' host, other builders building beside it.

No core file changed. `CORE-CHANGE-REQUESTS.md` is empty: no request was filed.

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
| its check after a one-line edit is near 0.25 seconds | passed (0.24 s) | the first number above |
| IMAP and SMTP | NOT PASSED | not carried: the seams have no account-bound session; `mail.account.connect` refuses another service with `mail.wire_not_carried` |

What the tests do by hand, and what they do not: nothing gives the pack a Grant and nothing lifts a hold (`pack.install`,
one tick). The Owner keeps the login with `secret.put`, lets a second person in and gives her a Grant with the core's own
verbs, and confirms with `checkin.open_asks` and `checkin.answer`.

Two things a reader of the table should know:
- "drafts, confirms": by Check-in's shipped table an Owner's own send goes with no ask, and a member's always asks. So the
  one who drafts and asks for the send in these tests is a member of the mailbox's place, and the Owner confirms. The
  member holds the powers of mail's own preset for a member by `grant.give` (mb-2 below).
- The look-up of a send whose outcome is unknown is declared (`mail.service.send`, `look_up`) and is asked in the old
  wire's shape, but the base host reads its answer by status alone; Gmail answers 200 with no message for one it does not
  hold (mb-1 below). No sentence of the gate needs the look-up.

## The lines of old code the crate stands for (old paths, lines at fc850abbb26)

| piece | new | old |
|---|---|---|
| the declaration, the names, the forms | `lib.rs` 197, `declaration.rs` 154, `forms.rs` 295 | `crates/oneiron-verb-wire/src/mail_pack/` 1,022; `mail_pack/pack.rs` 57; `mail_pack/mod.rs` 162; `crates/oneiron-mail-pack/` 175; `mail_pack/tables.rs` 162; `mail_pack/state.rs` 379; `mail_pack/setting_keys.rs` 185 |
| the account | `body/account.rs` 53 | `mail_pack/source.rs` 144; `mail_pack/doors.rs` 637 |
| the Gmail wire | `wire/gmail.rs` 248 | `mail_pack/gmail.rs` 880; `channel_identity_provider/gmail/http.rs` 327; the request and look-up of `channel_identity_provider/gmail/send.rs` 1,133 |
| the fetch job, landing, the pace, the provider's delete | `body/fetch.rs` 303 | `mail_pack/importer.rs` 783; `mail_pack/landing.rs` 724; `mail_pack/local_sync.rs` 126; `channel_identity_provider/mailbox_cursor.rs` 169; `mail_pack/provider_delete.rs` 310; `crates/oneiron-server/src/mail_host.rs` 86 |
| find and the reads | `body/read.rs` 71 | `mail_pack/search.rs` 223; `mail_pack/inbox.rs` 184 |
| draft, send, the outcome | `body/send.rs` 151 | `mail_pack/reply.rs` 1,704; `mail_pack/reply_send.rs` 419; `mail_pack/reply_custody.rs` 406; `mail_pack/reply_ask.rs` 202; `outbound_intent_ledger/settlement.rs` 541 |
| the import of an archive | `body/import.rs` 50 | `mail_pack/mbox_import.rs` 649; `crates/oneiron-verb-wire/src/mail_pack/mbox_import.rs` 27 |
| the body's frame and helpers | `body/mod.rs` 175 | (the lifted Vault facade of `mail_pack/pack.rs` and `mail_pack/mod.rs`, counted above) |
| a login that renews itself | none: the broker's and the host's | `mail_pack/credential.rs` 312; `connector_key/setup/google_code.rs` 110 |

The pack's own code, tests and the trial's parser apart, is about 1,700 lines for about 12,000 lines of old code named
above. Not counted: the parsers (`src/parse/`, the second builder's port), and what is dropped with the one Check-in and
the one Grant (`outbound_consent/` 14,172, `outbound_chokepoint/` 6,031, `outbound_grant/` 2,659).

## The names others lean on

A pack that leans on mail names these and nothing else of it.

- The send verb: `mail.message.send`. Its arguments (`forms::SendArgs`) name the outgoing row's id and the VERSION of that
  row that is approved; the recipients are in the frame (`ActInput::recipients`), exactly the outgoing row's.
- The entry that hears a send's outcome (only the core calls it): `mail.message.outcome`.
- The outgoing row: kind `mail.outgoing`, table `mail.outgoing`, keyed by the outgoing id (`RowKey::by_id`), form
  `forms::OutgoingRow`. Its delivery fields: `state` (`Drafted`, `Sending`, `Sent`, `Failed`, `NotConfirmed`,
  `Discarded`), `sent_under` (the act and the number of its request), `message_id` (the RFC Message-ID the send carries,
  made from the act's id), `provider_id` and `provider_thread` (what the mail service named the sent message),
  `failed_with` (the word a failed send ended in), `settled_at`.
- The kinds others hear: `mail.message` (a message landed: a record of Memory's, fields `thread`, `subject`,
  `message_id`, `references`, `from`, `reply_to`, `to`, `cc`, `date`), `mail.message_state` (the labelled state of one
  copy, form `forms::MessageStateRow`: `Present`, `DeletedAtService`, `Forgotten`; this is the fact a re-judging of
  claims starts from, and mail walks no claim), `mail.outgoing` (a send and its settlement), `mail.account`.
- The draft: `mail.draft.put` (`forms::DraftArgs`), one record of kind `mail.draft` per revision.
- The account's id: `pack_mail::account_id(service, address)`. The Owner binds the account's kept login to this id, to
  the mail service's host, and to the two verbs that use it: `mail.fetch` and `mail.message.send`.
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

An erase of a message's record takes the record, its index entries, its lineage and its marks (Memory's), and the
`mail.attachment` rows keyed under it. Two rows of `mail.message_state` stay, on purpose: the one keyed by the id the
service names the message by, and the one keyed by a fingerprint of its RFC Message-ID and words. They hold the erased
record's id, a label and a moment: no word of the message. They are the fence that keeps an erased message erased when
the account is copied again or an archive is imported again (proved in `the_whole_path_in_one_vault_in_order`). An erase
of an outgoing row takes the row, and the Gate drops what its intents kept of the request.

## Not built, and why (each is a later run's work, none is worked round)

- IMAP and SMTP: need an account-bound session the seams do not carry. NOT PASSED.
- Attachments: the description rows (`mail.attachment`) are declared and written from what the parser gives; the trial's
  parser gives none, and large bytes are refused by the core (`stage_blob`), so no bytes and no test.
- The thread as an Entity: a body writes a Record and archives it; the thread is the ported key, a field of each message.
- Forget: with `mail.copy.forget_when_service_deletes` on, the copy is archived (the move a body has), not deleted by
  Memory's delete verb.
- Export, the organisation-wide search, a search of the service in its own language, the push channel, the estimate of a
  copy's time: not started. The two risky keys (`mail.export.members_mailboxes`, `mail.search.organisation_wide`) are
  declared with their mark and their strict default, and no verb reads them yet.
- `mail.parse.bounds` is declared (today's 32 and 1,024) and is not handed to the parser: `parse_message` takes no bounds.
- A copy policy per account: the copy keys are read as the job gets them (the vault's values); a value set at a person
  is not looked up per account.
- The zipped archive (old `mbox_import/takeout.rs`): not carried; the host hands a stretch of an mbox.

## Points (`id | kind | weight | one line`)

mb-1 | CONTRACT-GAP | heavy | The base host's look-up reads the far side's status alone (200 taken, 404 not there); Gmail answers a search by Message-ID with 200 and no message when it holds none, so real Gmail cannot answer it. The wire's reader of that answer exists (`wire::gmail::read_found_sent`) and nobody calls it.
mb-2 | CROSS-NOTION | medium | A pack's role presets do not join the role table in force: a member is refused `grant.missing_power` for `mail.draft.put` until the Owner gives the powers by `grant.give`. The tests give exactly the preset's powers, with the member role, in one Grant.
mb-3 | DOCS-DIFFER | medium | `BoundEnvelope::account` is documented as "the id of the kept login" and is compared with the ACCOUNT of the request's `LoginUse`. Built: the account's id.
mb-4 | CONTRACT-GAP | medium | The pack's own tables are not narrowed by the reader's scope (a plain table gets nothing from Memory). The body cuts every read by an id and every listing to the call's place, and answers a row out of reach exactly as one that is not there. The outcome entry and the job read all rows of the pack.
mb-5 | TYPE-GAP | medium | A record's origin may not hold its content (`memory.id_from_content`), so a message cannot be deduplicated by Memory's own id: the dedupe by RFC Message-ID and words is a row of the pack's own (`mail.message_state`, keyed by a fingerprint), which an erase does not reach. It is kept as the fence; see "What stays after an erase".
mb-6 | SILENT | medium | The outcome entry finds its outgoing row by scanning `mail.outgoing` for the request's key: one scan per send's outcome. A second row keyed by the request would make it one read.
mb-7 | SILENT | light | The reads (`mail.thread.list`, `mail.thread.read`) read every message record inside the call's place and group in memory.
mb-8 | CONTRACT-GAP | light | A body cannot end a receipt in a word of its own, so the pack declares no receipt words; "sent", "failed" and "not confirmed" are the outgoing row's state.
mb-9 | ORDER | light | `pack-mail` names one outside crate beside `serde` and `postcard`: `serde_json`, already in the workspace, for the Gmail wire's JSON.
mb-10 | CONTRACT-GAP | light | A draft is written with the writer class "agent" and the label "generated": the context does not say whether the actor is a human (the notes pack's notes-13).
mb-11 | SILENT | light | An account whose step the service refuses (a login refused, an answer that does not read) is named in the job's output with the word, and the job goes on with the other accounts; nothing tells a person yet.
mb-12 | TABLE-GAP | light | The request units a Gmail request costs (`wire::gmail::units`) are constants of the wire beside its requests; the budgets they are counted against are keys.

## Where a meter would hang (not built)

`body/fetch.rs` `Landing::from_service` (requests and bytes per account and step), `Pace::fits` (steps ended by the pace),
`body/send.rs` `outcome` (outcomes by kind).
