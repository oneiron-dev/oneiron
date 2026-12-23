# pack-e-sign: notes after the run that followed the landing

`cargo check -p pack-e-sign` after a one-line edit: 0.59 and 0.60 s (two runs). The pack's tests after such an
edit: build 2.1 s, run 9.2 s; 98 tests, 47 in the library and 51 through the base host. One door is about 9 s of
that run: the item one byte past 256 MiB, sent through the base host and scanned for on the disk before and after
its erase. Lines of Rust: 8,389, of which 4,874 are code and 3,515 tests. Measured on the builders' machine while
other builds ran.

The first build made the declaration, the forms, the body and the tests through the base host. The first mend
run answered a second reading of it (12 heavy lines, 25 medium, 6 light): 719 lines of code added and 254 taken
out, 961 lines of tests added and 162 taken out. The second mend run answered the reading of the first (2 heavy
lines, 3 medium): 127 lines of code added and 39 taken out, 350 lines of tests added and 16 taken out. The run
after the landing (three pieces of an order of four): 129 lines of code added and 24 taken out, 128 lines of
tests added and 1 taken out.

## What is built

A request is its chain of events. AN EVENT IS A RECORD OF MEMORY'S (kind `esign.event`, in Memory's own table,
in no index), written once: it holds names, addresses, field values and evidence, as JSON in the record's field
`event`. The record of the FIRST event is the request's root: the request's id IS that record's id. Every later
event's record is written from the root. So an erase of the request's row takes the root (it stands at the same
key) and with it every later event, with the pack's body switched off.

The place of an event in the chain is a row of the pack's own table `esign.event_ref`, keyed by the request, the
event's sequence AND the event's own hash, and holding the record's id. Two machines that each append at the same
place write two keys: both events stand, and nothing signed is lost to a later stamp. Two events that name the
same event before them are a FORK. A FORK STOPS THE WRITES THAT EXTEND THE CHAIN, NOT THE READS AND NOT THE VOID.
The chain is then the part the branches share and the state is that part's: `esign.read` answers it with every
event past it and the fork's word beside (`RequestShown.fork`), and `esign.item.read`, `esign.sealed.read` and
`esign.verify` answer as they do for one chain. `esign.void` is appended to the shared part and ends the request
on every branch (a void among the branches is applied to the shared part's state at every read). A sign step, an
image, an extend, an expiry and the seal stay refused `esign.chain_forked` (the seal work ends with that word).
NOT BUILT: a verb that settles a fork (the family of the filed need HOME-MACHINE-CLAIM); until then the void and
the Owner's erase are the two ways out.

Before an append: an event earlier than the last one is refused and nothing is written (the old ledger's "event
clock moved backwards"); the chain's ceiling (100,000 events) is met at the append, 64 places before it for an
ordinary event, so a full chain can still be voided, declined, expired or sealed; a read has no ceiling. The
request's row is put over the version the act read. An act that writes no event writes no row and arms nothing.

The pack's own tables hold ids, states, hashes and moments: `esign.request` (the status, the count of events, the
hash of the last one, who drafted, the frozen hashes), `esign.event_ref`, `esign.item`, `esign.sealed`,
`esign.signature_image`.

- `// CHOICE[SIGN-1]` the request is rows of the pack's own tables and no entity. The state is not yet a claim on
  the artifact (the pack `artifacts` has published no names); the status is a field of the request's row.
- `// CHOICE[SIGN-2]` the events are records, the one record of who did what; no second audit table. The receipt
  of a write ends in the word of the last event the act wrote (fifteen declared receipt words).
- `// CHOICE[SIGN-3]` a notice goes by the send verb of the pack that owns the address. No notice leaves yet.
- `// CHOICE[SIGN-4]` with no filler a request stays "signed and waiting for a seal".
- `// CHOICE[SIGN-5]` no sweep looks for missed seals: the work the last answer owed is tried again.
- `// CHOICE[SIGN-6]` an agent's sign act that may not land is refused `esign.needs_a_human`; the ask to a human
  is the Gate's own hold of an agent's write.
- `// CHOICE[SIGN-9]` `esign.reseal` is the Owner's own direct act (the proved actor is an Owner and no other body
  made the call); a Grant that names it gives it to nobody else.
- `// CHOICE[SIGN-draw]` the fields, their values, the signature images and the evidence lines are handed to the
  port; the pack draws nothing and decodes no PDF.

### The ceremony
- EVERY ACT THAT SETS WHAT IS SIGNED IS THE SIGNER'S OWN DIRECT CALL: a saved value, an image
  (`esign.signature.put`), a review, a completion and a decline. A call another body made while it ran is refused
  `esign.not_a_direct_act`, so a pack that holds `esign.sign` and `esign.signature.put` sets nothing in a
  person's name. A load sets nothing and is open to such a call.
- A review is evidence of what was shown. It hands in the hash of every frozen item (as the signer read it with
  `esign.item.read`), the ids of the signer's fields, the version of the rules' text (`esign.rules/1`, the rules
  that come with the pack) and the hash of the signer's own values as `esign.read` gave them (`values_hash`). The
  body holds them against the request after the ceremony's own gates and refuses a mismatch
  (`esign.review_mismatch`): a value saved between the signer's read and the review is not the value shown, and
  nothing is written as reviewed. The event keeps the values themselves, the hashes of the items, the fields and
  the rules' version with the hash of their bytes; the signature's evidence records the version from the review
  that stands. A completion needs such a review by the same signer (the old rule: a person's completion stands
  only on a person's review of the values as they are).
- WHO WROTE AN EVENT: its record is written as a human's only for a person's own direct act with a proved writer.
  A call another body made (the proved actor is still the person), an act with no proved writer, an act of the
  pack's own and of a machine write as an agent.
- The signer of an ordered request may name who is next (the fold's old rule: one who waits).
- ONE RULE FOR EVERY READ: `esign.item.read`, `esign.sealed.read` and `esign.verify` are under the power
  `esign.read` and load the request as its own read does. A caller who is no recipient hears from the sign verbs
  the word and the text of a request that does not stand.
- An automated sign act needs BOTH the Owner's risky dial `esign.agent_may_sign` and the request's own rule for
  that recipient (the recipient's mark `automated`, which the sender sets; closed by default). The old rule asked
  each principal's own policy: that half waits for the rows of a principal (G212).

### The seal
- A sealed answer counts only with both flags (the sealer's own verification and the port's report) and with
  bytes that are a real new revision: the frozen bytes first, unchanged, and more after them.
- A filler's "will not seal" (`Fatal`, `InputInvalid`) is written as the event `seal_failed` with the filler's own
  code. The request then reads "seal failed", does not expire, and the Owner's `esign.reseal` asks again. A
  reseal that failed is no longer pending. A wait the filler names is honoured before the next try.
- `esign.verify` and `esign.sealed.read` ask the route before they say a copy is missing: no filler named, or a
  pack named that does not fill the port here, is `esign.no_sealer_here`. No call tells a body whether a pack
  fills a port, so an empty report is asked of it and only the route's own refusal is read (the need
  ESIGN-ROUTE-ASK).

### The run after the landing (three pieces; a fourth not started)
- NO CEILING ON AN ITEM. The core seals every staged part to the disk at once and bounds no act's staged sum; one
  staging is bounded (64 MiB as shipped, a Setting of the core's). The pack's own 256 MiB ceiling on a frozen item
  is gone. An item or a sealed copy longer than one part (`PART_BYTES`, 64 MiB) is staged part by part and every
  part is bound to its row; the row names the hash of the whole (`hash`, what the request, the review and the seal
  name) and the hash of each part (`parts`, empty where the whole is one part: rows written before are read
  unchanged). `esign.item.read` and `esign.sealed.read` read a stretch across the parts. A vault whose Setting is
  below 64 MiB hears the core's own refusal, which names the Setting. The signature image's decode bounds stay:
  they bound decoding. OPEN: the port's forms carry an item whole (`InspectRequest`, `SealRequest`,
  `VerifyRequest`), and the draft takes it whole in its input: whatever bound the core or a host puts on one
  call's input is met there, not here.
- AN OUTSIDER'S LINK (need ESIGN-LINK, answered by `core.act_random()`). `esign.send`, and an `esign.sign` step
  that opens the next turn, make one link for each acting recipient who names no person of the vault
  (`principal_ref` none), whose turn it is and who has none: the act's next 32 random bytes as 64 lower-case hex
  characters (the old spelling of a link). No caller chooses or foresees them; a run again of the act after a wait
  draws the same. The vault keeps a row of the kind `esign.link`, keyed under the request, the recipient and the
  link's hash: the hash (purpose `esign.link_hash`), the recipient, the moment and the lifetime `link_lifetime`
  gives. No row holds a link. THE LINK ITSELF REACHES NOBODY YET: it is for the notice that leaves, and no notice
  leaves; nothing can prove a link either (G16, G8). `revoked` is written false and no verb sets it yet.
- A VOID OVER A FORK WITH AN ENDED BRANCH IS REFUSED (the old fix 9608 over a fork): when a branch holds a seal
  or an expiry the sender's void ends `esign.request_ended` and writes nothing. Before, the void was appended to
  the part the branches share, where the request still waits, and voided a completed request.
- A BRANCH THAT ENDED THE REQUEST DECIDES ITS STATUS OVER A FORK (READ-OVER-A-SEALED-FORK, mended): the read
  folds that branch whole on the shared part, so `esign.read` and `esign.list` say "completed", "rejected",
  "expired" or "voided" beside both branches, and never "pending" beside a sealed copy. When two branches ended
  it differently a seal wins, then an expiry, then a void (the sealed copy stands; the old fix 9608 voids no
  completed request); between two ends of one kind, the earlier, then the lower hash. Every act that would extend
  such a chain (a sign step, an image, an extend, an expiry) is refused `esign.request_ended`, not the fork's
  word; the seal work ends. Over a single ended request a sign step answers `ended` (or `esign.window_ended` past
  the window) and writes no event: over a fork no event can be appended, so it refuses. The list reads each
  request as the read does (before, it showed the row's status: over a fork, one branch's). A verb that settles a
  fork is not built.

### The draft and the send
- A draft takes BYTES and names no item: the request's items are the hash and the length of the bytes handed in,
  and the review, the signature and the sealed copy are bound to that hash. The bytes must begin as a PDF does.
  LOST until `artifacts` publishes names: the readers of the source file (a request is read by every holder of
  `esign.read` at its place, whatever the file's own level) and its erase (an erase of the file does not reach
  the request). Every such place is marked `// NAMES[artifacts]`.
- `esign.send` fixes the version; its event is "frozen" (receipt `esign.frozen`). No notice leaves by it, and no
  recipient is marked "sent": a delivery state moves only with the outcome of a send that names the recipient.
  The effect `esign.sent_outside` is declared for the verb's class and reached by no code yet.
- `esign.draft.discard` is the core's delete of the draft's first record, asked as an act inside it (the caller's
  own by `memory.delete_own`, another person's by `memory.delete`): Memory takes the later events and every row
  keyed under the request and marks them. The request's row stays as a FENCE: the state "discarded", no word.
  THE FENCE WINS over a later row: a request stands only while its first event's record stands in the act's view
  (the read, the list and every write ask it), and the delete's mark travels with Memory. So an edit made on a
  second copy after the first copy's discard, before the two meet, brings nothing back. Proved on two copies of
  the vault, for a stale copy and for such an edit: after two exchanges each holds the request's one row and no
  word and no byte.
- WHETHER A REQUEST WAS SENT IS READ FROM ITS EVENTS, not from its row: a draft sent on one copy and edited on a
  second before they meet is a fork whose later row says "draft". A discard is refused `esign.request_ended`
  when the shared part's state is no draft's or a branch holds "frozen"; the sender ends such a request by a void.
  (Found by the second mend run as a twin of the fence and the fork: before, the discard deleted the sent request
  and its image.) A discard that was cut short, its records gone, still reads the row alone and ends.
- Undo: an edit of a draft's fields or recipients names none; the send and the discard are one-way.
- `esign.window` is not set: a request that names no deadline has no end (`expires_at` is the last moment there is),
  a deadline the caller chose stands at the draft and at an extend, and nothing expires by itself. Once the Owner
  sets it, a deadline the caller chose is cut to the window at the draft and at an extend, and reminder steps past
  the window are trimmed to it and refuse no draft.
- A call that may be held names the rows its request is made from (`ActInput::binds`); see the next part.

### The calls that may be held, and the rows each names
- `esign.send` by a caller the Gate holds (a member given the power by name): the BODY cannot name rows for a
  direct call, so its CALLER names them in `ActInput::binds`: the request's row (`RowKey::by_id("esign.request",
  request)`) and the request's first event's record (`record_key(RecordId(request))`). Every edit of a draft
  writes the request's row, so a draft changed between the ask and the yes is not sent on the older yes
  (`gate.envelope_changed`). A caller that names neither is still held; the yes then covers no row.
- `esign.draft.discard`: its inner `memory.delete_own` or `memory.delete` names the first event's record (what
  it deletes) and the request's row (whose state says this is a draft). Image rows are NOT named and need not
  be: an image is put only on a sent request (the fold's `require_turn`), only a draft is discarded, and the send
  writes the request's row. Proved: a draft sent, and given an image, between the ask and the yes is not deleted
  (`gate.envelope_changed`, then `esign.request_ended`), and the image stands.
- An agent's `esign.sign` (the Gate's own hold of an agent's write) and a member's `esign.reseal` are held with
  no row named: the body judges each again when it runs (the ceremony's gates; the Owner's direct act).
- The port's calls (`inspect`, `seal`, `verify`) pass no bound envelope and have no `ActInput`: they name no row.

## The gate, sentence by sentence (the brief, section 6)

| # | State | Test, or what is missing |
| --- | --- | --- |
| 1 | NOT PASSED: G16; the notice through `mail` is not started. BUILT since the landing: the `esign.link` row holds a hash and no link (`the_send_makes_an_outsiders_link_from_the_acts_random_bytes_and_keeps_its_hash_under_the_request`) | Proved: a member's `esign.send` is held as an outbound send until the Owner admits it, nothing is written before, then the version is fixed and "frozen" is written: `esign_send_by_a_member_is_held_as_an_outbound_send_until_admitted_then_the_version_is_fixed_and_nothing_is_called_sent`; a draft changed between the ask and the yes is not sent: `a_held_send_names_the_requests_rows_and_a_draft_changed_before_the_yes_is_not_sent`. |
| 2 | NOT PASSED: G16, G8 | No caller from outside. For a person of the vault: "viewed" once and only on a real action, "signed" names the recipient (the chains in the tests below). |
| 3 | PART: G72, G32 (no organ seals a PDF yet) | The half the test filler proves, the pack's side of the port: one commit with no ask (the seal's one receipt names the sealed copy, the event and the request's row): `the_seal_through_the_port_the_sealed_version_completed_and_the_newer_status_are_one_commit_with_no_ask`; the SAME filler fails, then seals, counted on its side: `with_a_filler_that_fails_the_request_stays_signed_and_waiting_for_a_seal_and_the_work_is_tried_again`; `with_no_filler_it_is_not_completed_and_esign_verify_ends_in_esign_no_sealer_here`. Against the REAL filler (the pack `seal`): `with_the_real_filler_and_no_organ_a_draft_with_fields_is_refused_by_the_fillers_word_and_a_signed_request_waits_for_its_seal`. The half that waits: a sealed PDF made and verified by an organ. |
| 4 | NOT PASSED as worded: "until `esign.extend`". BUILT since the landing: the second link is made in the commit of the first signature (the last part of the link's door named in row 1) | Proved: `two_signers_in_order_a_signer_out_of_turn_gets_esign_not_your_turn_and_after_the_window_esign_window_ended`. The old ruling stands (the owner's: an extend moves only a pending request whose windows are all still open): `esign_extend_before_the_window_ends_moves_it_and_the_signer_signs_after_the_first_end`. |
| 5 | NOT PASSED: G12 (the reminder) | Proved for the seal, counted at the filler: `after_a_close_a_reopen_and_a_tick_a_request_signed_before_the_close_is_sealed_once`, `a_seal_interrupted_between_the_fillers_answer_and_the_commit_is_made_once_across_a_close_and_a_reopen`. No reminder is built. |
| 6 | NOT PASSED: G212 (`esign.sign_as`), G110 | Proved: `an_agents_esign_sign_ends_in_an_ask_to_a_human_and_with_the_dial_closed_in_esign_needs_a_human` (both halves: the dial and the request's rule). |
| 7 | NOT PASSED: a link's holder has no verb yet (G16), so "every link is dead" has nothing to refuse; and the promises. ADDED: a void over a fork one of whose branches was sealed is refused (`the_senders_void_over_a_fork_one_of_whose_branches_was_sealed_is_refused_esign_request_ended`), and so is one over a fork whose branch expired, where the read and the list say "expired" (`over_a_fork_one_of_whose_branches_expired_the_read_and_list_say_expired_and_sign_and_void_are_refused_esign_request_ended`) | Proved: `esign_void_before_the_last_signature_ends_the_request_and_no_seal_runs` (the filler is asked for nothing). |
| 8 | first half PASSED; second half NOT PASSED: G16, G8 | `a_member_with_no_esign_read_at_the_requests_place_sees_no_request_recipient_field_or_event`, `every_read_of_a_request_is_under_its_read_power_and_a_caller_who_may_not_see_it_hears_the_word_of_one_that_does_not_stand` (the item, the sealed copy and the report without the read power; the sign verbs for a caller who is no recipient). |
| 9 | NOT PASSED as worded: the artifact (the request is not moved onto `artifacts` yet). BUILT since the landing: a link's row goes in the erase (`erase_a_request_sent_to_an_outsider_and_the_links_row_is_gone_with_it`), and no row holds a link | Proved for the erase of the REQUEST, the events' records included: `erase_the_request_its_events_items_and_sealed_copies_are_gone_in_the_erases_commit_with_the_body_switched_off`. A sealed version is added beside the original: `esign_reseal_adds_a_new_sealed_version_beside_the_older_one_and_none_is_written_over`. |

The four every pack owes: installed and used with no step by hand; close, reopen and tick with the same result
once (sentence 5's tests); a second reader (sentence 8's tests); an erase with the body switched off (sentence
9's test). Two copies of the vault:
`with_a_fork_standing_both_events_are_kept_the_reads_answer_the_sender_voids_and_every_other_append_is_refused_esign_chain_forked`,
`a_discarded_draft_does_not_come_back_from_a_second_copy_of_the_vault`,
`a_draft_edited_on_a_second_copy_after_the_first_copys_discard_is_discarded_on_both_when_they_meet`.

Proved beside the gate by the second mend run: `a_pack_that_holds_esign_sign_and_esign_signature_put_saves_no_field_and_puts_no_image_in_a_persons_name`,
`a_value_changed_between_the_signers_load_and_the_review_refuses_the_review_and_nothing_is_recorded_as_reviewed`,
`an_event_another_body_chose_stands_in_memory_as_an_agents_and_a_persons_own_direct_act_as_a_humans`,
`a_held_discard_deletes_nothing_of_a_draft_that_was_sent_and_given_an_image_before_the_yes`,
`a_request_sent_on_one_copy_and_edited_as_a_draft_on_another_is_not_discarded_and_the_sender_voids_it`.

## Bounds the port ADDED (each a ceiling in code that keeps the process alive; none is a policy)

| Bound | Number | Reason |
| --- | --- | --- |
| events of one request's chain, at the append | 100,000 (64 kept free for the events that end it) | a signer may save a field any number of times; a read has no ceiling |
| one staged part of an item or a sealed copy | 64 MiB | the core's bound on one staging as shipped; the whole has no bound of the pack's (an item one byte past the old 256 MiB is frozen whole: `an_item_longer_than_the_old_ceiling_of_256_mib_is_frozen_whole_and_read_across_its_parts`) |
| a signature image as uploaded | 16 MiB | bytes a caller chose are read whole before the decoder |
| the decoder's memory for a signature image | 256 MiB | the one bound on an image's size; no side has a bound of its own |
| a template's HTML | 4 MiB | parsed whole |
| merge values, and one value | 4,096 and 64 KiB | each is searched for in the text |
| the text a merge makes | 16 MiB | a small template can ask for a large text |
| CSS rules of a template | 4,096 | each node is matched against each rule (the old template took any number; 256 was too low) |
| items, recipients, fields, choices, a text | 1,024; 1,024; 16,384; 1,024; 64 KiB | the checks of a draft walk them |

## Old lines (old paths are in the old repository; `E/` is `crates/oneiron/src/blob_artifact/esign/`)

| New | Lines | Stands for | Old lines |
| --- | --- | --- | --- |
| the modules of `PORTED.md` (forms, fold, chain, links' spelling, ceremony, rules, image decoder, template, promise moves) | about 3,050 | see `PORTED.md` | about 3,900 |
| `body.rs`: the rows, the records and the chain | about 230 | `E/ledger.rs` (the rows, `append` with its clock rule, `state_in`, the check of the pinned PDF as far as a body reaches) | 704 |
| `body.rs`: the doors of the ceremony | about 130 | `E/ceremony.rs` (the door around the plan, the review's binding, the next signer), `E/principals.rs` (the dial) | about 320 and 30 |
| `body.rs`: the seal work, the reseal; `seal_port.rs` | about 190 and 182 | `E/seal.rs`, `E/seal_run.rs`, `E/seal/auto_commit.rs` (both flags), `E/reseal.rs`, `E/sealer.rs`, the old store's `sealer.rs` | 479, 119, 305, 96, 79, 170 |
| `body.rs`: the signature image's binding | about 40 | `E/signature_image.rs` (the upload and the binding) | about 230 of 677 |
| `body.rs`: the expiry, the stamped rules, the window | about 80 | `E/lifecycle.rs` (the expiry sweep, `with_lifecycle`'s caller) | about 150 of 387 |
| `body.rs`: the draft, the template behind it, the discard | about 90 | `E/template.rs` (`render_content`'s caller), the old draft's delete | about 60 of 125 |
| `declaration.rs`, `forms.rs`, `lib.rs`, the dispatch | about 640 | `E/door.rs`, `E/door/`, `E/mod.rs`, `E/document_view.rs` (the verbs a person calls; none of a link's holder) | 627, 898, 134, 80 |

Old rules kept and where: the turn, the link, "viewed", an ended request, then the act (the ported plan); an
event never earlier than the one before (checked before the append); the seal is owed, never written inline;
"completed" and "rejected" only with a sealed copy that both reports verified, whose independent report agrees
with the sealer field by field (`coherent`); a sealed copy begins with the frozen bytes; a field on a page its
item lacks is refused before anything is written (FIX 9609); a request with only copies is sealable (FIX 9607);
an agent's act is never "viewed" (FIX 7855); the first recipient past a window expires the request, and an extend
moves only a request whose windows are all still open; who puts a signature image is judged before a byte is
decoded, and the image is bound to its recipient before a field may name it; one reseal at a time; an automated
act is closed by default.

## Outside crates

`image` 0.25 (PNG and JPEG only): the signature image's decoder and PNG writer. `dom_query` =0.28.0, `lopdf`
=0.44.0 (no default features; it WRITES the template's PDF) and `encoding_rs` 0.8: the ported HTML template.
`serde_json` (the workspace's): an event is kept as JSON in a field of its record, as landed packs keep a row in a
record. Only the tests name `core-memory` (Memory's kinds for the declaration's check) and `pack-document-seal`
(one door against the real filler).

## What stays after an erase

Nothing of the pack's: no row of its tables, no record of its kind and no large bytes (the test scans every
stored row and the stored large bytes, and first asserts where the words stand: in `memory.record`, kind
`esign.event`, and nowhere else). A write answers ids, counts and states. The core's own rows keep the request's
id. After `esign.draft.discard` ONE row of the pack stays on each machine on purpose: the request's row as a
fence, with the state "discarded", the id of who drafted and no word, so that a copy of the draft which another
machine still holds is never read or listed again.

## What is NOT done, each with its reason

- The sends (the invitation, a reminder, the notices after the seal), the code on a sealed copy, the verbs of a
  link's holder: G16, G8, G12. A link is made and its hash kept (above); the notice that carries it is not built,
  a fresh link for a reminder is not built, and nothing revokes one.
- The frozen bytes and the sealed copies are NOT moved onto the verbs of `artifacts` (its names stand). What the
  move asks: a draft that names an artifact's row and version in place of bytes; the sealed copy uploaded by
  `artifacts.upload` with `made_from`, a call that may be held and names its rows; the reads through
  `artifacts.read`; the erase of the artifact reaching the request. It changes the draft's published form.
- `esign.sign_as`, `esign.principal.set` and a principal's own policy for an automated act: G212, G110.
  A READING: `EsignRecipient.principal_ref` is read as the id of the person of the vault who may act as that
  recipient through `esign.sign`.
- `esign.rule.set` and the active rules: the rules that come with the pack are shipped as a declared file; a
  review names their version and hash; no verb changes them yet.
- The promises of `commitments`: not started (`promise_moves` is ported and called by nothing yet).
- `artifacts`: no names are published (see "The draft and the send").
- A verb that settles a fork of a chain: the family of the need HOME-MACHINE-CLAIM. A sealed copy's read and the
  report over a fork go through the loader the other reads use; a request both sealed and forked, and one both
  expired and forked, are held by doors on two test machines (event_records.rs).
- `body.rs` is 972 lines, over the bound of 800 (the reading's light line): the seal work and the reads are not
  yet moved into files of their own.
- The expiry fires on the machine where it was armed (the needs CAL-N5 and HOME-MACHINE-CLAIM): a request whose
  arming machine is off is not expired by another. A failed firing is tried again.
- The day of a date field is computed here (`day_text`, held to a slow reference by a property test): the core's
  own civil date is not handed to a pack (the need ESIGN-CIVIL-DATE).
- What the host saw of a signer (an address, a browser) is in no event: a body is told neither (with G16).
- The fields are not laid out against the real page geometry before they are frozen: the page count behind the
  port stands in its place (a PDF reader is the organ's: G72, G32).
- `esign.list` reads every request's row of the vault and cuts to the call's place: no page yet.
- A sign verb called by a person who holds its power only by a Grant that names it is held by the Gate before the
  body runs; where the body answers a caller who is no recipient, it is one word and one text.

## The names others lean on

The forms of the port `esign.seal` and the names of the kinds are written once, in the crate `forms-e-sign`; this pack is
their publisher (`seal_port`, `request_forms`, `kinds`). A field or a case is added THERE, at the end; the bytes from
before stay in its `kept_bytes.tsv`.

CHANGED by the second mend run (the port is not touched): `ReviewShown` gained a LAST field `values_sha256: [u8; 32]`
(`pack_e_sign::values_hash` of the signer's own values by field id; purpose `esign.review_values`);
`RequestShown` gained a LAST field `fork: Option<ForkShown>`, `ForkShown { word: String, events: Vec<EsignEventRow> }`;
`esign.sign` with `SaveField` and `esign.signature.put` are refused `esign.not_a_direct_act` for a call another body
made. The declaration's pin moved (one new purpose name).

The port `esign.seal` is UNCHANGED (its operations, its forms and their bytes): one pack fills it for a call, and
the Setting `esign.sealer` names it. The forms are in `src/seal_port.rs`, postcard, field by field. This pack
calls `inspect` (from `esign.draft`, `esign.fields.place`, `esign.send`), `seal` and `verify` (from the seal
work, which is a try and cannot wait) and `verify` (from `esign.verify`, and as the question to the route from
`esign.verify` and `esign.sealed.read` where no copy stands: an empty `VerifyRequest`). `clean` and `renew` are
declared for the filler and called by nothing yet.

What this pack asks of a `Sealed` before it commits (else the work is tried again): `self_verify.self_verify_ok`
and `self_verify.verdict == Passed`; `bytes` longer than `original` and beginning with it; then `verify` on those
bytes answers `Verified(v)` with `v.self_verify_ok`, `v.verdict == Passed`, `v.achieved == Some(sealed.achieved)`,
and the levels agree as before. `Unable::Fatal` and `Unable::InputInvalid` end the work and are written as the
event `seal_failed` with the code; `Retryable` and `Unavailable` are tried again, after `retry_after_ms` where
the filler names one.

One request and one answer of `esign.seal.seal`, as bytes (`src/tests.rs` pins them; the example's text value is
now `abc`, the forms and the bytes of every other part are as published before):
- request (operation the stored id of 33 bytes `01`, level `BaselineT`, original `%PDF`, one text field `f` on
  page 1 at 10, 20, 30, 5 percent with `max_bytes` 64 and the value `abc`, one evidence line `0 100 drafted`, a
  chain head of 32 bytes `07`):
  `2101010101010101010101010101010101010101010101010101010101010101010101042550444601016601000000000000244000000000000034400000000000003e40000000000000144005400003616263010d302031303020647261667465640707070707070707070707070707070707070707070707070707070707070707`
- answer (`Sealed`: bytes `%PDF+`, asked `BaselineT`, reached `BaselineB`, one shortfall for a missing
  timestamp, the sealer's own report passed at `BaselineB` with no reasons and an empty report):
  `0005255044462b0100010100000000010001000000`

The test filler (`tests/esign/stand_sealer.rs`) answers as a seal organ does and is shaped on the old port's
answers: a sealed copy is the frozen bytes with the seal appended; `verify` passes a copy that carries its mark;
`inspect` counts pages. It counts what it was asked, and it can fail in the ways an organ fails: unavailable
once, gone after its seal, a report with its second flag false, the bytes handed back unchanged, a fatal answer,
a wait of its own. One mode answers as the real filler's names page says that pack answers while no organ runs.

NO KIND OF THIS PACK IS TOLD TO A PACK THAT HEARS YET. The rows another pack would lean on (no word of content):
`esign.request` (key: the request's id; `RequestRow { status, events, head, drafted_by, frozen }`), `esign.sealed`
(key: the request's stored id, `/sealed/`, the item in 4 bytes, `/`, the sealing event's sequence in 8 bytes;
`SealedRow { item, event, hash, len, achieved, rejected }`; the row uses the sealed bytes). To ERASE a request:
the core's erase of the row `esign.request` at the request's id. The verbs and their forms: `src/lib.rs` and
`src/forms.rs`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A signature field saves only an image bound to this recipient of this request. Guard: `tests/esign/main.rs::ceremony::a_signature_field_saves_only_an_image_bound_to_this_recipient_of_this_request`. Break: in `src/body.rs`, `sign`, `if bound.is_none() {` becomes `if false && bound.is_none() {`.
- **read/write beyond grant**: An automated sign act may land only when both the vault dial is open and this request opens this recipient to automated signing. Guard: `tests/esign/main.rs::ceremony::an_agent_may_sign_only_when_the_dial_is_open_and_the_request_opened_this_recipient`. Break: in `src/body.rs`, `sign`, `agent_may_sign: dial_open && opened_by_the_request,` becomes `agent_may_sign: dial_open && (opened_by_the_request || true),`.
- **read/write beyond grant**: Only the signer's own direct call can set, review, complete or decline what is signed; a call made by another body signs in nobody's name. Guard: `tests/esign/main.rs::ceremony::a_pack_that_holds_esign_sign_cannot_save_a_field_in_a_persons_name`. Break: in `src/body.rs`, `sign`, `if core.called_by_a_body() && !matches!(args.action, SignAction::Load) {` becomes `if false && core.called_by_a_body() && !matches!(args.action, SignAction::Load) {`.
- **read/write beyond grant**: A completion counts only on a review still standing over the signed values, and a person's only on a person's review. Guard: `signing_ceremony::tests::a_person_completes_only_on_a_standing_persons_review_over_the_signed_values`. Break: in `src/signing_ceremony.rs`, `plan_signing_action`, `if !next_state.review_stands(recipient, caller.authentication_method()) {` becomes `if false && !next_state.review_stands(recipient, caller.authentication_method()) {`.
- **read/write beyond grant**: A completion without the signer's stated yes writes no signature. Guard: `signing_ceremony::tests::a_completion_without_the_stated_yes_writes_no_signature`. Break: in `src/signing_ceremony.rs`, `plan_signing_action`, `if !stated_yes {` becomes `if false && !stated_yes {`.
- **read/write beyond grant**: A natural-person recipient never signs through an automated act. Guard: `signing_ceremony::tests::an_agent_never_completes_a_natural_person_recipients_signature`. Break: in `src/signing_ceremony.rs`, `plan_signing_action`, `if automated && person.natural_person.is_some() {` becomes `if false && automated && person.natural_person.is_some() {`.
- **read/write beyond grant**: A signing link that was revoked or is past its end is no authority to act on a request. Guard: `signing_ceremony::tests::a_revoked_or_ended_link_is_no_authority_to_act_on_a_request`. Break: in `src/signing_ceremony.rs`, `plan_signing_action`, `if link.revoked || now >= link.hard_expires_at || now >= progress.expires_at {` becomes `if false && (link.revoked || now >= link.hard_expires_at || now >= progress.expires_at) {`.
