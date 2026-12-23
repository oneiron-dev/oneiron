# pack-training-share (the pack `share`): notes, after the second mend run (the reading of a8ad54e5)

- Lines of Rust: 1,814 of code, 822 of tests (`src/tests.rs` 651, `tests/share/` 171); the old code it stands for: 8,417
  lines, of which 2,744 are dropped (brief, section 3). The second mend run added 285 and took 171 lines of code, added
  219 and took 79 of tests.
- `tools/crate_seconds.sh pack-training-share` on the builders' machine, on the second mend run's code: the check after a
  one-line edit 0.38 s, the workspace check 0.50 s, the tests 1.78 s.
- Files opened outside the crate in the second mend run: about 24, greps included (the core's pages 17 to 20, the
  guide's part on rows, the contract's declaration, body, setting reads and schedule, the store's reader rules, the
  core's Memory bodies and effect step, the build-cache pack's body, the set-up's `Vault`, model-routing's names page,
  the brief, three old files).

## The gate (brief, section 6), sentence by sentence

| # | Sentence | State | Test, or the need |
| --- | --- | --- | --- |
| 1 | one tick writes one batch in preview; the private world gives nothing; every removal has a reason; the send is held | NOT PASSED | waits for the pack `talk` (no conversation row to select); SHARE-DELAY-WINDOW; SHARE-ADMIN-READ (no piece is staged before it); G35 (no tag call is bound to a local route). The rules are proved pure: `a_person_out_a_private_world_and_talk_off_the_record_give_what_the_rules_say`, `every_message_is_selected_or_removed_with_its_reason` |
| 2 | the window ends: one send, sealed, no account, vault or person id; signed receipts settle it sent; pieces purged | NOT PASSED | SHARE-SEAL, G29, the pack `talk`. A success whose receipts nobody checked settles UNCERTAIN, never sent |
| 3 | an Admin's drop leaves the held act and its window unchanged; skip withdraws the held send | NOT PASSED | waits for the pack `talk` (no batch); SHARE-DELAY-WINDOW; the purge of a piece in the Admin's own act: SHARE-PIECE-PURGE. Pure: `a_batch_changes_only_in_preview_and_is_settled_sent_only_on_proof`, `after_a_drop_or_a_redaction_the_bytes_to_send_hold_none_of_the_removed_words`, `a_drop_or_a_redaction_takes_out_only_the_pieces_that_hold_the_message`, `a_piece_owed_to_the_purge_is_deleted_by_the_cores_delete_own` |
| 4 | close and reopen in the window: no second batch; a replay of the send: no second send | NOT PASSED | waits for the pack `talk`; SHARE-SEAL. Owed half proved: `close_reopen_and_tick_give_the_same_result_once` |
| 5 | a member out leaves the batch; no Admin or Owner sets them back; their own signed act can | NOT PASSED | G82 (seen through the base host: a Member's own signed `setting.set` of their `share.member.out` is refused `grant.missing_power`, from the Grant check, as no Grant of a Member gives `setting.set`), the pack `talk`. SHARE-PERSON-KEY is answered by the core (`CoreCalls::setting_of_person`, its page 17) and not used yet: the job reads no member's messages before `talk` |
| 6 | a Member reads `share.status` and no batch, removal or piece; an Admin reads the preview | NOT PASSED (first half proved) | `a_member_reads_share_status_and_no_batch_no_removal_and_no_piece`; SHARE-ADMIN-READ: a staged piece, a record whose lineage names its sources, is served to a Member who reads those sources by the core's own reads (`memory.read_by_kind`), and the contract has no row the Admin reads and a Member of the same place does not, so NO PIECE IS STAGED (fail closed); the Admin's preview of a real batch waits for it and for the pack `talk`. The status names who set training on: `with_share_on_off_nothing_is_assembled_an_admin_cannot_turn_it_on_and_the_owner_can` |
| 7 | an erased source is in no piece; after the send the erase says a copy was given away; withdraw names the code only | NOT PASSED | G5, SHARE-SEAL, SHARE-ERASE-COPY, the pack `talk`. Pure: `a_withdrawal_is_one_pending_work_and_never_withdrawn_on_admission`, `a_withdrawal_in_preview_takes_out_only_the_sources_it_names`, `a_code_signed_final_stays_fenced` |
| 8 | no filter: nothing assembled, the receipt `share.withheld_no_filter` is written | PASSED | `with_no_filter_there_nothing_is_assembled` (the job's act's receipt ends in the word, `Answer::ending_in`); the filter fails closed, pure: `an_offer_labelled_local_is_no_filter_while_no_route_is_bound` |
| 9 | the losses | NOT PASSED (one of three parts proved, one in half) | secret leaving PASSED: `with_share_on_off_nothing_is_assembled_an_admin_cannot_turn_it_on_and_the_owner_can` (off: nothing; an Admin holding `setting.set` and no Grant naming `share.on`: `setting.risky_needs_owner`; the Owner can); money leaving: "no request pays" PASSED (`the_losses_money_leaving_no_request_pays_and_no_verb_moves_money`), "the tag model is local" NOT PASSED (G35: model-routing proves no route; the pack makes no tag call, `an_offer_labelled_local_is_no_filter_while_no_route_is_bound`); data with no copy: NOT PASSED, the pack `talk` (no piece to purge), SHARE-PIECE-PURGE, SHARE-SWITCH-RUN |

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
| `share.piece` | a record of Memory's (`memory.record`), travels. NONE IS WRITTEN before SHARE-ADMIN-READ (a Member who reads its sources would read it) | the staged text of one conversation with what identifies a person removed; names its sources by LINEAGE, no source's or message's key in the row | an erase of any of its sources (lineage); a drop, a redaction, a skip, a retire take it out of the batch's list in that act (no send takes it) and owe it to the purge (`BatchRow.purge_owed`: it STILL STANDS); the job's next act deletes it by the core's `memory.delete_own` (the job wrote it; an Admin's act may not: SHARE-PIECE-PURGE) |
| `share.batch` | the pack's table, STAYS ON THE HOME MACHINE | the month, the state, the keys of sources and messages selected, every removal with its reason, the staged pieces' keys with their messages' keys and lengths | an erase of the vault; nothing of talk's content. A source's KEY stays in it after the source's erase until the pack hears the erase (needs the pack `talk` to hear) |
| `share.code` | the pack's table, STAYS ON THE HOME MACHINE | the batch id, the piece record's key, the source's key (the home-only map from a source to its codes, for a withdrawal by source after the send), the opaque code | an erase of the vault. Kept past the erase of a piece's source ON PURPOSE: a withdrawal after the send must still name the code (sentence 7) |
| `share.receipt` | the pack's table, travels | a code, the intake's state for it, and the fence of a code once signed final | an erase of the vault; no source, message or person in it |

No row of the pack's at a FIXED key takes a new value from a source (the core's page 18): a piece is a record with a
fresh id per assembly; the batch row's key is its month and names no source by lineage. `put_table_row_in_batch` (the
core's page 14, open since landing 41) is NOT used: the piece is a record (`MemoryCalls::put_record` with
`written_from` = the source conversations, keyed by a fresh id of `share.piece`), and a code must outlive its piece's
source; no other row of the pack names a source.

## The old lines, piece by piece

| Piece (brief, section 3) | Old files (lines) | New | State |
| --- | --- | --- | --- |
| PORT the selection of sources | `CT/source.rs` (601), `crates/oneiron/src/feedback/conversation_training.rs` (246) | `src/select.rs` (174) | PART: the rules are ported (C4 hook, FIX 5502; the speaker's proof, FIX 7129; the one-on-one; the strict reading of worlds and persons; a hidden or unreadable room gives nothing, an imported room imports every message, and a message with no turn stamp, an imported one or no writer reads as imported, old 185 to 196 and 371 to 421); reading `talk`'s rows (the stamp of a known non-person read as no actor with it) and the pre-send recheck of a revision are not built |
| PORT the codes | `CT/link.rs` (325) | `batch::month_of`, `batch::batch_id` | PART: the UTC month a batch is named by; the codes are the keyed digest of G5 |
| PORT the seal and the receipt check | `CT/crypto.rs` (242), `ST/descriptor.rs` (219) | the descriptor's shape in `src/wire.rs` | PART: the seal and the signature check are SHARE-SEAL; no look-up reads an unchecked answer |
| PORT withdrawals, purge, signed receipts | `CT/reconcile.rs` (612), `CT/reconcile/receipts_v2.rs` (167), `CT/anonymous/apply.rs` (330), `CT/withdraw.rs` (143), `CT/purge.rs` (252) | `src/receipts.rs` (57), `src/wire.rs` (226), part of `src/batch.rs` (155) and `src/body.rs` (351) | PART: the receipt rule (FIX 7414 as an upload fence apart from the receipts' order, FIX 7469); one pending withdrawal per batch keyed to its codes, never withdrawn on admission, a code it does not hold not dropped; codes by source through the code row; the upload cursors of `Uploading` are not kept (no resumed send exists before SHARE-SEAL) |
| PORT the cut into requests | `ST/shipper/window.rs` (506), `ST/shipper/stream.rs` (334) | `src/cut.rs` | PART: the packing and the tightening on the old file's FOUR bounds (its `slow` on a timeout is not carried: size refusals only); the head over the intake's cap as its digest (FIX 7415, FIX 7468, `cut::head_within_cap`); the smallest resumable window of one piece is NOT built (it needs the upload forms); no live path cuts yet |
| REWRITE the declaration and custody rows | `CT/custody.rs` (547), `CT/anonymous.rs` (262), `CT/receipts.rs` (306) | `src/declaration.rs` (139), `src/forms.rs` (270), `src/lib.rs` (193) | DONE |
| REWRITE assemble, the preview window, the send | `CT/release.rs` (569), `CT/release/prepare.rs` (258) | `src/batch.rs`, `src/body.rs` | PART: off, in preview, one batch per UTC month (a daily look), no filter, preview, drop and redact judged against the staged pieces, skip, retire, settle; the selection and the pieces wait for `talk`, the send for SHARE-SEAL |
| DROP the outbox and the shipper's loop; the HTTP client and retry pace | `ST/shipper.rs` and the rest (2,744) | none | DONE (dropped) |

## Choices and what a second reader should ask

- An outside crate: `chrono =0.4.45` (no default features, `alloc`), as before; the lint's soft note (h).
- `// CHOICE[share-admin]`: `share.on` is RISKY (the Owner, or a Grant of his that names it). Stands as built.
- A drop of one message or a redaction of one span takes out ONLY the staged pieces that hold that message (a drop of a
  whole source: every piece of it); every other piece stays, under the same held send and deadline. The piece taken
  out is not rebuilt without the message yet: that needs the source's still-eligible messages, read from `talk` (NOT
  DONE). Its record is owed to the purge (see the rows above).
- `share.withdraw` in preview with sources named takes out those sources (the month stays in preview); with none it
  skips the month. After the send it names the codes of the sources named (all, with none) by the code rows' source.
- A withdrawal after the send is one pending piece of work (`BatchRow.withdrawal`): a second call on its codes joins
  it, one that names a code it does not hold waits for its outcome (`share.wrong_state`, no code dropped); a failure
  told by the core marks it failed and the next call asks again for its OWN codes; a success moves nothing. "Withdrawn"
  waits for the intake's checked "removed" (SHARE-SEAL): no batch reaches it today.
- The send asks no look-up; the body's reading of a look-up is the contract's default, "cannot tell". "Not there" would
  make the Gate send again, and the intake's own rule says `unknown` never tells whether a code was seen (old
  `crates/oneiron-vault-contract/src/lib/conversation_training/piece.rs`), so no answer of it proves absence.
- The filter FAILS CLOSED: an offer's `Locality` (`OnDevice`, `OwnServer`) only names it by its provider's host, and
  model-routing proves no route "until the Gate attests where a fill goes (need G35)"; a present offer binds no later
  call. No offer is asked and nothing is assembled until a tag call can be bound to a route on the vault's machines
  that is not paid per use (asked of model-routing, READ-VERB). `model.offers` is no longer in the Grant asked.
- `share.every` is the brief's key: Text, default `month`, one batch per UTC calendar month (old `CT/link.rs`
  `training_month`); the body knows no other cadence and reads another value as `month`. The JOB'S OWN period is one
  day (`When::Every`), so no UTC month is missed: a fixed thirty-day period skipped February from 31 January. A switch
  turned off retires a batch in preview at the next daily look, not AT the switch (need SHARE-SWITCH-RUN).
- `share.assemble` names no undo (`Undo::Unstated`): the skip withdraws no hold of the Gate's (SHARE-DELAY-WINDOW).
  `share.send` shows to contacts (the intake as one contact); its binding to the one named contact waits for G29.
  `share.on` is in the install's one ask (`risky_asked`) and stays off.
- The deadline a preview shows is the one fixed in the batch row at the assemble (`BatchRow.sends_at`); a later change
  of `share.preview.days` applies to later batches. The Gate's own deadline of the held act is not readable by a pack
  (SHARE-DELAY-WINDOW).
- `share.status` names who set training on (`Status.set_by`: the signers of the act that decided `share.on`, read by
  the core's `setting_origin`; empty where no signed act decided it), and its line names nobody. SHARE-SETTER is
  withdrawn.
- A send is settled `sent` only from the intake's verified receipts for every piece (SHARE-SEAL); no id stands in.
- After a refusal for size (413) the cut learns no bound, and after a 429 no wait is kept: NOT PASSED with
  SHARE-REFUSAL-BODY (the Gate hands the settle entry its word, not the intake's answer); such an outcome settles as
  failed with the Gate's word.
- The pack calls no verb of the hub `model` (the filter fails closed), so its Grant names none of the hub's inner
  powers; a door against the real pack `model-routing` waits for the bound tag call (G35).
- ERASE-WAIT, S76, S19: nothing of the pack pins a 7-day erase wait, a final put-out or a 90-day Delegate.
- The intake's shapes are the old contract's (`crates/oneiron-vault-contract/src/lib/conversation_training/piece.rs`);
  its strict input checks are in `crates/oneiron-vault-contract/src/lib/conversation_training/piece_check.rs`. NO
  stand-in service on loopback is written: no request can leave before SHARE-SEAL (a send) or G5 (a withdrawal's
  codes). The next run builds it from those two files (paging, partial answers, refusals of bad codes and signatures).
- A withdrawal's codes are checked as the old intake checks a batch's withdrawals (64 lower-case hex, none twice):
  otherwise `share.code_invalid` and nothing is sent. The descriptor's and the receipt page's shape checks of the
  same file are ported (`wire::keys_are_valid`, `wire::page_is_valid`); no live path reads either before SHARE-SEAL,
  and a page of the right shape proves nothing until its signatures are checked.
- The kinds of `talk` are not heard yet (`d.hears` would name kinds no installed pack declares).

## What stays after an erase, and why

No word of content outside `share.piece`, and no piece is written yet (SHARE-ADMIN-READ). A batch row (keys and reasons, home machine), a
code row (an opaque code, home machine) and a receipt row (the intake's state for a code) stay.

## Names other packs lean on

None (brief, section 8). The names are in `src/lib.rs` and `src/forms.rs`; the port `share.intake` is filled by the
base host.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: Pieces owed to the purge are deleted by the job's memory.delete_own calls; only pieces still standing stay owed. Guard: `tests::with_the_core::pieces_owed_to_the_purge_are_deleted_and_only_the_standing_ones_stay_owed`. Break: in `src/body.rs`, `purge`, `row.purge_owed = left;` becomes `row.purge_owed = Vec::new();`.
- **sole-copy data lost**: share.withdraw naming sources asks the intake to remove only those sources' pieces. Guard: `tests::with_the_core::a_withdrawal_after_the_send_names_to_the_intake_only_the_sources_it_names`. Break: in `src/body.rs`, `withdraw`, `.filter(|c| c.batch == args.batch && (args.sources.is_empty() || args.sources.contains(&c.source)))` becomes `.filter(|c| c.batch == args.batch)`.
