# pack-e-sign: notes of the first build

`cargo check -p pack-e-sign` after a one-line edit: 0.50 to 0.88 s (six runs: 0.50, 0.60, 0.59, 0.61, 0.60, 0.88).
`cargo test -p pack-e-sign`: 2.3 to 4.2 s (61 tests: 41 in the library, 20 through the base host). Lines of
Rust: 6,560, of which 4,423 are code and 2,137 tests. Measured with `tools/crate_seconds.sh pack-e-sign` on the
builders' machine while other builds ran (load 9 to 41).

The pure parts were ported before this build (`PORTED.md` lists each module and the old lines it stands for). This
build added the declaration, the forms, the body and the tests through the base host: 1,443 lines of code
(`lib.rs`, `declaration.rs`, `forms.rs`, `seal_port.rs`, `body.rs`) and 930 lines of tests.

## What is built

A request is its chain of events: one row an event, written once (its key is expected absent), each naming the
hash of the row before; the state is folded from the chain at every act (`request_fold`). The request's own row
holds ids, states, the count of events and the hash of the last one, so a changed or missing last row shows too.
A person of the vault whom a recipient names signs through the ported ceremony. The last answer, or a decline,
owes the seal: work of the pack's own that calls the port `esign.seal`, then one commit with the sealed copies,
the event and the status. One deadline a request is armed for the first window to end.

- `// CHOICE[SIGN-1]` the request is rows of the pack's own tables and no entity. NOT built as the brief words it:
  the state is not yet a claim on the artifact (the pack `artifacts` has published no names); the status is a
  field of the request's row.
- `// CHOICE[SIGN-2]` the events are the one record of who did what; no second audit table. The event is a row of
  the pack's own table that goes with its request, not a Record of Memory's (need G157 can wait). The receipt of
  a write ends in the word of the last event the act wrote (`esign.sent`, `esign.signed`, `esign.completed` ...:
  fourteen declared receipt words), so the core's receipts say who did what.
- `// CHOICE[SIGN-3]` a notice goes by the send verb of the pack that owns the address. No notice leaves yet.
- `// CHOICE[SIGN-4]` with no filler a request stays "signed and waiting for a seal": the seal work is tried again
  at the pace of `esign.seal.retry_ms`.
- `// CHOICE[SIGN-5]` no sweep looks for missed seals.
- `// CHOICE[SIGN-6]` an agent's sign act with the dial closed is refused `esign.needs_a_human`; the ask to a human
  is the Gate's own hold of an agent's write.
- `// CHOICE[SIGN-9]` `esign.reseal` is in no role preset and asks nobody further.
- `// CHOICE[SIGN-draw]` the fields, their values, the signature images and the evidence lines are handed to the
  port; the pack draws nothing and decodes no PDF. The page tree of the template writer is kept twice (here, in
  `html_template`, and in the organ behind the port): left as it is.

## The gate, sentence by sentence (the brief, section 6)

| # | State | Test, or what is missing |
| --- | --- | --- |
| 1 | NOT PASSED: ESIGN-LINK (the brief's NEW, trial CR-signing-1), G16 | Proved: a member's `esign.send` is held as an outbound send until the Owner admits it, nothing is written before, then the version is fixed (each item's hash in the request's row) and "sent" is written: `esign_send_by_a_member_is_held_as_an_outbound_send_until_admitted_then_the_version_is_fixed_and_sent_is_written`. Missing: the `esign.link` row (a pack has no random bytes) and the notice through `mail.message.send` (not started). |
| 2 | NOT PASSED: G16, G8 | No caller from outside. For a person of the vault, `esign.sign`: "viewed" once and only on a real action, "signed" names the recipient, an answered recipient gets the same answer again (the chains in the tests below). |
| 3 | PASSED | `the_seal_through_the_port_the_sealed_version_completed_and_the_newer_status_are_one_commit_with_no_ask`, `with_a_filler_that_fails_the_request_stays_signed_and_waiting_for_a_seal_and_the_work_is_tried_again`, `with_no_filler_it_is_not_completed_and_esign_verify_ends_in_esign_no_sealer_here`; also `a_decline_owes_the_seal_and_rejected_is_written_only_with_a_sealed_copy_that_verified`. |
| 4 | NOT PASSED as worded: ESIGN-LINK (the second link), and the last clause | Proved: `two_signers_in_order_a_signer_out_of_turn_gets_esign_not_your_turn_and_after_the_window_esign_window_ended`. "Until `esign.extend`" is not built as worded: the old fold carries the ruling "only a pending document whose windows are all still open moves", kept; `esign_extend_before_the_window_ends_moves_it_and_the_signer_signs_after_the_first_end` proves the extend that the ruling allows. |
| 5 | NOT PASSED: G12 (the reminder) | Proved: `after_a_close_a_reopen_and_a_tick_a_request_signed_before_the_close_is_sealed_once`. No reminder is built. |
| 6 | NOT PASSED: G212 (`esign.sign_as`), G110 | Proved: `an_agents_esign_sign_ends_in_an_ask_to_a_human_and_with_the_dial_closed_in_esign_needs_a_human` (the Gate holds the agent's act for a person; after the yes the dial still refuses; the Owner's Setting opens it). `esign.sign_as` is not declared. |
| 7 | NOT PASSED: ESIGN-LINK (links), and the promises | Proved: `esign_void_before_the_last_signature_ends_the_request_and_no_seal_runs`. No link exists to die; the promises of `commitments` are not called yet. |
| 8 | first half PASSED; second half NOT PASSED: G16, G8 | `a_member_with_no_esign_read_at_the_requests_place_sees_no_request_recipient_field_or_event` (in the same place without the power; in another place with it). |
| 9 | NOT PASSED as worded: the artifact, ESIGN-LINK | Proved for the erase of the REQUEST: `erase_the_request_its_events_items_and_sealed_copies_are_gone_in_the_erases_commit_with_the_body_switched_off` (a row in each of the five tables and the large bytes before; no row, no large bytes after). A sealed version is added beside the original and none is written over: sentence 3's first test and `esign_reseal_adds_a_new_sealed_version_beside_the_older_one_and_none_is_written_over`. Missing: the request is not yet written from the artifact's row, so the erase of the artifact does not reach it; `esign.copy.by_code` and the code on a sealed copy (ESIGN-LINK). No effect of the pack reaches money or the owner's access. |

The four every pack owes: installed and used with no step by hand (every test: the core's install, a tick, the
Owner's own `setting.set`); close, reopen and tick with the same result once (sentence 5's test); a second reader
(sentence 8's test); an erase with the body switched off (sentence 9's test).

Other doors proved: `a_signature_image_is_decoded_written_again_and_bound_to_its_recipient_before_it_is_evidence`,
`a_field_on_a_page_its_item_lacks_is_refused_before_anything_is_written` (the old fix 9609),
`a_request_with_only_copies_is_sealed_after_the_send_and_no_signer_is_invented` (the old fix 9607),
`at_the_end_of_its_window_a_request_nobody_signed_is_expired_once_with_no_seal`,
`a_draft_takes_the_vaults_window_and_its_recipients_and_fields_change_until_it_is_sent`,
`a_template_and_its_values_become_the_same_pdf_bytes_every_time_and_unsafe_content_is_refused`.

## Old lines (old paths are in the old repository; `E/` is `crates/oneiron/src/blob_artifact/esign/`)

| New | Lines | Stands for | Old lines |
| --- | --- | --- | --- |
| the modules of `PORTED.md` (forms, fold, chain, links' spelling, ceremony, rules, image decoder, template, promise moves) | 2,980 | see `PORTED.md` | about 3,900 |
| `body.rs`: the rows and the chain | about 150 | `E/ledger.rs` (the rows, `append`, `state_in`; not the claims, not the drafter's admission) | 704 |
| `body.rs`: the doors of the ceremony | about 90 | `E/ceremony.rs` (the rest: `enqueue_seal`, the door around the plan) | about 320 |
| `body.rs`: the seal work, the reseal; `seal_port.rs` | about 150 and 182 | `E/seal.rs`, `E/seal_run.rs`, `E/seal/auto_commit.rs`, `E/reseal.rs`, `E/sealer.rs`, the old store's `sealer.rs`; `E/input_producer.rs` and `E/producer_input.rs` are the organ's now | 479, 119, 305, 96, 79, 170; 104, 324 |
| `body.rs`: the signature image's binding | about 40 | `E/signature_image.rs` (the upload and the binding; its reads by a link are not built) | about 230 of 677 |
| `body.rs`: the expiry, the stamped rules | about 60 | `E/lifecycle.rs` (the expiry sweep, `with_lifecycle`'s caller; not the reminders, not `notify`) | about 150 of 387 |
| `body.rs`: the template behind the draft | about 10 | `E/template.rs` (`render_content`'s caller; not `prepare_content_within`) | about 60 of 125 |
| `declaration.rs`, `forms.rs`, `lib.rs`, the dispatch | 578 and about 40 | `E/door.rs`, `E/door/`, `E/mod.rs`, `E/document_view.rs` (the fifteen verbs a person calls; none of a link's holder) | 627, 898, 134, 80 |

Old rules kept and where: the turn, the link, "viewed", an ended request, then the act (the ported plan); the seal
is owed, never written inline; "completed" and "rejected" only with a sealed copy that verified, whose independent
verify agrees with the sealer field by field (`coherent`, the old seal's rule, with its cases as a test); the
seal's operation names the chain it seals; a sealed copy begins with the frozen bytes; a field on a page its item
lacks is refused before anything is written (FIX 9609); a request with only copies is sealable (FIX 9607); an
agent's act is never "viewed" (FIX 7855); the first recipient past a window expires the request, and an extend
moves only a request whose windows are all still open (the old ruling, kept); who puts a signature image is judged
before a byte is decoded, and the image is bound to its recipient before a field may name it; one reseal at a time.

Changed in the ported modules, in commits of this build: `canonical_reference` reads the core's id form (the 66
hex characters of a stored id), where it read the old 32; `EsignRecipient.natural_person` and
`EsignLifecycleRules.token_cap_seconds` are always written (a verb's input is postcard, which cannot read a form
with a left-out field).

## Outside crates

`image` 0.25 (PNG and JPEG only): the signature image's decoder and PNG writer, called by `esign.signature.put`.
`dom_query` =0.28.0 (the template's HTML tree), `lopdf` =0.44.0 (no default features; it WRITES the template's
PDF) and `encoding_rs` 0.8 (the standard fonts' text encoding): the ported HTML template, called by `esign.draft`
for an item that is a template with its values. The pack decodes no PDF, its own included: the pages of an item
are read behind the port (`esign.seal.inspect`), and with no sealer named they are not read at all.

## What stays after an erase

Nothing of the pack's: no row of its five tables and no large bytes (the test scans every stored row and the
stored large bytes). Every word of a request (the title, names, addresses, reasons, values) stands in its events;
the frozen items, the signature images and the sealed copies are large bytes used by rows under the request; all
go with the request's row. The request's own row holds no content. A write answers ids, counts and states. The
core's own rows keep the request's id. A row that `esign.draft.discard` deleted comes back from a second machine
(the core's known limit: a delete does not travel yet).

## What is NOT done, each with its reason

- The sends (the invitation, a reminder, the notices of completed, rejected, void and expired): NOT STARTED. An
  invitation carries a link, and a pack cannot make one (ESIGN-LINK: the brief's NEW, trial CR-signing-1); a reminder and the notices
  after the seal are later steps under the sender's yes (G12). `esign.send` fixes the version and writes "sent"
  (the request's own event, the old `Sent`); no row of this pack says that a notice was delivered. The effect
  `esign.sent_outside` is declared for the verb's class and reached by no code yet.
- The six verbs of a link's holder, `esign.link`, `esign.copy`, `esign.check`, the Settings `esign.link.end`,
  `esign.session.idle`, `esign.session.end`, `esign.copy.by_code`: G16, G8, ESIGN-LINK. `link_lifetime` is ported and
  called by nothing yet.
- `esign.sign_as`, `esign.principal.set` and the principal a request acts for: G212. The dial
  `esign.agent_may_sign` is one switch for the vault (the request's form has no class of document).
  A READING OF THIS BUILD: `EsignRecipient.principal_ref` (the old "subject or principal the recipient signs
  for") is read as the id of the person of the vault who may act as that recipient through `esign.sign`; a
  recipient that names nobody is acted for by nobody until a link's holder can call.
- `esign.rule.set` and the active rules: the rules that come with the pack are shipped as a declared file by
  their hash, bytes unchanged; `rule_pack` is ported and no verb reads the file yet.
- The promises of `commitments` (`commitments.make` not yet open, `commitments.open` at completion,
  `commitments.release` with no word at a void): not started; an inner act commits by itself, so the opening
  cannot be in the seal's own commit (the known limit LADOPT-N5).
- `artifacts`: no names are published. The frozen bytes of each item come in the input of `esign.draft` and a
  sealed copy is kept on the pack's own row; every such place is marked `// NAMES[artifacts]`.
- A PDF that comes from outside is not decoded by this pack, under any verb: it is kept and handed on as bytes.
  The old template's `prepare_content_within` (it laid the fields out on the pages) waits for a PDF leaf with a
  bound on each decoded stream and for the drawing leaf; the page check behind the port stands in its place.
- The job `esign.remind`, `esign.notices`, the code printed on a sealed copy, `esign.renew`.
- Two machines: not proved. Two machines that append to one request apart write the same sequence twice, and the
  chain then no longer checks.
- `esign.expire` is declared `Undo::Unstated`; an expiry is in fact not taken back by any verb. Declared one-way,
  every firing waits for the Owner's yes. The lead decides.
- Undos that differ from the brief's table, each for the truth of it: `esign.extend` names none (a window moves
  only later, so no extend takes one back); `esign.draft.discard` names none (a new draft is another request).
- `esign.list` reads every request's row of the vault and cuts to the call's place: no page yet.
- A request's rows carry no band of their own: a request about a file kept at a narrower level is read by every
  holder of `esign.read` at its place, until the request is written from the artifact's row.

## The names others lean on

The port `esign.seal`, filled by ONE pack a call; the Setting `esign.sealer` (a Text at the vault) names it.
Operations, all inside the vault: `esign.seal.inspect` (`InspectRequest` to `Inspected`), `esign.seal.clean`
(`CleanRequest` to `Cleaned`), `esign.seal.seal` (`SealRequest` to `SealAnswer`), `esign.seal.verify`
(`VerifyRequest` to `VerifyAnswer`), `esign.seal.renew` (`RenewRequest` to `SealAnswer`). The forms are in
`src/seal_port.rs`, field by field, postcard. This build calls `inspect` (from `esign.draft`,
`esign.fields.place`, `esign.send`), `seal` and `verify` (from the seal work, which is a try and cannot wait:
an entry that asks is tried again and never waited on) and `verify` (from `esign.verify`). `clean` and `renew`
are declared for the filler and called by nothing yet.

One request and one answer of `esign.seal.seal`, as bytes (`src/tests.rs` pins them):
- request (operation the stored id of 33 bytes `01`, level `BaselineT`, original `%PDF`, one text field `f` on
  page 1 at 10, 20, 30, 5 percent with `max_bytes` 64 and the value `Ann`, one evidence line `0 100 drafted`, a
  chain head of 32 bytes `07`):
  `2101010101010101010101010101010101010101010101010101010101010101010101042550444601016601000000000000244000000000000034400000000000003e40000000000000144005400003416e6e010d302031303020647261667465640707070707070707070707070707070707070707070707070707070707070707`
- answer (`Sealed`: bytes `%PDF+`, asked `BaselineT`, reached `BaselineB`, one shortfall for a missing
  timestamp, the sealer's own report passed at `BaselineB` with no reasons and an empty report):
  `0005255044462b0100010100000000010001000000`

The test filler (`tests/esign/stand_sealer.rs`) answers as a seal organ does and is shaped on the old port's
answers (`EsignSealed` with the sealer's own verification, `EsignSealerError::Unavailable`): a sealed copy is the
frozen bytes with the seal appended; `verify` passes a copy that carries its mark; `inspect` counts pages. Its
third mode answers as the first real filler's names page says that pack answers while no organ runs (`seal` and
`verify`: `Unable::Retryable` with the code `seal.organ_not_here`; `inspect`: refused with the filler's own word):
`against_a_filler_whose_organ_does_not_run_a_draft_with_fields_is_refused_by_the_fillers_word_and_a_seal_waits`.
So, with that filler named in `esign.sealer` and no organ: a draft, a placement and a send WITH FIELDS are refused
with the filler's word, and a request with no field waits for its seal; with `esign.sealer` empty no page is read.

NO KIND OF THIS PACK IS TOLD TO A PACK THAT HEARS YET: the kinds are plain tables with no reader rule (a hearer is
told only a plain table read by anyone in the place); another pack reads a request through `esign.read`. The two
rows another pack would lean on (no word of content in the first): `esign.request` (key: the
request's id; `RequestRow { status, events, head, drafted_by, frozen }`), `esign.sealed` (key: the request's
stored id, `/sealed/`, the item in 4 bytes, `/`, the sealing event's sequence in 8 bytes; `SealedRow { item,
event, hash, len, achieved, rejected }`; the row uses the sealed bytes). The verbs and their forms: `src/lib.rs`
and `src/forms.rs`.
