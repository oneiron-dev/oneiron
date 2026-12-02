# pack-training-share (the pack `share`): notes, after the mend run of the second reading

- Lines of Rust: 1,700 of code, 682 of tests (`src/tests.rs` 513, `tests/share/` 169); the old code it stands for: 8,417 lines, of which 2,744 are
  dropped (brief, section 3). The mend run added 155 lines of code and 201 of tests (net).
- `tools/crate_seconds.sh pack-training-share` on the builders' machine, on the mend run's code: the check after a
  one-line edit 0.26 s, the workspace check 0.35 s, the tests 1.27 s (`tools/test_change.py`: build 0.2 s, run 0.4 s).
- Files opened outside the crate in the mend run: about 25, greps included (the core's pages 00 and the rules, the
  contract's `MemoryCalls`, `KindDecl`, `ChangeHook`, `CoreCalls`, the set-up's `Vault`, model-routing's names page,
  two example packs' tests, the old intake's file named below).

## The gate (brief, section 6), sentence by sentence

| # | Sentence | State | Test, or the need |
| --- | --- | --- | --- |
| 1 | one tick writes one batch in preview; the private world gives nothing; every removal has a reason; the send is held | NOT PASSED | waits for the pack `talk` (no conversation row to select); SHARE-DELAY-WINDOW. The rules are proved pure: `a_person_out_a_private_world_and_talk_off_the_record_give_what_the_rules_say`, `every_message_is_selected_or_removed_with_its_reason` |
| 2 | the window ends: one send, sealed, no account, vault or person id; signed receipts settle it sent; pieces purged | NOT PASSED | SHARE-SEAL, G29, the pack `talk`. A success whose receipts nobody checked settles UNCERTAIN, never sent |
| 3 | an Admin's drop leaves the held act and its window unchanged; skip withdraws the held send | NOT PASSED | waits for the pack `talk` (no batch); SHARE-DELAY-WINDOW. Pure: `a_batch_changes_only_in_preview_and_is_settled_sent_only_on_proof`, `after_a_drop_or_a_redaction_the_bytes_to_send_hold_none_of_the_removed_words` |
| 4 | close and reopen in the window: no second batch; a replay of the send: no second send | NOT PASSED | waits for the pack `talk`; SHARE-SEAL. Owed half proved: `close_reopen_and_tick_give_the_same_result_once` |
| 5 | a member out leaves the batch; no Admin or Owner sets him back; his own signed act can | NOT PASSED | SHARE-PERSON-KEY, G82, the pack `talk` (the set-up's signed set is there now; the job cannot read one person's key) |
| 6 | a Member reads `share.status` and no batch, removal or piece; an Admin reads the preview | NOT PASSED (first half proved) | `a_member_reads_share_status_and_no_batch_no_removal_and_no_piece`; the Admin's preview of a real batch waits for the pack `talk` |
| 7 | an erased source is in no piece; after the send the erase says a copy was given away; withdraw names the code only | NOT PASSED | G5, SHARE-SEAL, the pack `talk`. Pure: `a_withdrawal_is_one_pending_work_and_never_withdrawn_on_admission` |
| 8 | no filter: nothing assembled, the receipt `share.withheld_no_filter` is written | PASSED | `with_no_filter_there_nothing_is_assembled` (the job's act's receipt ends in the word, `Answer::ending_in`); what counts as a filter, pure: `the_filter_is_an_offer_on_the_owners_machines_not_paid_per_use_under_the_purpose_tag` |
| 9 | the losses | NOT PASSED (two of three parts proved) | secret leaving PASSED: `with_share_on_off_nothing_is_assembled_an_admin_cannot_turn_it_on_and_the_owner_can` (off: nothing; an Admin holding `setting.set` and no Grant naming `share.on`: `setting.risky_needs_owner`; the Owner can); money leaving PASSED: `the_losses_money_leaving_no_request_pays_and_no_verb_moves_money` and the filter's rule (a local offer, not paid per use); data with no copy: waits for the pack `talk` (no piece to purge) |

The four every pack owes:
- installed and used: `the_pack_is_installed_and_used_with_no_step_by_hand` (the installed pack's job act runs once).
- close, reopen, tick: `close_reopen_and_tick_give_the_same_result_once` (both tick reports kept: one act of the job
  each, each ending in `share.withheld_no_filter`, nothing refused, no row of the pack).
- a second reader against a row that EXISTS: NOT PASSED, "waits for the pack `talk`": no batch can be made through the
  real verb (`share.assemble` reads no conversation yet), and a fixture pack that declares the talk kinds would still
  give the body no conversation it reads. The earlier test that tried a made-up batch id is out.
- an erase reaches everything with the body off: NOT PASSED, "waits for the pack `talk`": no piece is written.

## The rows, where they live, and what erases each

| Kind | Where | Holds | Erased by |
| --- | --- | --- | --- |
| `share.piece` | a record of Memory's (`memory.record`), travels | the staged text of one conversation with what identifies a person removed; names its sources by LINEAGE, no source's or message's key in the row | an erase of any of its sources (lineage); a drop, a redaction, a skip, a retire purge it (the batch row lists it no more and its key is deleted in the same act) |
| `share.batch` | the pack's table, STAYS ON THE HOME MACHINE | the month, the state, the keys of sources and messages selected, every removal with its reason, the staged pieces' keys with their messages' keys and lengths | an erase of the vault; nothing of talk's content. A source's KEY stays in it after the source's erase until the pack hears the erase (needs the pack `talk` to hear) |
| `share.code` | the pack's table, STAYS ON THE HOME MACHINE | the batch id, the piece record's key, the opaque code | an erase of the vault. Kept past the erase of a piece's source ON PURPOSE: a withdrawal after the send must still name the code (sentence 7) |
| `share.receipt` | the pack's table, travels | a code and the intake's state for it | an erase of the vault; no source, message or person in it |

No row of the pack's at a FIXED key takes a new value from a source (the core's page 18): a piece is a record with a
fresh id per assembly; the batch row's key is its month and names no source by lineage. `put_table_row_in_batch` (the
core's page 14, open since landing 41) is NOT used: the piece is a record (`MemoryCalls::put_record` with
`written_from` = the source conversations, keyed by a fresh id of `share.piece`), and a code must outlive its piece's
source; no other row of the pack names a source.

## The old lines, piece by piece

| Piece (brief, section 3) | Old files (lines) | New | State |
| --- | --- | --- | --- |
| PORT the selection of sources | `CT/source.rs` (601), `crates/oneiron/src/feedback/conversation_training.rs` (246) | `src/select.rs` (174) | PART: the rules are ported (C4 hook, FIX 5502; the speaker's proof, FIX 7129, with the stamp of a known non-person read as no actor; the one-on-one; the strict reading of worlds and persons); reading `talk`'s rows and the pre-send recheck of a revision are not built |
| PORT the codes | `CT/link.rs` (325) | `batch::month_of`, `batch::batch_id` | PART: the UTC month a batch is named by; the codes are the keyed digest of G5 |
| PORT the seal and the receipt check | `CT/crypto.rs` (242), `ST/descriptor.rs` (219) | the descriptor's shape in `src/wire.rs` | PART: the seal and the signature check are SHARE-SEAL; no look-up reads an unchecked answer |
| PORT withdrawals, purge, signed receipts | `CT/reconcile.rs` (612), `CT/reconcile/receipts_v2.rs` (167), `CT/anonymous/apply.rs` (330), `CT/withdraw.rs` (143), `CT/purge.rs` (252) | `src/receipts.rs` (57), `src/wire.rs` (226), part of `src/batch.rs` (155) and `src/body.rs` (351) | PART: the receipt rule (FIX 7414, FIX 7469); one pending withdrawal per batch keyed to its codes, never withdrawn on admission; the upload cursors of `Uploading` are not kept (no resumed send exists before SHARE-SEAL) |
| PORT the cut into requests | `ST/shipper/window.rs` (506), `ST/shipper/stream.rs` (334) | `src/cut.rs` (94) | PART: the packing and the tightening; the smallest resumable window and the head fallback (FIX 7415, FIX 7468) are NOT built; no live path cuts yet |
| REWRITE the declaration and custody rows | `CT/custody.rs` (547), `CT/anonymous.rs` (262), `CT/receipts.rs` (306) | `src/declaration.rs` (139), `src/forms.rs` (270), `src/lib.rs` (193) | DONE |
| REWRITE assemble, the preview window, the send | `CT/release.rs` (569), `CT/release/prepare.rs` (258) | `src/batch.rs`, `src/body.rs` | PART: off, in preview, one batch per UTC month (a daily look), no filter, preview, drop and redact judged against the staged pieces, skip, retire, settle; the selection and the pieces wait for `talk`, the send for SHARE-SEAL |
| DROP the outbox and the shipper's loop; the HTTP client and retry pace | `ST/shipper.rs` and the rest (2,744) | none | DONE (dropped) |

## Choices and what a second reader should ask

- An outside crate: `chrono =0.4.45` (no default features, `alloc`), as before; the lint's soft note (h).
- `// CHOICE[share-admin]`: `share.on` is RISKY (the Owner, or a Grant of his that names it). Stands as built.
- A drop or a redaction takes EVERY staged piece of the source out of the batch in the same act (the batch lists only
  the pieces a send may use; their records are deleted); the rest of the source is staged again by the next assemble.
  It over-removes rather than rewrite a piece: no verb adds or rewrites text.
- A withdrawal after the send is one pending piece of work (`BatchRow.withdrawal`): a second call joins it; a failure
  told by the core marks it failed and the next call asks again for its OWN codes; a success moves nothing. "Withdrawn"
  waits for the intake's checked "removed" (SHARE-SEAL): no batch reaches it today.
- The send asks no look-up; the body's reading of a look-up is the contract's default, "cannot tell". "Not there" would
  make the Gate send again, and the intake's own rule says `unknown` never tells whether a code was seen (old
  `crates/oneiron-vault-contract/src/lib/conversation_training/piece.rs`), so no answer of it proves absence.
- The filter: `model.offers` under the purpose `tag` (the published tag slot, role `extraction_encoder`) and the kind
  Tag; there only for an able offer that is `OnDevice` or `OwnServer` and not paid per use; read as far as the list of
  able offers (the list `unable` is not decoded). A model call itself (`model.tag`): TAG-N10 and MW-1.
- The job looks every day (`share.every` one day) and assembles one batch per UTC month: a fixed thirty-day period
  skipped February from 31 January. A switch turned off retires a batch in preview at the next daily look, not AT the
  switch (need SHARE-SWITCH-RUN).
- `share.preview.days` below zero reads as the default 7. The deadline a preview shows is still computed from the value
  in force, not frozen from the Gate's held act (SHARE-DELAY-WINDOW).
- `share.status` says "Set by the admin" whoever set it: no call tells a body who set a Setting (SHARE-SETTER).
- The intake's shapes are the old contract's (`crates/oneiron-vault-contract/src/lib/conversation_training/piece.rs`);
  its strict input checks are in `crates/oneiron-vault-contract/src/lib/conversation_training/piece_check.rs`. NO
  stand-in service on loopback is written: no request can leave before SHARE-SEAL (a send) or G5 (a withdrawal's
  codes). The next run builds it from those two files (paging, partial answers, refusals of bad codes and signatures).
- A withdrawal's codes are checked as the old intake checks a batch's withdrawals (64 lower-case hex, none twice):
  otherwise `share.code_invalid` and nothing is sent. The descriptor's and the receipt page's shape checks of the
  same file are ported (`wire::keys_are_valid`, `wire::page_is_valid`); no live path reads either before SHARE-SEAL,
  and a page of the right shape proves nothing until its signatures are checked.
- A post-send withdrawal by source is refused (`share.not_in_batch`): it needs the pieces' sources, which wait for
  `talk` and G5.
- The kinds of `talk` are not heard yet (`d.hears` would name kinds no installed pack declares).

## What stays after an erase, and why

No word of content outside `share.piece`, and no piece is written yet. A batch row (keys and reasons, home machine), a
code row (an opaque code, home machine) and a receipt row (the intake's state for a code) stay.

## Names other packs lean on

None (brief, section 8). The names are in `src/lib.rs` and `src/forms.rs`; the port `share.intake` is filled by the
base host.
