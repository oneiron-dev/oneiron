# pack-training-share (the pack `share`): notes of the first build

- Lines of Rust: 1,545 of code, 481 of tests (`src/tests.rs` 316, `tests/share/` 165); the old code it stands for:
  8,417 lines, of which 2,744 are dropped (brief, section 3).
- `tools/crate_seconds.sh pack-training-share`, three times on the builders' machine on the final code while other
  builds ran (load near 35): the check after a one-line edit 0.38, 0.48, 0.61 s; the workspace check 0.62 to 0.72 s;
  the tests 2.46 to 2.69 s; 2,026 lines (`tools/check_budget.py`: 488 of them tests).
- Files opened outside the crate: about 60, greps included (the guide, the brief, the rules pages, the example packs, the contract's and the
  set-up's sources, the old files named below).

## The gate (brief, section 6), sentence by sentence

| # | Sentence | State | Test, or the need |
| --- | --- | --- | --- |
| 1 | one tick writes one batch in preview; the private world gives nothing; every removal has a reason; the send is held | NOT PASSED | waits for the pack `talk` (no conversation row to select); SHARE-DELAY-WINDOW. The rules are proved pure: `a_person_out_a_private_world_and_talk_off_the_record_give_what_the_rules_say`, `every_message_is_selected_or_removed_with_its_reason` |
| 2 | the window ends: one send, sealed, no account, vault or person id; signed receipts settle it sent; pieces purged | NOT PASSED | SHARE-SEAL, G29, the pack `talk` |
| 3 | an Admin's drop leaves the held act and its window unchanged; skip withdraws the held send | NOT PASSED | waits for the pack `talk` (no batch); SHARE-DELAY-WINDOW (no withdrawal of a held act). Pure: `a_batch_changes_only_in_preview_and_is_settled_sent_only_on_proof` |
| 4 | close and reopen in the window: no second batch; a replay of the send: no second send | NOT PASSED | waits for the pack `talk`; SHARE-SEAL. Owed half proved: `close_reopen_and_tick_give_the_same_result_once` |
| 5 | a member out leaves the batch; no Admin or Owner sets him back; his own signed act can | NOT PASSED | SHARE-PERSON-KEY, G82, PROOFS-SIGNED-SET, the pack `talk` |
| 6 | a Member reads `share.status` and no batch, removal or piece; an Admin reads the preview | NOT PASSED (first half proved) | `a_member_reads_share_status_and_no_batch_no_removal_and_no_piece`; the Admin's preview of a real batch waits for the pack `talk` |
| 7 | an erased source is in no piece; after the send the erase says a copy was given away; withdraw names the code only | NOT PASSED | G5, G2, SHARE-SEAL, the pack `talk` |
| 8 | no filter: nothing assembled, the receipt `share.withheld_no_filter` | NOT PASSED (first half proved) | `with_no_filter_there_nothing_is_assembled`; the receipt word: SHARE-RECEIPT-WORD |
| 9 | the losses | NOT PASSED (parts proved) | secret leaving: `with_share_on_off_nothing_is_assembled_and_the_owner_turns_it_on` (the Admin's part: PROOFS-SIGNED-SET); money: `the_losses_money_leaving_no_request_pays_and_no_verb_moves_money`; data with no copy: the pack `talk` (no piece to purge) |

The four every pack owes: installed and used (`the_pack_is_installed_and_used_with_no_step_by_hand`); close, reopen,
tick (`close_reopen_and_tick_give_the_same_result_once`); a second reader (`a_second_reader_who_must_not_see_does_not_see`);
an erase reaches everything with the body off: NOT DONE, the pack writes no row of content until it reads `talk`.

## The old lines, piece by piece

| Piece (brief, section 3) | Old files (lines) | New | State |
| --- | --- | --- | --- |
| PORT the selection of sources | `CT/source.rs` (601), `crates/oneiron/src/feedback/conversation_training.rs` (246) | `src/select.rs` (166) | PART: the rules are ported (C4 hook, FIX 5502; the speaker's proof, FIX 7129; the one-on-one; the strict reading of worlds and persons); reading `talk`'s rows is not built |
| PORT the codes | `CT/link.rs` (325) | `batch::month_of`, `batch::batch_id` (in `src/batch.rs`) | PART: the UTC month a batch is named by (`training_month`, its last month 9999-12); the codes themselves are the keyed digest of G5: the pack holds no key and no hash of its own |
| PORT the seal and the receipt check | `CT/crypto.rs` (242), `ST/descriptor.rs` (219) | the descriptor's shape and its request in `src/wire.rs` | PART: the keys request and `TrainingKeys` read; the seal and the signature check are SHARE-SEAL; the pack carries none of the old crypto constants (suite ids, sizes, epochs) |
| PORT withdrawals, purge, signed receipts | `CT/reconcile.rs` (612), `CT/reconcile/receipts_v2.rs` (167), `CT/anonymous/apply.rs` (330), `CT/withdraw.rs` (143), `CT/purge.rs` (252) | `src/receipts.rs` (57), `src/wire.rs` (250, with the old intake contract), part of `src/batch.rs` and `src/body.rs` | PART: the receipt rule (strictly newer revision, repeat, contradiction, foreign scope, FIX 7414, FIX 7469; unknown is not removed); the receipts ask and page in the intake's JSON; the withdrawal by codes alone through the declared request, intent until the signed removed; the codes themselves wait for G5, the signature check for SHARE-SEAL |
| PORT the cut into requests | `ST/shipper/window.rs` (506), `ST/shipper/stream.rs` (334) | `src/cut.rs` (94), the 413's bounds read in `src/wire.rs` | PART: the packing and the tightening (`split`, `slow`, `stricter`, `half`); the multipart parts, pages of facts and resumed cursors went with the transport (DROP); the intake's start sizes are not carried (section 9) |
| REWRITE the declaration and custody rows | `CT/custody.rs` (547), `CT/anonymous.rs` (262), `CT/receipts.rs` (306) | `src/declaration.rs` (131), `src/forms.rs` (236), `src/lib.rs` (191) | DONE |
| REWRITE assemble, the preview window, the send | `CT/release.rs` (569), `CT/release/prepare.rs` (258) | `src/batch.rs` (101), `src/body.rs` (313) | PART: off, in preview, one batch a month, no filter, preview, drop, redact, skip, retire, settle; the selection and the pieces wait for `talk`, the send for SHARE-SEAL |
| DROP the outbox and the shipper's loop; the HTTP client and retry pace | `ST/shipper.rs` and the rest (2,744) | none | DONE (dropped; their invariants: an answer is applied before the next request of the same batch, a log holds counts and no code, no redirect, no login, no install's name: the declared requests carry none) |

## Choices and what a second reader should ask

- An outside crate: `chrono =0.4.45` (no default features, `alloc`), the version mail brought from the old lock file,
  for the UTC month of a moment as old `CT/link.rs` read it; already built in the workspace, so its first build here
  cost nothing measurable. `tools/lint_boundaries.py` notes it as a soft finding (h), a clock crate as a normal
  dependency, as it notes mail's: no feature that reads a clock is on, and the pack reads only `cx.at`.

- `// CHOICE[share-admin]`: `share.on` is RISKY (the Owner, or a Grant of his that names it).
- `// CHOICE[share-2]`, `[share-4]`, `[share-7]`: one batch a month in preview, the send held and named by the batch;
  the skip is the pack's own verb. Until SHARE-DELAY-WINDOW, a skipped or retired batch makes the held send find it
  so and refuse `share.wrong_state`: nothing leaves.
- `// CHOICE[share-receipts]`: `share.status` only; pieces are not grouped by person.
- The send refuses `share.off` naming `share.on`, then `share.wrong_state` out of preview, then `share.seal_not_offered`:
  nothing is journalled and nothing leaves unsealed. No seal of the pack's own.
- `share.member.out` is declared at the person and is read by no code yet (SHARE-PERSON-KEY): a promise not kept until then.
- The filter's presence is asked of `model.offers` (kind Tag) before anything is read: the pack `model` absent, a
  refusal, or no able offer is "no filter" (`// NAMES[model-routing]`: the purpose `extraction`, which the key `model.purposes` maps to the role
  `extraction`; it serves when that role is bound to an offer whose rows name the kind Tag).
- A batch row holds keys of sources and messages and the reasons, never a word of talk. A source erased before the
  send leaves its KEY in the batch row until the heard erase (G2) or the next check removes it: a reader of the second
  run should look here.
- The preview shows an Admin the keys of every selected source; the selection takes only worlds that read everywhere.
- The intake's shapes are read from the old contract, `crates/oneiron-vault-contract/src/lib/conversation_training/piece.rs`
  (the intake parsed its batches with those same types), and proved against its JSON spelling in `src/tests.rs`
  (`wire_shapes`). No stand-in service on loopback is written yet: no request leaves before SHARE-SEAL (a send) or G5
  (a withdrawal's codes), so no test could reach one. The look-up of a send would be the receipts ask, a POST with a
  body, which a look-up cannot carry (SHARE-LOOKUP-BODY); `wire::read_look_up` reads its answer: taken only when
  every code's last state proves arrival, not there only when every code is `unknown` (the intake documents it as
  "holds nothing", and a repeat under one code is a duplicate there), else nobody can tell.
- The job is declared "may be taken again" (the core refuses a once-a-vault job without it); the brief's "not taken
  again while a batch is in preview" is the body's: it answers `share.in_preview` and writes nothing. A new
  `share.every` arms the job again from the change.
- `share.status` says on or off and the line members see; "who set it" is the line's "Set by the admin": no call of
  the contract tells a body who set a Setting.
- The kinds of `talk` are not heard yet (`d.hears` would name kinds no installed pack declares).

## What stays after an erase, and why

Nothing of content: the pack writes no piece yet. A batch row (keys and reasons), a code row (an opaque code) and a
receipt row (the intake's state for a code) stay; none holds a word of talk.

## Names other packs lean on

None (brief, section 8). The names are in `src/lib.rs` and `src/forms.rs`; the port `share.intake` is filled by the
base host.
