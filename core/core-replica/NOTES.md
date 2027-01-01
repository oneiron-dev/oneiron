# core-replica: notes of the builders

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `into_change_with_files`, `sealed_mut`, `way_back_in`, `set_aside_rows`. A line below that names one tells how it was; the code stands in the history at 461504815.

Notion 15, Replica. First pass (wave 2): two builders side by side who never saw each other's code, the live part (this
file's parts below "Second pass") and the copies part (`src/copies/NOTES.md`). Second pass (wave 4, one builder, copy
`build/w4/replica-2/core`): the halves joined; the part "Second pass" covers the whole crate. Third pass (wave 6, one
builder, copy `build/w6/replica-3/core`): what the builders above and beside Replica asked for; the part "Third pass".

## The core wave of 4 Dec, run "a delete that travels" (need ART-N5: an unpublish brought back by the exchange)

check_s: 0.53 | test_s: 3.20 | rust_lines: 14872 (from `tools/crate_seconds.sh core-replica`, run on the builders' host beside
other builds, not on the measuring machine; workspace_s 2.13)

- cdt-1 | FAULT | heavy | mended in this crate; the Gate's half is a patch of the run's lead (`call.rs`, `write`): A BODY'S
  PLAIN DELETE TRAVELS. The first join of Replica's delete mark to a body's batch was taken out because the mark kept its
  key out for good and took a row written again LATER at the key away on every machine. The kept replica line's first
  commit (fo-replica-21) is ported: a mark of a row whose kind is KNOWN here to be joined by its later stamp is ordered by
  stamps (`DeleteMark::by_stamp`, `DeleteMark::keeps_out`): a row stamped at or before the mark's moment is gone on every
  machine, a row written after it stands on every machine, a tie goes to the delete; two marks of one key join to one.
  `deletes_that_travel(view, kinds, batch, at)` is the door's one call: the batch to apply and `stamp_from`, the least
  moment of the commit (one past a mark ordered by stamps, and one past the row held, at a key the batch puts under).
  A record's key (joined by identity) and a kind not known here stay out for good; a put under such a key is refused
  `replica.key_deleted_for_good`. Proved through two paired machines (proofs-host `delete_that_travels.rs`: the three
  orders) and here (`delete_order_tests`, every order of every subset; `delete_reach_tests`).
- cdt-2 | FAULT | medium | mended (the kept line's mends, written by hand: its later commits conflict with today's
  receive code): one removal for both sides (`Removal::remove_beside`: the writer takes out the row's lineage, archive
  mark and index entries as a peer's `Removal::remove` does); no second mark beside Memory's own delete or Replica's own
  move; no mark for a row of a table only the core's own moves take out (every peer refuses such a mark at every
  exchange).
- cdt-3 | FAULT | medium | mended: a delete mark keeps its row's KEY; once Memory's erase of the row stands the mark orders
  nothing and kept that key where no erase reaches it. The erase takes it with it (`reach::delete_mark_an_erase_takes`:
  at the door and where an erase mark arrives), and a delete mark that arrives where the row's erase stands is not
  landed. So do the delete marks of the rows Memory's erase reaches with it (one helper,
  `reach::delete_marks_erases_take`, at the door, on an arriving unit and in `MarkChain::take`). Tests:
  `a_rows_erase_takes_its_delete_mark_with_it_on_the_writer_and_on_a_peer`,
  `an_erase_that_reaches_a_derived_row_takes_that_rows_delete_mark_on_both_machines`.
- cdt-4 | CONTRACT-GAP | medium | mended for the ways in over a live vault: `MarkChain::take` takes the delete mark held
  here out with an erase mark it is handed; a fresh state (`behind::replacement_taken`), an image over a live vault and
  an approval of retained rows (`copies::archive::take_mark_of_copy`) do not land a copy's own delete mark of a row whose
  erase stands. Open: an archive brought in and an image landed into an empty place land a copy's delete mark beside
  its erase where the copy holds both (a copy made before this run). Tests:
  `a_fresh_state_that_holds_a_rows_erase_takes_its_delete_mark_with_it`,
  `an_image_that_holds_a_rows_erase_takes_the_delete_mark_held_here_with_it`.
- cdt-5 | CONTRACT-GAP | medium | open (fo-replica-24 stands): the delete mark of a row never written again is never
  dropped, so its row's key stays in `replica.delete_mark` for good; Memory's erase is not asked of a key whose row is
  gone. A pack whose key is made of a person's words keeps those words there.
- cdt-6 | SILENT | light | open, the shape of fo-replica-3 and 4 now for a delete too: the mark sits at the whole world of
  its row; a machine whose carriage admits the row's room but not its whole world takes the row and never the mark: it
  keeps the row, and its copy is refused (`memory.row_deleted`) by the deleter at every exchange.

## The fan-out (three findings of the read of the whole core: a row beside a unit, a redaction that arrives, a mark and a narrowed Grant; then a mend run on their second reading)

check_s: 1.05 | test_s: 3.01 | rust_lines: 13525 (from `tools/crate_seconds.sh core-replica`, run on the builders' host
beside twelve other builds, not on the measuring machine; the run before: 0.77, 2.54, 13411)

- fo-replica-1 | FAULT | heavy | mended: beside a unit's own row only that row's lineage lands, at that row's place (`receive::may_ride`, `is_lineage_of`: one judgement for `receive` and for a fresh state of a part, `behind::replacement_rows`); anything else refuses the unit (`replica.not_its_lineage`). The two Grants are asked for that place with the row.
- fo-replica-2 | FAULT | heavy | mended: a redaction that arrives is Memory's own move (`core_memory::redaction_arrived`), also where a stronger mark stands here; `Removal::seal` and `reach::redaction_reach` (replica-23) are gone. Before, a sealed edit's words stayed in its entity's index entry, and nothing was sealed where a delete mark stood.
- fo-replica-3 | FAULT | heavy | open, NOT built (a first mend was taken out again by the lead's ruling after its second reading): a delete or an erase mark is refused (`replica.not_carried_here`) by a machine whose Grant does not reach the row's world now, and is not sent to it, so a machine whose Grant was narrowed keeps the erased bytes. The case, the test as a note and what the mend needs first: "Not built as designed", fo-replica-3.
- fo-replica-4 | CROSS-NOTION | medium | open, on the owner's card on machines: a redaction does not reach a machine whose Grant no longer reaches the row's world (the redacted row is an ordinary row; the redaction mark is carried by world). The case and the two options: "Not built as designed", fo-replica-4.
- fo-replica-5 | SILENT | medium | open: `take_replacement`, an image over a live vault and an approval of retained rows land a redaction mark as a row and seal nothing derived here (`MarkChain::take` takes only marks that keep a row out).
- fo-replica-6 | SILENT | light | open: a machine whose Grant was narrowed still holds the marks it took of a world it no longer reaches and offers them on; a third machine refuses each (`replica.sender_may_not_carry`) at every exchange and writes nothing. `units_for_peer` is handed no value for the sender's own Grant.
- fo-replica-8 | CONTRACT-GAP | light | open in part: a lineage beside its row with fewer sources and a later stamp replaces the held lineage while that one is NOT sealed and no source of the arriving one was erased, redacted or dropped here (`seal_arrival`). One held sealed is never replaced (fo-replica-14). What a machine that is in may write is not decided here.
- fo-replica-9 | FAULT | medium | mended (the second reading): a lineage sent as a unit's OWN row landed by the later stamp over a lineage sealed here, so a row derived from an erased source read as not sealed again. `receive::take_row` refuses it (`replica.not_its_lineage`); a fresh state of a part leaves it out.
- fo-replica-10 | FAULT | medium | mended (the second reading, then the third): a lineage a removed machine wrote after its cut (one it sealed on arrival) refused its row whole at every exchange, though the row was a standing machine's. The cut no longer refuses the unit: the row lands. Where this machine holds no lineage of the row it writes one itself, sealed by the cause the lineage carries, else as by a redaction; where it holds one, that one is kept as it is and nothing is written (fo-replica-15). The next exchange writes nothing.
- fo-replica-11 | TYPE-GAP | light | open: `receive::grown` joins a believed lineage into the one sealed here by hand, because Memory's `Lineage::join` (with `SourceMark::after`) is not public; marked `TRIAL[fo-c-replica-2]`. Since the fourth reading it holds Memory's rule as it stands now (the higher level at one place, unknown otherwise), with the held reading's moment kept. Memory's public `Lineage::grown_by` (the held readings kept) is called where the arriving lineage is not believed.
- fo-replica-12 | FAULT | light | mended: a lineage sealed here on arrival was written again at EVERY exchange in which the sender's copy was still unsealed (a new stamp and the index upkeep each time, so the unit never read as unchanged). `receive::take_companion` asks the lineage held here first and writes nothing when it is the one it would write.
- fo-replica-13 | FAULT | heavy | mended (the third reading): a catalogue unit was asked no table, so a machine that is in landed a row of ANY table as one by the later stamp (a lineage over the one sealed here, a Grant, a Setting, a secret's custody row). `Handed::catalogue_table` is the catalogue's table as the Gate hands it to the sending side; `receive::take_catalogue` refuses a key of any other table (`replica.not_in_the_catalogue`), and every catalogue unit where no table is handed. Not built: who installed a declaration (the pin, replica-11 and the Gate's own note): open.
- fo-replica-14 | FAULT | medium | mended (the third reading): a lineage only grows. A believed lineage beside its row, stamped ahead, unsealed and naming no source marked here, replaced the lineage sealed here by the later stamp. Where a lineage is held sealed here the two are joined (`receive::grown`): the sources and the seal held here stay as read here, the arriving sources and a stronger seal are added, whatever the two stamps say (no arriving row replaces a lineage sealed here, an equal one with a later stamp included); nothing is written when it adds nothing.
- fo-replica-15 | FAULT | medium | mended (the third reading): a lineage that is not believed sealed a row whose own believed lineage was held here, and that seal, this machine's own write, went on to every peer. `receive::take_companion` keeps the held lineage as it is and writes nothing.
- fo-replica-16 | FAULT | light | mended (the third reading): a redaction mark sent as a row is asked by its world, so a lineage beside it landed at a place neither Grant was asked for. A mark has no lineage: `receive::may_ride` refuses any row beside one (`replica.not_its_lineage`).
- fo-replica-17 | CONTRACT-GAP | light | open: a fresh state of a part (`behind::replacement_rows`) leaves out a lineage sent as a catalogue unit, as it does one sent as a unit's own row, but lands a catalogue unit at a key of any other table, as it lands a row unit there: `take_replacement` is handed no catalogue table and judges no row of a fresh state.
- fo-replica-18 | FAULT | heavy | mended (the fourth reading): a mark names content. A peer's delete mark whose key was the key of a lineage took the lineage sealed here out (`Removal::remove`), and one that named a mark took the mark out. `take_mark` refuses Replica's mark for a row of Memory's tables and any mark for a row of a table only the core's own moves take out (`core_rows::store::core_only_table`); Memory's mark for a side row is refused by Memory's own move.
- fo-replica-19 | FAULT | medium | mended (the fourth reading): `take_companion` is handed whether the unit's own row landed. A row that lands as a new version beside a lineage that is not believed is sealed here (the Owner opens), the lineage held grown by what arrived; the lineage held is kept as it is only where the row did not land.
- fo-replica-20 | CONTRACT-GAP | medium | open, read and not run: the bulk ways in (`behind::take_replacement`, `reach::MarkChain::take`) ask a delete mark of Replica's no table, so a fresh state's mark that names a lineage or a mark held here takes it out as `take_mark` did before fo-replica-18. The one judgement belongs in one place for both ways in.

## Second core wave, run 4 (three lines of the second reading of run 3: a plain put over a record, one place for one content, what was opened judged for one row)

check_s: 0.77 | test_s: 2.31 | rust_lines: 13095 (from `tools/crate_seconds.sh core-replica`, run on the builders' host
beside other builds, not on the measuring machine)

- cw2-b4-1 | FAULT | heavy | Mended (second reading of run 3, HIGH; cw2-b3-3): `with_delete_marks` judges every key whose LAST want is a put against the row held here, with or without a delete before it. Another content (kind, place or body) of a kind that travels and is joined by identity is refused with `replica.record_content_changed`; the same content passes; a plain row passes. The refusal's sentence names the table and never the key (a pack's key may be made of content). Test: `delete_marks_tests::a_plain_put_over_a_record_that_stands_with_another_content_is_refused_and_the_same_content_passes`.
- cw2-b4-2 | FAULT | medium | Mended (the same reading, MED; cw2-b3-4): two contents under one identity are ordered by what travels of a row (`copies::travelling_version`: kind, place and body, never the stamp), so one content has one place in the order however often it is put again; the later stamp decides only inside ONE content. No stored byte of a row changes. Test: the second ring of `merge_ring_tests` (one content under two stamps, another content whose row version lies between the two; every order of arrival on two machines, drawn until each content stood once: one end).
- cw2-b4-3 | CHOICE | medium | The order alone did not give "the same rows set aside": one content set aside under two stamps left one row or two by the order of arrival (seen in that test). Built: under the reason `replica.two_payloads_one_identity` ONE row is set aside for each content, under its later stamp; the earlier one leaves in the same batch (`receive.rs`, `put_content_aside`). The key of a set-aside row is as it was.
- cw2-b4-4 | FAULT | medium | Mended (the same reading, MED): `row_unit_for_peer` judges what the asking machine opened for the ONE key (it opened that row, or the entity that row is a part of), from the key's bytes and the machine's own word. No table is scanned; a full copy's word is not looked at. Before, each ask made three prefix scans and a pass over the edge table for every entity that machine ever opened. Test: `opened_one_row_tests` (a peer that opened an entity with an edge from it and one to it; the one-row judgement against the whole list for every row at four levels; a view that counts scans: 112 before, none now).
- cw2-b4-5 | CROSS-NOTION | medium | `behind::entities_of_part` reads the layout of a part's key (an entity's stored id leads the key of its document, claim and edge rows; an edge's key holds the second entity's id next). That layout is Memory's: the function belongs beside `parts_of` in core-memory. Marked `TRIAL[cw2-b4-replica-4]`; the test above holds it against `parts_of`.
- cw2-b4-6 | SILENT | medium | No crate hands a body's batch through `with_delete_marks` in this tree, so no test here says whether a verb of the core or of a living pack puts another content over a record of a travelling kind in place. From the join on such a verb is refused with `replica.record_content_changed` (join line I). Not looked for here: the crates above are not this builder's.
- cw2-b4-7 | DOCS-DIFFER | light | Not done of the same reading: its LOW line on join line I (2) (the stamp: "a record put again with the same content too", and whether the whole commit's moment moves). Line I (2) stands as run 3 wrote it.

## Second core wave, run 3 (the changed merge rule taken out again; a batch may not change a record; one row's unit for an ask)

check_s: 0.80 | test_s: 3.09 | rust_lines: 12878 (from `tools/crate_seconds.sh core-replica`, run on the builders' host
beside other builds, not on the measuring machine)

- cw2-b3-1 | CONTRADICTION | heavy | The rule of run 2 "two contents written on ONE machine: the later writing stands" (cw2-b2-1) is taken out again. With it three contents under one identity (two of one machine, one of another, the other's version between the two) beat each other in a ring, and the standing row and the rows set aside depended on the order of arrival. Restored: of two contents under one identity the smaller version stands on every machine and the other is set aside, also when one machine wrote both (RP-10). Test: `merge_ring_tests` (that ring in every order on two machines: one end); it fails under the rule taken out (checked in a scratch edit, put back).
- cw2-b3-2 | CHOICE | heavy | What run 2's rule was built for is now a thing a batch may not do: `with_delete_marks` refuses, with `replica.record_content_changed`, a batch that deletes a record held here and puts it again under the same identity with another content, where the kind (the held row's or the new one's) travels and is joined by identity. A kind that stays on one machine passes (no second machine joins it), and so does a kind this machine does not know (its rule is not known here).
- cw2-b3-3 (mended in run 4, cw2-b4-1) | SILENT | medium | A PLAIN PUT over a record held here, with another content and no delete in the batch, is not judged by `with_delete_marks`, and the Gate's commit check does not refuse it (`core/core-gate/src/commit/check.rs`, read): on the next machine it is two payloads under one identity, one set aside. Not built: the piece was the delete and put again. The same judgement covers it when the delete leaves its condition; before that, someone must know that no verb of the core puts over a record of a travelling kind in place.
- cw2-b3-4 (mended in run 4, cw2-b4-2) | SILENT | medium | A narrower ring is older than run 2 and stands with the restored rule (second reading of b2-replica-2, MED 2): the SAME content under two stamps (the later stamp stands, as a repeat) and one other content whose version lies between the two. The standing row then depends on the order of arrival while the earlier stamp is still held somewhere. A record put again with the same content (new large bytes) makes such two stamps. Not built. A mend inside the rule: order two contents by a version that leaves the stamp out (as `copies::home::travelling_version` does), so that one content has one place in the order.
- cw2-b3-5 | CHOICE | medium | `row_unit_for_peer` gives the unit `units_for_peer` holds for ONE row (a public form of `row_sent_to`, which run 2 removed), so the server of an ask judges it at the cost of that row and the peer's own word of what it follows. `piece_to_serve` keeps its signature and stays values only: it is handed that one unit, uses named, after the Gate's own filters (join line C). This replaces the price cw2-b2-5 names.
- cw2-b3-6 | CONTRACT-GAP | medium | "Later" for a row written in place is the writer's clock: nothing in Replica keeps one machine's moments rising, so a put again inside one millisecond or after a clock set back can lose to the row it replaced. Nothing built here; join line I (2) says what the Gate's commit door does.

For a pack's builder:

- A kind of the shape `Record` in a table of YOUR OWN is joined by identity: one key, one content, for good. A batch that leaves another kind, place or body at the key of such a row held on this machine is refused at commit with `replica.record_content_changed`, in both forms: a plain put over the record, and a delete of it followed by a put. Write a new record under a new key; the same content put again (to give it new large bytes) passes.
- Content that changes belongs in a row joined by its later stamp: a kind of the shape `Table`, an entity's fields, or a record in Memory's record table (where the two living packs keep theirs). Put over it, or delete it and put it again: the later writing stands on every machine.

For the join (the Gate and the Store; lines A to I, whole, as they stand after run 4):

CHANGED SINCE RUN 3, in lines C and I (1) only, and NO NAME OR SIGNATURE CHANGED, so every call is written as before: (I) `with_delete_marks` now also refuses a PLAIN PUT of another content over a record held here, not only a delete followed by a put, so a verb of the core or of a pack that rewrites a record of a travelling kind in place is refused from the join on; (C) `row_unit_for_peer` scans no table; and, with no line of its own because the Gate calls nothing new for it, of two contents under one identity the one whose content has the smaller id stands (kind, place and body; the stamp is left out), and an arrival's batch may now hold the delete of an earlier set-aside row of the same content beside the put of the later one.

- A, SENDER (`core/core-gate/src/receive/send.rs`, `units_for`: on the unit list AFTER the filters of line 34, before `encode`): `core_replica::name_uses(units, &uses)`. `uses` is a map: for each `Unit::Row(c)` of the list, the Store's list for `c.key` with each length (line E), read from the SAME snapshot the units were made from. A, B AND F LAND IN ONE COMMIT: a sender that names uses to a Gate that still calls the plain `receive` lands every such row WITHOUT its bytes (never dropped, never waiting unseen: as a row landed before uses were named), and a machine that holds a row without its bytes and rewrites it sends a row that names no use, which ends the uses its peers hold.
- B, RECEIVER (`core/core-gate/src/receive.rs:434`, `judge`): `core_replica::receive_with_bytes(r, unit, &handed, &BytesHere { used, gathered }, unit_bound)` in place of `receive`. `used`: the Store's list for the unit's row key (empty for a unit that is not a row), from the run's snapshot. `unit_bound`: a `BytesBound` of the Setting for the bytes of one act (`gate.large_bytes_act_max_bytes`); the bound for one use stays the Setting for one staging. Order for one unit: (1) call with `gathered` empty; `Err` with the word `replica.large_bytes_over_the_bound` means the unit lacks more than `unit_bound` in all: count it refused, ask nothing (the Gate judges no sum itself); (2) while `lacking` is not empty: for each use `Gathering::begin`, then `next_ask` -> port -> `take` until `Step::Whole`; (3) call again with what was gathered; (4) stage each `Gathered` a `UseBlobFor` step names, commit, `unstage_blob` if the commit does not land. In `settle_work` (`receive.rs:453`): where it takes the `Op::Put` of a `run.work` row out of `taken.carried`, drop the `UseBlobFor` and `DropBlobFor` steps of that key with it.
- C, SERVER of an ask: `decode_ask` -> `sent` -> `core_replica::piece_to_serve(&sent, &ask, bound)` -> read the stretch (line E) -> `encode_piece`. `sent` is ONE unit or none, so an ask costs one row: no pass over the vault and no scan of a table, however many rows the asking machine opened (what it opened is judged for the one key asked). It is made in the order of the sender (`core/core-gate/src/receive/send.rs`, `units_for`), so that the server gives a machine what the sender gives it and nothing more: (1) this copy has not joined (`send.rs:19`): none; (2) the asking machine is behind an erase (`send.rs:28-30`): none on a machine that is not the home, and on the home the row's unit out of `fresh_state_for` (the whole fresh state; that branch keeps its pass); (3) else `core_replica::row_unit_for_peer(&snapshot, &gate.folded.machine, &wants, Some(&TABLE_CATALOGUE), &ask.row)`: the unit `units_for_peer` holds for that one row, by the same judgement (its Grant, its level, what a mark keeps out); (4) THE GATE'S OWN TWO FILTERS of `send.rs:34`, each a judgement of one unit: drop the unit when `rooted && is_view_of_the_fold(u)` or when `carries_a_roster_row(u)`; (5) `core_replica::name_uses` on that one unit, with the Store's list for `ask.row` and each length (line E), from the same snapshot. Cut `units_for` so that steps 1, 2 and 4 are ONE function the sender and the server both call: a filter added to the sender alone would leave the server giving bytes of a row that is not sent. `piece_to_serve` is handed no snapshot and no peer: an empty list serves nothing. Judge every ask again (a row deleted or a Grant taken back between two asks ends the serving).
- D (`core/core-gate/src/receive/pending.rs:59` and `:77`): count `Op::UseBlobFor { key }` and `Op::DropBlobFor { key }` as a write of `key` in `conflicts` (an answer may be ONLY such steps, for a row held as it arrived), and lay them after the row's put in `lay`. `changes_nothing` already counts them as a change. READ, not run.
- E, `core-store`, BEFORE A and C: `blob_len(&hash)` and `blob_range(&hash, ByteRange)`. The Store lists a row's uses as hashes with no length; `name_uses` and `piece_to_serve` want each length. Without the two the Gate reads every file whole to say its length, once per unit and once per ask.
- F, with B: through `receive_with_bytes` a ROW unit answers `Outcome::Waiting` with nothing written while bytes lack. `changes_nothing` is true for it: count it as not taken (waiting for its bytes, or refused when a piece is refused or the port fails), never as `known`. The plain `receive` answers no `Waiting` for a row, so today's Gate counts as before.
- G: the Gate calls `take_replacement` NOWHERE (a fresh state is sent at `send.rs:29` and taken unit by unit through `judge`), so there is no call to change. If the Gate comes to take a fresh state whole, the call to MAKE is `core_replica::take_replacement_with(snapshot, &kinds, &used, peer, carriage, units, unsent)`, `used` a map from each fresh row's key to the Store's list here. `receive_with_cuts` has no form with bytes and no caller. The copies half still waits for the register in its facts (line B14).
- H: the walk test `core/core-gate/src/walk/bytes_on_two_machines.rs:60-67` changes condition when A to C are in (the row on the second machine uses the bytes; after the delete the Store there holds no file).
- I, THE COMMIT DOOR (`core/core-gate/src/commit.rs`), two things. (1) THE DELETE: the door hands every body's batch through `core_replica::with_delete_marks(view, &kinds, batch, at)?` before it applies it, and applies the batch that answers. The answer is a `Result` now: `Err` with the word `replica.record_content_changed` (in `core_replica::words()`) is the act's refusal, passed on to the caller as it is, nothing applied. It means the LAST want of the body's batch about a key is a put that gives a record held here another content (kind, place or body), for a kind that travels and is joined by identity: a PLAIN PUT over the record, or a delete of it followed by a put, judged alike. Its sentence tells the person what to do in its place (a new record, or a plain row for content that changes) and names the table, never the key. The same content put again (new large bytes for a row) passes with no mark; a plain row (a kind joined by its later stamp: the shape `Table`, an entity, a claim, a record in Memory's record table) put over or deleted and put again with another content passes as before and the later row stands on every machine. EVERY body's batch is judged, a verb of the core's too: if a test of the Gate or of a pack is refused with this word once the door calls it, that verb rewrites a record of a travelling kind in place, and the mend is the verb's (a kind joined by its later stamp, or a new record), never a way round the door. A row that arrives from another machine is not a body's want and is not judged here. No crate calls it today, so a body's plain delete reaches no second machine and frees no bytes there. Proved on two stand-in machines: `delete_marks_tests::a_plain_delete_reaches_a_second_machine_only_once_its_mark_is_made`, `a_record_deleted_and_put_again_with_another_content_is_refused_and_the_same_content_passes`, `a_plain_put_over_a_record_that_stands_with_another_content_is_refused_and_the_same_content_passes`, `a_plain_row_deleted_and_put_again_with_another_content_passes_and_the_later_row_stands_on_both_machines`. (2) THE STAMP of a put over a row that stands (plain rows, joined by the later stamp): "later" is the writer's recording clock (`Stamp::when`, set at `commit.rs:259`), then the machine, then the version, a hash. Two puts of one row inside one millisecond are decided by the hash, and after a clock set back the first writing is the later one: every peer keeps the old row and, sent back, it replaces the new row on its own writer with nothing set aside. So the door stamps a put over a row that stands PAST the row it replaces, whichever machine wrote that row: its moment is the greater of the recording moment and one millisecond after the moment of the row held at that key. Replica changes nothing for it and proves nothing of it; the Gate's test is two puts of one row in one millisecond, and a put after the clock went back, each standing on a second machine and on its writer after the exchange.

## Second core wave, run 2 (the mend of large bytes between machines after its second reading)

check_s: 0.88 | test_s: 3.34 | rust_lines: 12717 (from `tools/crate_seconds.sh core-replica`, run on the builders' host
beside other builds, not on the measuring machine)

- cw2-b2-1 (taken out again in run 3, cw2-b3-1) | CHOICE | heavy | Two contents under one identity written on ONE machine are that machine's row put again: the later writing stands (`merge_rows`, the arm by identity). So a record its writer deletes and puts again with another body and new bytes replaces the old row on the next machine, and the old bytes leave in that change. Two contents written on two machines are set aside as before (RP-10).
- cw2-b2-2 (gone with cw2-b2-1 in run 3) | SILENT | medium | The limit of cw2-b2-1: with THREE contents under one identity, two of one machine and one of another, the three can beat each other in a ring (the later beats the earlier of its machine; the smaller version decides between two machines), so the row that stands can depend on the order of arrival while the writer's earlier row is still held somewhere. Once no machine holds it, the rule of two machines decides. Not proved by a test; a person re-links, as for any two contents of two machines.
- cw2-b2-3 | CHOICE | heavy | An entry that is handed nothing of bytes (`receive`, `receive_with_cuts`, `take_replacement`) lands a row that names uses as a row landed before uses were named, with none bound; it answers no `Outcome::Waiting` for a row. This narrows cw2-b1-1 to `receive_with_bytes`. Why: a caller that counts an empty answer as known would drop the row unseen.
- cw2-b2-4 | CHOICE | medium | `receive_with_bytes` takes a bound for ONE unit over all its uses and refuses past it before a byte is asked; what is gathered counts with what is lacking. The bound for one use stays (`Gathering::begin`).
- cw2-b2-5 | CHOICE | medium | `piece_to_serve` judges an ask by the units the sender gives the asking machine now, handed as values with the uses named. It reads no snapshot and no Store, so no filter of the sender can be missed. The price is one pass of the sender per ask (run 3, cw2-b3-5: one row).
- cw2-b2-6 | CHOICE | light | The uses of rows are handed as values (`name_uses`: a map by row key; `BytesHere::used`: the list for the arriving row's key; `take_replacement_with`: a map), read by the Gate from the snapshot it judges on.
- cw2-b2-7 | CHOICE | light | An ask and a piece travel in the stored form (`core_rows::form`): its version byte and its one strict reader, in place of a second copy of "one version byte, then postcard".
- cw2-b2-8 | CONTRACT-GAP | medium | In a replacement the very row held stays where only its bytes lack; a row that differs and lacks bytes is still left out, and the old row at its key goes until the exchange lands the new one.

The lines for the join are in run 3's part above, whole.

## Second core wave, run 1 (large bytes travel with their row; an arriving mark takes what the kinds declare)

check_s: 0.79 | test_s: 3.19 | rust_lines: 12573 (from `tools/crate_seconds.sh core-replica`, run on the builders' host
beside other builds, not on the measuring machine)

Large bytes (`src/bytes.rs`, need G3 on a second machine; the order of the exchange is that module's first lines). The
Gate is not wired to it yet: until its sender names the uses (`name_uses`) no unit carries one and nothing changes.

- cw2-b1-1 | CHOICE | heavy | A row that uses large bytes waits until its bytes are on this machine and lands with them in one commit (`receive_with_bytes`); it never stands owing them. The Store binds a use only to bytes at hand and to a row that stands, and the design's rule for what a row needs is "a row leaves a machine with its lineage, or does not leave" (ARCH-0099 C4). The plain `receive`, which is handed nothing of bytes, lets such a row wait.
- cw2-b1-2 | CHOICE | heavy | The receiver takes the bytes from the sender also when its Store holds a file of that hash for another row: a sender that names a hash proves nothing about holding the bytes, and a hash alone opens nothing (`bind` reads only what was gathered).
- cw2-b1-13 | CHOICE | medium | What the row held at a key uses counts as here only when that row sits in the arriving row's place (which the sender may carry). Over a row of another place every named use is gathered from the sender again, so a later row that names a hash never inherits bytes of a row its sender is not given.
- cw2-b1-3 | CHOICE | medium | One handed number bounds a piece and the whole gathered for one use (`BytesBound::max_bytes`, the Gate's Setting for one staging): the whole is staged in one staging on this machine, and the stated length is refused over the bound before a byte is asked. Each side cuts by its own number.
- cw2-b1-4 | TYPE-GAP | light | A piece cannot be checked alone against the plain hash of the whole, so the check is on the whole, in working memory, before one byte reaches the Store (`Gathering`).
- cw2-b1-5 | CONTRACT-GAP | medium | A saved image over a live vault and the approval of retained rows carry no uses: a row that lands by one of them lands without its bytes, as before this run, and takes them at the next exchange with a machine that sends it (a row held as it arrives takes the uses it lacks). A fresh state lands no row without its bytes (`take_replacement_with`): such a row is left to the exchange that follows.
- cw2-b1-6 | CONTRACT-GAP | medium | A unit set aside keeps its row and not the uses it named (`SetAsideBody`): a re-link (`relink`) lands the row without bytes.
- cw2-b1-7 | TYPE-GAP | light | `CarriedRow::uses` is left out of the derived layout (format 1 stays byte for byte); `encode` and `decode` carry it in format 3. A unit written by the derived layout alone loses its uses and then fails its digest: it is set aside, never landed without bytes.
- cw2-b1-8 | CROSS-NOTION | medium | An arriving erase or delete takes what the kinds declare (need G85) through `receive` and `take_replacement_with`. The copies half (an image over a live vault, an archive, retained rows approved) still hands Memory no kinds: its facts hold a list of declarations, not the register.
- cw2-b1-9 | SILENT | light | Two marks of one row that keep different kinds: the greater name stands, in every arm of the join, so three marks in any order end in one mark.
- cw2-b1-10 | CROSS-NOTION | light | Where a mark arrives at a machine that holds a stronger mark of the row, the joined mark keeps the arriving kind, and Memory's move is still handed the arriving mark: the erase is not walked again with the kind just learned.
- cw2-b1-11 | SILENT | medium | A row that arrives over another ends the uses it does not name. A machine that holds a row without its bytes (cw2-b1-5) and rewrites it in place sends a later row that names none; the receiver cannot tell "dropped" from "never had" and ends the uses it held. Closing cw2-b1-5 closes it.
- cw2-b1-12 | CROSS-NOTION | medium | `with_delete_marks` is called by no crate yet: a body's plain delete of a pack's row writes no mark and does not travel (seen in the Gate's walk, note cw2-g3-7), so the bytes of such a row stay on the second machine until the Gate's commit door calls it.

## Core wave, run 5 (an arrived vector through Memory's move; rosters out of the compare; a signed pick; a body's delete travels)

check_s: 0.47 | test_s: 8.11 | rust_lines: 11002 (from `tools/crate_seconds.sh core-replica`, run on the build
machine beside other builds, not on the measuring machine)

cw5-1 | CROSS-NOTION | heavy | A vector entry that lands (`receive::take_row`, both landing paths) joins Memory's `index::vector_arrived_over` on the row held before: the node of the old space leaves its graph and the fill of the new one is owed. Test: `receive_vector_tests.rs`.
cw5-2 | CONTRACT-GAP | medium | `receive::roster_made_here` is the one list of rosters: the receive's door refuses them and the point, the compare and the hand-over leave them out, though Scope declares their kinds to travel. Test: `the_compare_leaves_out_the_rosters_each_machine_makes_from_counted_acts`.
cw5-3 | CONTRACT-GAP | medium | A pick made while the old home is away carries the picked machine's signed word on its id (two machines, moment) and its compare (`HandOverRecord::picked_by_to`, `PURPOSE_PICKED`); an arriving pick is taken only with it. Machine's part keeps no moment of its pick, so the pick's moment is the picked machine's word, not the counted act's. Test: `a_pick_that_arrives_is_taken_only_with_the_picked_machines_word_on_its_moment_and_compare`.
cw5-4 | CONTRACT-GAP | light | `copies::arriving_handover_holds` takes the held record as a value; the receive reads it.
cw5-5 | CROSS-NOTION | medium | `with_delete_marks(view, kinds, batch, at)` joins Replica's delete mark to every plain delete of a travelling row in a body's batch (Memory's tables and marks left to their own moves). Until the Gate's commit door calls it, a body's delete (Run's owed outcome among them) does not travel (the door's call is `deletes_that_travel` since cdt-1). Tests: `delete_marks_tests.rs`.

## Core wave, run 4 (a record of a hand-over lands only as its next proved state; one door for every way in)

check_s: 0.61 | test_s: 4.20 | rust_lines: 10742 (from `tools/crate_seconds.sh core-replica`, run on the build
machine beside other builds, not on the measuring machine)

- A record of a hand-over that arrives as a row (card T26) passes `copies::arriving_handover_holds`: it is taken only as a
  later state of the record held here, by `HOME_LIFE`, and each step between carries its signed word (sealed: the old
  home's seal over the id, the compare and the image; left: the old home's word; adopted or cancel taken: the next home's
  word; a pick: Machine's part names the picked machine as the home). A record that differs from the held one at the same
  step, names another offer under the same key, or lacks a word is refused. Several steps at once are taken when each is
  proved: a peer sends a row as it stands, not each version it had. A cancel the old home made before its offer left has
  no word and stays on that machine. Proved by `in_every_order_of_arrival_a_hand_over_row_is_taken_only_as_its_next_proved_state`
  (every order, each record twice, every forged record against every state held: never two machines that serve).
- One door, `receive::may_land`, on every way a row lands (a row, a row that travels with it, a catalogue row) and every
  peer's mark: a roster row is refused, a record of a hand-over must prove its steps, and no peer's mark removes either.
  One merge of an arrival, `receive::merge_arrival`, on the same three ways. Tests in `receive_door_tests.rs`.
- The compare leaves out exactly the local kinds the Gate hands in (`point_at_home_leaving_out`,
  `compare_with_home_leaving_out`, `HandOverOnCompare::local`; card T21); the old calls stay and hand an empty list.
- One check of a machine's signed word (`copies::home::signed_by`, with its purpose) for the compare and the hand-over. A
  cancel on the old home stands on the sealed record it holds, never on the caller's copy.

## Core wave, run 3 (a cancel the next home decides, receipts that travel compared, rosters never taken from a row)

check_s: 0.53 | test_s: 2.21 | rust_lines: 10375 (from `tools/crate_seconds.sh core-replica`, run on the build
machine beside other builds, not on the measuring machine)

What changed, in one place each:
- The cancel of a hand-over (card T26, `copies::home`). The next home decides between "adopted" and "cancel taken", and
  the old home only relays: it stays frozen until it holds the next home's signed word. Four steps, each one batch:
  `offer_leaves` (the old home signs that the sealed offer leaves, before the image is given out; `adopt` takes only an
  offer that carries this word, so while the old home's record lacks it no machine was ever able to adopt);
  `cancel_handover` (the old home's own write, only while the offer never left); `take_cancel` (the next home, not yet
  adopted, writes "cancel taken" under its signature, and from then on refuses the offer); `cancel_taken` (the old home
  checks that signature against Machine's record and serves again). `HandOverRecord` carries the two words as optional
  fields. The property has its own test, `copies/tests/handover_orders.rs`: from every shape the two copies can reach,
  every step is tried, so every order of the six steps, each any number of times, is covered; never two machines that
  do home work. With the check in `cancel_handover` taken out, the test fails at "leave, cancel on A, arrive, adopt".
- The compare leaves out no kind by name. `compared` reads the declarations the Gate hands in: a receipt that travels is
  compared, and a receipt of an arrival is left out when its kind is declared to stay on one machine (card T21,
  `gate.receipt_of_arrival`). `LEFT_OUT_OF_THE_COMPARE` and its mark `TRIAL[join-t21-arrival-kind]` are gone.
- The record of a hand-over travels as a row. In the receive the record that has gone further stands (sealed, then
  sealed and left, then decided), whatever the two machines' clocks say (`copies::home::handover_that_stands`): a
  machine that took the cancel never holds the offer as open again because a stale "sealed" row arrived after.
- A roster (a room's, a private thread's) is never taken from a row that arrives: `receive` refuses a row of either
  table with `replica.local_authority`, neither installing nor merging it. Every machine makes its rosters from counted
  acts by Scope's signed fold. The two union rules of `merge` are gone with their code.
- A row set aside again for another reason: the record takes the reason of the last pass (`receive::put_aside`).
- `judge_compare_as_held_now`: the judgement of a compare with the copy's level in force and its Grant's reach as the
  Gate reads them now, beside `judge_compare` (which reads the holding row, else Machine's uncapped record).
- `copies::purposes` lists every purpose of the part: the row's travelling version, the legal copy's binding, and the
  two new words of a hand-over were missing or new.

Points, in the fixed form:
- b16-3-1 | CROSS-NOTION | heavy | until the Gate folds Scope's four act kinds into the roster tables, a roster made on one machine reaches no other: Replica no longer carries it in
- b16-3-2 | CONTRACT-GAP | heavy | until the Gate writes receipts of arrivals under a kind declared to stay on one machine, a home that took anything in lists them, and no copy compares as full with it
- b16-3-3 | CONTRACT-GAP | medium | a record of a hand-over that arrives as a row is taken by how far it has gone and is not checked against the signatures it carries: `cancel_taken` and `adopt` check them, the receive does not, so a machine in the vault can still send a forged "decided" record (before this run: by a later stamp)
- b16-3-4 | SILENT | light | the old home keeps no row "cancel asked": the cancel is durable on the next home alone, and the Gate sends it until it holds an answer
- b16-3-5 | CONTRACT-GAP | light | `behind::units_for_peer` still lists rows of the two roster tables as structure; the receiver refuses them

Old-fix properties touched by this run (the table of run 2 below stands for the rest): RP28 and RP9 are held by
`a_cancel_before_the_adopt_shuts_b_out_and_a_serves_again`, `rp_9_the_old_home_freezes_before_anything_is_sent_and_the_new_one_waits_for_adoption`
and `in_every_order_of_offer_adopt_cancel_and_their_arrivals_never_two_homes_serve` and
`a_decided_hand_over_never_goes_back_to_sealed_on_a_stale_row_whatever_the_clocks_say`; RP30 also by
`a_copy_that_lacks_a_receipt_that_travels_is_not_full`; RP11 (the set-aside record) also by
`a_row_set_aside_again_for_another_reason_names_the_new_reason`; RP2 holds for rows and marks, and a roster is no
longer part of it (`a_roster_row_that_arrives_is_neither_installed_nor_merged`).

## Core wave, run 2 (the second reader's findings on card T26, and the ports)

check_s: 0.53 | test_s: 1.94 | rust_lines: 9988 (from `tools/crate_seconds.sh core-replica`, run on the build
machine beside other builds, not on the measuring machine)

What changed, in one place each:
- The judgement of a compare reads the copy's level from its holding row, else from Machine's record of it.
- The compare (`copies::home`): a row is listed by what travels of it (`travelling_version`): a signed act by its own id,
  any other row by its kind, place and body, never by the stamp a machine gave it (`Row::version` holds the stamp, and a
  machine stamps an arriving act with its own commit). `LEFT_OUT_OF_THE_COMPARE` left out the Gate's receipts by name
  (run 3: gone; the kind's declaration decides). The home countersigns only a record of its own point,
  its time included. A pick while the home is away stands only on the last compare the picked copy keeps.
- `adopt` and `cancel_handover` judge the hand-over's record this copy holds, not the one handed in: the first sealed offer
  is refused once the cancel landed, and a cancel is not made twice. (Run 3: the next home decides a cancel; see above.)
- The sealed copy for a legal order is sealed for the Owner alone (`SealForOwner`, Secret's seal over the Owner's
  receiving key), bound to the order and the source copy (`legal_copy_binding`).
- A unit set aside is kept once: sent again, it writes nothing (`receive::put_aside`).

Points, in the fixed form:
- b16-2-1 (closed in run 3 on Replica's side, see b16-3-2) | CONTRACT-GAP | heavy | `LEFT_OUT_OF_THE_COMPARE` (`TRIAL[join-t21-arrival-kind]`) leaves out every `gate.receipt` row, the receipts of calls with those of arrivals, because Replica cannot read the Gate's receipt; it empties when the Gate gives arrivals the local kind `gate.receipt_of_arrival`
- b16-2-2 | CROSS-NOTION | heavy | Secret's `seal_for_machine` and `Keystore::open_sealed_for_this_machine` (hand-in b05-1) are not in this tree: `SealForMachine`, `OpenSealedHere` and the new `SealForOwner` stay traits the Gate implements; Secret's seal answers an `Envelope`, which the Gate writes to bytes
- b16-2-3 | TYPE-GAP | medium | the hand-over image still carries every row (`TRIAL[seam-with-the-home]`, SEAM-1); adopting it restores Secret's custody rows by `OverLive::Live`, so a custody row the next home lacks is not taken: a custody transfer step is Secret's (second reader, `image.rs:384`)
- b16-2-4 | SILENT | light | a set-aside unit sent again gives `Outcome::SetAside` with an empty batch; the Gate commits nothing for it
- b16-2-5 | CONTRACT-GAP | medium | RP19 (old FIX 10872) is open: Memory hands a sealed row in at the sealed band only the Owner's scope reaches (`core-memory/src/lineage.rs`), while `behind::units_for_peer` sends such a row, with its lineage, to any peer its Grant admits; whether a sealed row goes only to the Owner's own machines is the lead's word

The FIX check of the PORT pieces (old paths at fc850abbb26; a mark `PORTED FROM` stands where a rule is kept):
- chunks (`sync/chunks.rs`, `chunks/`): FIX 8860, 8183, 145 kept at `path::Port` (any count and size, in order; test
  `an_exchange_of_any_count_and_size_goes_whole_and_in_order`). FIX 8864, 4937, 2897, 4939 are of large objects, which
  are the Store's blobs and do not travel as units yet (store-10): they wait for that door.
- the quarantine (`sync/quarantine/`): FIX 2691 kept at `receive::put_aside` (test
  `a_unit_set_aside_and_sent_again_is_kept_once_and_not_written_again`); the record keeps the unit whole for a person, not
  a hash (RP11). FIX 10161 (a tombstone's scope outlives the row) is Memory's erase. The retry markers fall away with the
  CRDT windows.
- the window (`window_rows.rs`, `origin_positions.rs`, `carrier.rs`, `carrier_parts.rs`): the position per peer is
  Replica's own row (`replica.peer`, marked in `lib.rs`). FIX 8880 (RP18) and 4748, 12442, 11111, 22217, 3374 (RP29) are
  the host driver's. Windows and positions of another vault fall away (ARCH-0093; no door between vaults).
- the path between machines (`peer_route.rs`, FIX 4748 in all 12 notes): marked at `path::Port`. Kept: machines of the
  vault sync with each other while the home is off and converge (`rp_2_*`, `rp_6_*`). The home-down time, the probe, its
  timeout and the order of peers are the host driver's. "Peer relays" (a peer serves no home-only relay) has no relay in
  the core. "Serve only on a settled fold" is the Gate's. "State-only export" is not this design (units travel; a machine
  behind an erase gets a fresh state). "Install only a copy that holds all": held another way, `take_replacement` keeps
  this machine's writes (`rp_14_a_write_that_gives_way_*`). "Both ends write a receipt": the Gate's (card T21).
- the machine history (`machine_history.rs`, FIX 3820, 4293, 4385, 3821, 4384, 4901): a machine's claim is a signed act of
  the vault's log; an act whose parents this copy lacks waits held aside in Vault's log and is sent again by the machine
  that holds it (`rp_5_sync_carries_signed_acts_and_judges_nothing_about_standing`). A debt that retires, pins per vault
  and another vault's claims fall away: no second store, no door between vaults (MA14).
- the legal hold as a sealed clone (`oneiron-crypto/src/legal_clone.rs`, `deletion/legal_hold/clone/`): FIX 13863 and the
  public-recipient seal kept at `copies::legal` (test `a_legal_copy_is_sealed_for_the_owner_alone_and_never_comes_back_in`),
  the recipient the Owner by his ruling. FIX 13866, 13867, 21898 (the host's live capture, its outbox and drain) fall away.
- the merge's documents (`sync/documents/`, 37 notes, 17 FIX numbers): 10872 (x6), RP19, open (b16-2-5). 12789 (x4) and
  5999: a send is made from the Grant as it stands (`units_for_peer`; `rp_6_*`), and a unit that waited on the way is
  judged by the sender's Grant when it arrives (`a_unit_that_waited_on_the_way_is_judged_by_the_senders_grant_when_it_arrives`). 3819: the state and its seal in one write (`Restored::batch`, `receive`).
  2458 (x4), 8871 (x2), 8873, 8861, 3553 (x5), 10598, 7783, 6204: a document's text and edits are the outside crate Loro
  (ARCH-0023b); kept here only that an arriving edit indexes its entity in either order
  (`an_arriving_document_edit_indexes_its_entity_in_either_order`). 8874, 10159: only an authorized purge drops history,
  the Owner compacts: the erase and Memory's purge (`a_replayed_purge_under_a_hold_is_refused`). 7608 (x3), 2375, 2401:
  a repo item's copy lineage and the NOTE envelope are a pack's; they fall away from the core.

The old-fix properties of brief 16 (each held by a named test, or why it fell away):
- RP1: `an_exchange_of_any_count_and_size_goes_whole_and_in_order`.
- RP2: `a_changed_byte_in_any_file_lands_nothing`; `a_legal_copy_is_sealed_for_the_owner_alone_and_never_comes_back_in`.
- RP3: `rp_2_the_same_units_in_any_order_and_twice_give_the_same_rows_and_marks`, `the_first_proof_rows_derived_on_the_receiving_machine_go_with_the_erase`; remapping falls away (no door between vaults).
- RP4: `rp_1_an_arriving_row_is_checked_for_form_and_not_for_content`. RP31: `rp_5_sync_carries_signed_acts_and_judges_nothing_about_standing`.
- RP5: `rp_2_*`. RP6: `rp_3_a_hard_delete_outranks_any_later_change_that_arrives`, `rp_3_a_delete_mark_for_a_row_the_engine_protects_is_kept_as_evidence`.
- RP7: `rp_4_a_machine_behind_an_erase_gets_a_fresh_state_and_never_what_was_erased`, `a_restore_over_a_live_vault_takes_content_keeps_live_*`.
- RP8: `rp_6_a_machine_is_sent_only_what_its_grant_admits`, `each_of_the_six_residence_levels_is_sent_what_the_page_says_it_holds`, `a_unit_that_waited_on_the_way_is_judged_by_the_senders_grant_when_it_arrives`.
- RP9: `rp_7_dropping_a_local_copy_is_never_a_delete`.
- RP10: `the_home_goes_from_a_to_b_and_back`, `rp_9_the_old_home_freezes_*`, `the_old_mark_path_still_refuses_a_forged_mark_a_lacking_copy_and_a_second_hand_over`.
- RP11: `rp_10_two_payloads_under_one_identity_are_set_aside_and_never_merged`, `a_unit_set_aside_and_sent_again_is_kept_once_and_not_written_again`.
- RP12: `rp_12_a_restored_copy_that_has_not_joined_sends_nothing_and_confirms_no_erase`; local choices stay local: `the_home_goes_from_a_to_b_and_back` (the next home takes no choice of the old home's install), `rp_16_a_copy_landed_in_an_empty_place_brings_no_choice_of_one_install`, `two_copies_in_step_are_each_full_after_both_took_rows_in`.
- RP13: `a_restore_over_a_live_vault_takes_content_keeps_live_*`. RP16: `a_restore_over_a_live_vault_with_a_refuse_kind_that_differs_writes_nothing`, `a_restore_hands_the_known_zones_to_schedules_rebase_and_an_unknown_zone_refuses_the_whole` (the restore lands and the job is due at its next time).
- RP14: `rp14_work_waits_for_its_exact_prerequisite_and_independent_work_goes_on`. RP28: `a_cancel_before_the_adopt_shuts_b_out_and_a_serves_again`.
- RP15: `an_arriving_row_of_an_indexed_kind_is_indexed_in_the_same_commit`; clearing the work is the Gate's tick.
- RP17: `the_path_is_a_port_and_a_retry_is_a_due_row_of_the_schedule`.
- RP18, RP27, RP29: the host driver's (memory before assembly, scheduling across pages and reconnections, credentials only on a protected route); no transport in the core.
- RP19: open (b16-2-5); no test written on a guess.
- RP20: `rp20_a_whole_state_and_its_increments_give_the_same_rows`.
- RP21: `rp_13_a_removed_machine_is_believed_only_up_to_the_point_its_remover_saw`, `rp_13_the_cut_of_a_removed_machine_by_the_log_s_ancestry_and_by_a_moment`.
- RP22: Vault's log (an act lands only after its parents); no Replica test.
- RP23, RP25: `an_archive_taken_out_and_brought_into_an_empty_store_gives_the_same_rows`.
- RP24, RP26: held by the types (an image is read from one `WholeView`; a status read takes a view and returns a value).
- RP30: `two_copies_with_the_same_travelling_rows_compare_alike_whatever_their_stamps`.
- ME20 (named by the brief's piece "sealed legal hold is not an import source", outside its table): `a_legal_copy_is_sealed_for_the_owner_alone_and_never_comes_back_in` (the sealed bytes read as no image, so no way back in restores them into a live vault).
- MA14 (named by the brief's piece "what each machine holds, kept as history", outside its table): Machine's property and a host detail (an endpoint lookup that attributes dial receipts); the machine history itself fell away into Vault's log, no second store; no Replica test.

## Core wave, run 1 (card T26 and the joins of the move)

check_s: 0.37 | test_s: 1.49 | rust_lines: 9578 (from `tools/crate_seconds.sh core-replica`, run on the build
machine beside other builds, not on the measuring machine)

What changed, in one place each:
- The record of the compare (card T26, "What full is") in place of the full-copy mark's table prints: `copies::home`
  `point_at_home` (the frozen home lists id and version of every row of a kind that travels), `compare_with_home` (the copy
  holds each at that version and signs; it may hold more), `countersign_compare` (the home signs too), `judge_compare`,
  `keep_compare` and `last_compare` (each machine keeps its own proof, kind `replica.compare_with_home`, stays on one
  machine). Rows are compared by id and version, never by stored bytes, so a receipt of an arrival (card T21: a kind that
  stays on one machine) is no part of it.
- `hand_over_on_compare` takes the record and Secret's seal for the next home (`SealForMachine`), and refuses when the home
  holds other rows than it listed. `adopt` opens with this machine's keystore (`OpenSealedHere`). `pick_another` is judged
  on the picked copy's last compare: full as of it. `export_fullness` answers `Fullness::FullAsOf(Compared)` for a copy that
  is not the home, and the manifest names the point (`full_as_of`).
- A restore and a bringing in hand Schedule's rebase the zone rules this machine knows (`RestoreFacts.zones`,
  `bring_in_with_zones`); a zone not known refuses the whole with Schedule's word, nothing written.
- The bodies of Replica's own kinds are in the stored form (`Draft::in_form`, `Row::read_in_form`), one reader per kind,
  through `crate::draft_in_form`, the delete mark among them. Positional still: the copy state (a test of the Gate writes it by hand).

Points, in the fixed form:
- b16-1 | CONTRACT-GAP | heavy | the full-copy mark, its table prints and the old `hand_over` stay only for the Gate's present `hand_over_step` and the walk's item 4 (`TRIAL[join-t26-gate]`); they go in one cut when the Gate runs the compare
- b16-2 | CROSS-NOTION | heavy | Secret's seal for a machine's key and its open are traits Replica names (`SealForMachine`, `OpenSealedHere`, `TRIAL[join-secret-seal]`); the Gate implements them on Secret's key-agreement suite
- b16-3 | TYPE-GAP | medium | `KindDecl` has no class "with the home", so the hand-over image carries every row and the restore's `OverLive` classes decide (`TRIAL[seam-with-the-home]`, a seam request)
- b16-4 | CROSS-NOTION | medium | the Gate's three callers of `bring_in` hand no zone rules yet (`TRIAL[join-civil]`): an archive holding a wall-time job is refused as a whole until they call `bring_in_with_zones`
- b16-5 | SILENT | light | the hand-over's commit expects only the record absent; that the home did not move between the compare and the commit rests on the listing check inside the same read
- b16-6 | SILENT | light | with Secret's seal the image's key is fresh inside the sealed bytes; card T27's "the old home retires the image's key" has nothing to retire on this side until Secret keeps such a key
- b16-7 | DOCS-DIFFER | light | `home_work_allowed`: a copy that holds the record of a pick made while it was away has met the new home, so only the pick serves (card T26, "until the two meet")
- b16-8 | CONTRACT-GAP | light | the copy state is still positional: core-gate `tick/tests.rs` writes it with `Draft::of` (`TRIAL[join-copy-state-form]`)

Resolved: `TRIAL[replica-copies-10]` (the record of the compare is the fact that proves a copy full), `TRIAL[replica-copies-12]`
(a pick while the home is away is judged on the pick's last compare with it), `TRIAL[replica-29]` ("full as of").

Old-fix properties held here: RP-8 (`copies::tests::rp_8_only_a_full_copy_becomes_the_home_machine_and_no_key_moves`,
`two_copies_in_step_are_each_full_after_both_took_rows_in`); RP-9 and RP-10 (`rp_9_the_old_home_freezes_before_anything_is_sent_and_the_new_one_waits_for_adoption`,
`a_cancel_before_the_adopt_shuts_b_out_and_a_serves_again`, `the_home_goes_from_a_to_b_and_back`); RP-14 for the home
(`a_pick_while_a_is_away_is_full_as_of_the_last_compare_and_then_the_two_meet`); RP-11
(`tests_third_pass::whether_this_copy_may_give_a_whole_archive_is_judged_from_replicas_values`). The door of the zones: `a_restore_hands_the_known_zones_to_schedules_rebase_and_an_unknown_zone_refuses_the_whole`.

## Third pass (wave 6): what the notions above and beside Replica asked for

No public name or signature changed or went: the Gate is joined against them now. Every item is an addition or a switch of
insides, asked for by the id named. Behaviour changed on purpose is said under each item and gathered under "What changed for
callers". The scratch check of item 1 is under it.

### What was switched, and what was added, in the order asked

1. **An arriving erase and delete are Memory's moves** (Memory's third pass, its list of Replica's code; replica-18 gone,
   replica-4 closed, memory-20).
   - `receive.rs::take_mark`: everything after the hold check on the marked row is one call,
     `core_memory::erase_arrived` / `delete_arrived` with `MarkLanding::ByCaller` (`reach::memory_mark_arrived`). Replica
     still lands the mark row itself (the sender's stamp, the stronger-mark merge). On `Arrived::reach` and `sealed` the
     whole unit is refused when a row is under a hold (`replica.purge_under_hold`) or must stay (`replica.row_protected`;
     Memory's reach names only Memory's rows, so this never meets one). `Arrived::retire` becomes `Then::RetireKeys`.
     Replica's own delete mark still takes its one row through `Removal`.
   - Many marks in ONE batch (a replacement, an image over a live vault, retained rows approved): `reach::MarkChain`. Each
     of Memory's calls keeps its own index upkeep, so each is worked out over a pending view that holds what the marks
     before it wrote; the counts chain through the one commit. The plain removals of the way in run last, over the same
     view. Memory's writes over a mark row the caller lands itself are dropped (they were `Removal::mark_given`).
     `behind.rs::take_replacement` and `copies/archive.rs::take_mark_of_copy` use it.
   - `unit::marked_by` reads `core_memory::row_of_mark_key` for Memory's table; `holding::carry_erase` reads
     `row_of_erase_marker`; `merge::AnyMark::strength` is `Mark::strength`; `merge::stage_rank` went for
     `PresenceState::erase_order`.
   - Gone: `reach::local_reach`, `LocalReach`, `Removal::mark`, `Removal::reach_of`, `Removal::mark_given`. Kept:
     `Removal` (Replica's own rows, an eviction, `mark_delete`) and `Removal::seal` for a redaction that arrives as a row,
     since Memory gives no move for it (`reach::redaction_reach`; TRIAL[replica-23]).
   - **The confirmation moved** (memory-20). Where Memory's batch took bytes out here it owes
     `memory.erase.sweep_arrived`; this machine then confirms only after that sweep: Memory's `sweep_step` answers
     `confirm_here`, and the Gate's tick calls `core_replica::confirm_here`. Where nothing was held here there is nothing to
     sweep, and the confirmation is written in the arriving commit as before. A copy that has not joined never confirms.
   - `machine_writer(machine, at)`: the `WriteContext` of a machine's own fold, `WriterClass::Machine` (gate-g7r-5 handed
     `Outside`). `holder_facts(view, asked, removed)`: Memory's `HolderFacts` from the carrier's record, for `carry_step`.
     `next_memory_confirmation` is kept as it was.
   - `index_arrived_many` is not used: the one way in that still owes `replica.index_arrival` per row is the replacement,
     whose fixed signature takes no table of kinds (TRIAL[replica-13], text changed). The image and the archive still owe
     `replica.index_owed`; they could index in the same commit now (they hold the kinds), left for a pass that may change
     what the Gate drains.
   - Tests: three tests that asserted the confirmation in the arriving commit (`the_first_proof_an_erased_row_never_comes_back_on_two_machines_not_alike`,
     both `the_first_proof_rows_derived_on_the_receiving_machine_*`) now assert that it comes after the sweep; the harness has
     `Copy::sweep_arrived` (the Gate's tick over the marker through Memory's `sweep_step`, the Store compacted when asked).
     New: `memory_20_a_machine_that_held_the_bytes_confirms_after_its_sweep_and_one_that_held_none_at_once`.
   - **Scratch check, as asked.** With Memory's reach switched off in a scratch run (the arriving mark took only its own row;
     Memory's batch was dropped but for its markers), five tests failed: `the_first_proof_rows_derived_on_the_receiving_machine_go_with_the_erase`,
     `..._go_also_when_it_does_not_know_the_kind`, `a_delete_that_arrives_takes_the_parts_written_here_and_a_retention_drop_seals_what_was_derived_here`,
     `a_replacement_takes_out_what_was_derived_here_from_an_erased_row_and_keeps_no_copy_of_it`,
     `marks_an_archive_brings_back_keep_their_strength_when_the_live_part_sends_them`. The file was restored and all pass.
2. **One power for holding** (gate-j3-1, gate-g7r-8; replica-9 closed). `Carriage::of` reads `POWER_HOLD` =
   `core_machine::powers::HOLD` (`machine.hold`, what pairing gives). `POWER_CARRY` (`replica.carry`) stays declared and is
   read nowhere: a stored name keeps its spelling, and nothing gives it. `Carriage::is_whole_vault` added. A narrowing that
   takes the power away stays an exception, so the Gate's `carriage_of` (which drops a narrowed Grant whole) can be
   `Carriage::of`. Test: `carriage_reads_machine_hold_and_replica_carry_is_no_longer_read`.
3. **The jobs may be taken again** (gate-j2-1; step 3, 1.14; C12). Replica has one job, `replica.retry_exchange`
   (`path::retry_exchange_job()`, armed and declared alike). Why: a firing sends this machine's units to one peer, a
   machine of the vault, and writes nothing else; fired again after a lost end, it sends the same units, and the peer takes
   a unit twice as once (RP-2). Nothing leaves to anyone outside the vault's machines. It runs on every machine, so C12's
   rule for a job wanted once does not bind it. Test: `replicas_jobs_are_declared_may_be_taken_again_and_keep_the_schedules_rules`.
4. **The name clash.** `carry_progress` is the carrier's record (whom it waits for, who confirmed); `erase_progress` is its
   deprecated alias and calls it; Memory's `core_memory::erase_progress` is the erase's stage. `CarryProgress` is exported.
   Test: `carry_progress_is_the_name_and_erase_progress_is_its_alias`.
5. **What `receive` and `units_for_peer` needed that nothing handed** (G7-receive).
   - (a) g7r-11. A new row, `replica.follows` (`Follows`: the machine, the worlds it follows, the start of its window, what
     it opened, when it said so), one per machine, at the vault's place, travels. Moves: `say_follows` (the whole row) and
     `say_opened` (adds what it opened); `follows_of` reads it. Who may write it: the machine itself (`say_follows` refuses
     another machine's row, `replica.not_own_follows`; `receive` refuses an arriving row whose key, body and stamp do not
     name one machine). What bounds it: its Grant (`say_follows` refuses a world its Grant does not admit; every sender
     checks the carriage before the level, RP-6) and its level in force (the Gate's `PeerWants::level`). `units_for_peer`
     joins the row with `PeerWants` (a handed value wins, sets join); `PeerWants` is unchanged. `Follows::seeds()` gives the
     entities it opened as seeds for `predict`. What each level is sent is the table below; the second pass's rules changed
     with it (see "What changed for callers"). Tests: `each_of_the_six_residence_levels_is_sent_what_the_page_says_it_holds`
     (every row of `RESIDENCE_LEVELS`, and the Grant bound), `a_machine_says_only_what_it_follows_itself_and_only_inside_its_grant`.
   - (b) g7r-9. `pub fn protected_tables() -> Vec<Name>` and `PROTECTED_TABLES` (each with its reason): `vault.act`,
     `gate.receipt`, `project.revision`, from RP-3's sentence ("the authority log, receipts, a project's signed revisions
     and their kin") and PJ-7. `KindDecl` has no field for it, so the list is Replica's, by the stored names (Gate and
     Project sit above Replica). TRIAL[replica-26] for "their kin". Test:
     `the_protected_tables_are_the_log_the_receipts_and_a_projects_revisions_each_with_its_reason`.
   - (c) replica-7, g7r-10. `RemovalCut::{Moment, Seen}` and `receive_with_cuts(view, unit, handed, cuts)` beside
     `receive`: `Seen` is the Gate's verdict from the log's ancestry, the set of bases (a row's `Stamp::basis`) of the
     writes the removing act has in its past; a removed machine's row is believed only when its basis is in it, and an
     empty set believes nothing. `receive` reads the moment of `Handed::removed_through` as before. Test:
     `rp_13_the_cut_of_a_removed_machine_by_the_log_s_ancestry_and_by_a_moment`. What the Gate must work out for `Seen`: a
     stamp's basis is the id of the receipt of the write, not an act, so the set is of receipts whose acts and Grants lie in
     the removing act's past.
6. **A restore over a live vault: ME-9 against RP-3** (replica-19). The two sentences, as step 3 has them:
   - RP-3: "A hard delete outranks any later change that arrives, and its mark is kept for good. The exception is a row the
     engine protects (...): a delete mark for it is refused."
   - ME-9: "Archive is never erase, and delete is never erase: a deleted row can come back from a backup while the backup is
     kept; an erased one cannot."
   - The case that divides them: a row deleted on the live vault AFTER a backup that holds it was taken, then that backup is
     restored over the live vault. RP-3: the restore is a later change that arrives; the delete outranks it; the row stays
     out and its mark stays. ME-9: the row comes back from the backup.
   - The switch: `reach::DELETED_SINCE_THE_COPY`, one `pub const` marked `// TRIAL[replica-19]`, of
     `DeletedSinceTheCopy::{StaysDeleted, ComesBack}`; built `StaysDeleted` (RP-3). Every restore over a live vault reads it
     (`copies::restore_over_live`, and so the hand-over's adoption); the owner's ruling is that one line. Under `ComesBack`
     the row lands and this machine's delete marks of it (Memory's and Replica's) are lifted in the same batch, so it reads
     and is sent again; an erase keeps it out under both readings. What `ComesBack` costs: every peer still holds its mark,
     refuses the row and sends the mark back, which takes the row out again here: ME-9's reading holds over a live vault
     only until the next exchange, unless a mark can be lifted vault-wide (no rule says who may lift one). Under both
     readings someone else's archive is no backup: a delete keeps its row out of an approval of retained rows.
   - Tests: `replica_19_under_rp_3_a_row_deleted_since_the_image_stays_deleted_and_its_mark_stays`,
     `replica_19_under_me_9_a_row_deleted_since_the_image_comes_back_and_its_mark_is_lifted`,
     `replica_19_the_restore_over_a_live_vault_follows_the_one_switch`.
7. **The archive, its files and secrets** (gate-j1-7 to j1-9).
   - `copies::export_fullness(view, machines, me, level, carries) -> Fullness`: not joined, no; the home, yes ("Only the home
     machine keeps everything"); the one machine of a vault with no other machine in, yes; any other machine, yes only at
     the full-copy level with a Grant of the whole vault unnarrowed and its copy against the home "caught up" (RP-11).
     TRIAL[replica-29]. Test: `whether_this_copy_may_give_a_whole_archive_is_judged_from_replicas_values`.
   - Files: `copies::attached_files(&BTreeMap<BlobHash, Vec<u8>>)` (the bytes the Gate read by hash); a pair whose bytes are
     not the file of its hash is not carried and is listed as missing (`take_out` checks the same: before, such a pair made
     an archive that failed its own verify). Brought back: `BroughtIn::files_to_stage()` (the owner's own archive only) and
     `BroughtIn::into_change_with_files(stamp)`, which adds one `Op::UseBlob` per file, a step a batch cannot say. The Gate
     stages each file (`WriteHandle::stage_blob`) and applies that change. TRIAL[replica-28].
   - Secrets stay values handed in (`TakeOut::secrets`) and handed back (`BroughtIn::secrets`), and now each comes back with
     the custody record the archive carried for it (`BroughtIn::custody`: place, bindings, placement, paid).
   - **What Secret must give.** For his export: Secret's one door that opens a value is `reveal` then `hand_reveal`, and
     the bytes come only after the reveal's record is committed (SE-1). The export can be built with it as two commits: first
     every reveal (one receipt each, `RevealBasis::OwnerYes` of the owner's act), then `hand_reveal` each against that
     commit's proof, then `take_out` and its record. `take_out` is pure and needs nothing more. A one-commit export needs a
     bulk door of Secret that opens the owner's values for his own export and hands the bytes after the commit. For his
     import: `custody::put` makes a fresh id (`SecretId::of(fresh_bytes32)`), so a secret brought back would be kept under
     a new id and every row naming the old id would name nothing. Secret must give a put that keeps the id the archive
     carries (refused when that id is kept here already), with the place, bindings, placement and paid flag of the record
     now handed back. The record's sealed versions are of the old keystore and are not used.
   - Test: `an_archive_carries_the_files_handed_in_and_brings_them_back_and_each_secret_with_its_custody_record` (the file
     staged, its use committed, the Store reads it back; someone else's archive brings no file).

### The residence levels: what each is sent (`RESIDENCE_LEVELS`, `behind::level_holds`)

Every level but thin also gets the authority log, the catalogue, Replica's rows at the vault's place, and the marks of every
world its Grant touches. Everything is inside its Grant. "The base" is the structure (every row of a core notion's table,
the core's stand-in for "the root document"), the thin index of its window (an entity written since the window's start,
without its parts) and every row it opened, an entity with its parts.

| # | Level | Is sent | The page | Not said, built in its place (trial point) |
|---|---|---|---|---|
| 1 | thin | nothing | ARCH-0068 `#sync-kinds`: "A client may instead be thin: no local vault, querying a serving node over the wire" | CROSS-ARCH-0024 names it only; its meaning is on a page of repo custody |
| 2 | shallow (default) | the base | ARCH-0023b `#partial-sync`: "the root document and a thin index of the current windows: what exists, titles and times" | how far back "the current windows" reach; what a thin index entry holds (the core has none: an entity row is sent whole, a record or claim not at all; replica-27) |
| 3 | follow worlds | the base and every row of each followed world | `#partial-sync`: "a device follows only the projects it picks"; "follow fully" per world | whether a followed world brings its whole history; built: all of it |
| 4 | recent N months | the base and every row written since the window's start | `#my-network` item 02: the name; "extends OF-534 along the world and month windows" | what N is, who sets it, and which moment counts; built: the start the machine says, against the recording moment (replica-24) |
| 5 | predicted | the base and the rows predicted for it (handed in) | ARCH-0023b `#predicted-residence`: the home's PPR over the admitted worlds picks windows and entity documents | the core has no window documents, so the budget of 32 windows counts nothing; the touch log is the machine's word of what it opened |
| 6 | full copy | every row its Grant admits | `#my-network` item 04: "a live backup and a standby home. Only a full copy can become home" | nothing |

Second pass, against this: shallow sent the structure and every content row written since the window (now the base only);
follow worlds sent the followed worlds only, with no structure (now the base too); recent months with no window sent
everything (now the base only); a pack's own table was structure (now content); Memory's index rows were structure (now
content: the receiver indexes what arrives, in the arriving commit).

### New TRIAL points of this pass (`rg 'TRIAL\[replica-2[3-9]'`)

- **replica-23** (`reach.rs`, `Removal::seal`). Memory gives no move for a redaction that arrives as a row ("nobody asked"),
  so Replica still seals what was derived here with Memory's public lineage type: the last copy of Memory's rules here.
  CLOSED in the fan-out: `receive` calls Memory's `redaction_arrived`; `Removal::seal` and `reach::redaction_reach` are gone.
- **replica-24** (`holding.rs`, `Follows::since`). "Recent N months" slides with a clock the sender does not read (rule 3).
  Built: a start moment the machine says, and says again to move it.
- **replica-25** (`holding.rs`, `follows_written_by_its_machine`). A row has no signature (replica-10), so "written by that
  machine" rests on the stamp's machine id, which a relaying peer could forge. What holds whatever the row says is the
  sender's own Grant check.
- **replica-26** (`lib.rs`, `PROTECTED_TABLES`). "And their kin" is open. The engine also protects its policy manifest, its
  skill-content anchor and its identity-topology events (`is_delete_protected_engine_record`), none a table of this core.
  Grant's and Setting's rows, the policy manifest's successors and views of the fold, are not protected: a peer's delete mark
  takes such a row out here until the fold writes it again.
- **replica-27** (`behind.rs`, `level_holds`). The core has no form for a thin index entry (what exists, titles and times,
  without the body). Built: the entity row itself (its fields too), without its parts.
- **replica-28** (`copies/archive.rs`, `attached_files`). No row names the blob it uses (store-10). So an export carries the
  files handed in, each once, and each comes back with one use: a file two rows used comes back with one, and the Store
  would free it when either row's `DropBlob` comes (no row says so today, so none comes).
- **replica-29** (`copies/archive.rs`, `export_fullness`). "Full" for a machine that is not the home is "full as of its last
  compare with the home"; writes the home made since are not in it.

Changed: replica-6 (the levels now read from the pages; "root document" read as the core notions' tables), replica-13 (its
reason), replica-19 (one switch). Closed: replica-4, replica-9, replica-18.

### The trial points, plainly

- **What the accepted page does not say about residence levels.** CROSS-ARCH-0024 names the six levels and says what two of
  them do (only a full copy becomes the home; every machine but the home holds the root document, a thin index and what it
  opened). What thin holds is on ARCH-0068, a page about repositories. What a thin index entry is, how far back "the current
  windows" reach, what N is and who sets it, whether a followed world brings its history, and which moment puts a row in
  a month: no page says. The predicted level is the one fully written (ARCH-0023b), and it is written for window documents
  the core does not have.
- **May the sender trust a peer's own word about what it follows?** As a wish, yes; as a reach, never. Who may write it: the
  machine itself (checked at `receive` by key, body and stamp; forgeable by a relaying peer until rows are signed). What
  bounds it: the sender's own reading of the peer's Grant (from its own fold, RP-6) and the level in force. A false word can
  make the sender send more of what the Grant admits anyway (a cost in bytes, never a disclosure), or less (the peer gets
  less than it asked). The pages do the same: "an item that machine may not hold is left out" (board seeds), and for a
  promoted window "the device never states" the baseline. The level itself is not the peer's word: it is the Setting
  `machine.residence`, capped by the Grant.
- **What in RP-1 to RP-16 is still shown only on rows the tests write by hand.** RP-3's protected rows (the receipt and the
  revision are rows written by the test, not by the Gate or Project). RP-3's hold (`under_hold` handed in; no notion keeps
  holds). RP-6's level (handed in `PeerWants`; the follows row is written by its move). RP-8: the holding row's level is
  written by the test (no move of the Gate writes `replica.holding`, so on a live vault `judge_full_copy` never reads a
  level). RP-10: the two payloads are rows built by hand. RP-11: the two digests are handed to `exchanged` (the exchange is
  the Gate's). RP-13: the cut, by moment or by bases, is handed in (no fold of a removal runs here). RP-5 for a row: the
  stamp's basis is never checked. The catalogue pins are handed in. The Grant rows of item 2's test are written by hand
  (no give is folded). Memory's erase and delete marks in the tests are made by Memory's own moves; Replica's own delete
  mark is made by `mark_delete` in some tests and built by hand in others (`delete_mark_unit`), since no verb of the Gate
  calls `mark_delete` yet (replica-5).

### What changed for callers (the Gate, joined now)

- `receive`: an arriving erase where this machine held bytes no longer confirms in the arriving commit; the confirmation
  comes from the tick, after Memory's `sweep_step` says `confirm_here` (call `confirm_here`). A unit refused for a reached
  row that must stay ends in `replica.row_protected`. An arriving `replica.follows` row not written by its machine is
  refused `replica.not_own_follows`.
- `units_for_peer`: the levels' rules changed (the table above); it reads the peer's `replica.follows` row.
- `notion::kinds()` holds `replica.follows` (travels); `words()` holds `replica.not_own_follows`; `jobs()` declares "may be
  taken again" (the tick's lay-over of `CORE_JOBS` can go for Replica's job).
- `Carriage::of` reads `machine.hold`; a Grant of `replica.carry` carries nothing.
- `take_out` lists a mismatched file as missing. `erase_progress` warns as deprecated.

### For the lead (third pass)

- Gate, `receive/handed.rs`: `carriage_of` can be `Carriage::of`; `protected_tables()` can be `core_replica::protected_tables()`;
  `removal_cuts` can hand `RemovalCut::Seen` through `receive_with_cuts`; `peer_wants` needs no follows or window (read
  from the row), and `predicted` can be `predict(view, scope, &follows.seeds(), steps, most)` on the home.
- Gate, `tick`: on `memory.erase.sweep_arrived`, `sweep_step`, then `confirm_here` when it says so; `holder_facts` for
  `carry_step`; `machine_writer` for the fold. A verb or the tick must call `say_follows` / `say_opened` (nothing does).
- Gate, `call`: the export's fullness from `copies::export_fullness`; its files from `copies::attached_files`; the import
  stages `files_to_stage()` and applies `into_change_with_files`; its secrets with `BroughtIn::custody`.
- Memory: `mark_draft` lets an erase mark be written over an erase mark, so every repeat of an arriving erase rewrites the
  marks of the rows it reaches here (a new stamp, so they travel again), and an erase that reaches the asked row of another
  erase writes over that row's case (its `detail` is lost). Replica's old move skipped any mark at least as strong. A
  `redaction_arrived` would close replica-23.
- Secret: a put that keeps the archive's id (item 7); for a one-commit export, a bulk door for the owner's own export.
- Store: the list of blobs in use and their use counts, or rows that name their blob (replica-28, store-10).
- Outside crates added: none.

### Size of this pass

`wc -l`: code 5,927 lines (+536: `holding.rs` 427 +124, `reach.rs` 309 +98, `copies/archive.rs` 909 +85, `receive.rs` 674
+73, `lib.rs` 295 +60, `behind.rs` 488 +43, `residence.rs` 120 +32, `copies/image.rs` 453 +15, `path.rs` 113 +12,
`copies/mod.rs` 268 +2, `unit.rs` 171 +1, `merge.rs` 245 −9). Tests 3,032 lines (+570: `tests_third_pass.rs` 533 new with 13
tests, `tests.rs` +33, `tests_second_pass.rs` +4): 73 tests, all pass (second pass: 60). Last `nice -n 10 cargo check -p
core-replica` after a touch of `lib.rs`: 2.0 s; last `nice -n 10 cargo test -p core-replica` after a touch: 4.3 s (the tests
1.1 s).

---

## Second pass (wave 4): the two halves joined

No public name or signature of either half changed or went (the Gate is built against them). Added: the modules `notion`,
`residence` and the crate's own `reach`; `BroughtIn::first_stamps` and `into_change`, `Restored::first_stamps` and
`into_change`, `RestoreReport::deleted_since` and `marks_joined`. Behaviour changed on purpose: listed under each item.

### What was joined, in the order asked

1. **One list of each sort** (`src/notion.rs`): `notion::kinds()` (13: the live part's 7, the copies part's 6), `words()`
   (45 = 21 + 24), `purposes()` (13 = 2 + 11), `work()` (3 markers), `jobs()` (1), `ACT_KINDS` (1, the copies part's; the
   live part keeps none: what arrives as an act is the fold's), `INVARIANTS` (RP-1 to RP-16, joined in a `const` from the
   halves' own lists, each declared once in the half that carries it), `carried_by(id)`. The halves' lists stay where they
   were. TRIAL[replica-20]: the crate's root already holds the live part's lists under the names the crate's lists would
   take, and the Gate concatenates root and `copies` itself; making the root the joined list would declare the copies part's
   kinds twice in the Gate's table. So the one list is `notion::*`; the Gate should read it in place of its two
   concatenations, and then the root may become the joined list. Tests: `the_halves_lists_are_joined_and_no_name_is_declared_twice_across_them`
   (kinds, tables, words, markers, act kinds, purposes distinct, no word is a marker or a kind, all under `replica.`, the
   whole list declared beside Store, Memory and Vault as the Gate does it), `rp_1_to_rp_16_are_each_declared_once_and_every_table_keeps_only_them`
   (the five `Life` statics have no fault against the joined list). The live tests' table of kinds now declares
   `notion::kinds()`; it declared the live part's only, and a restore over a live vault then read the copies part's own
   record (`replica.brought_back`) as an undeclared kind and refused.

   | Invariant | Half that carries it | Test named after it |
   |---|---|---|
   | RP-1 | live | `rp_1_an_arriving_row_is_checked_for_form_and_not_for_content` |
   | RP-2 | live | `rp_2_the_same_units_in_any_order_and_twice_give_the_same_rows_and_marks` |
   | RP-3 | live | `rp_3_a_hard_delete_outranks_any_later_change_that_arrives`, `rp_3_a_delete_mark_for_a_row_the_engine_protects_is_kept_as_evidence`; by every way in: `rp_3_a_delete_here_outranks_a_replacement`, `rp_3_a_delete_here_outranks_an_image_restored_over_the_live_vault_and_the_image_marks_join_by_strength`, `rp_3_a_mark_of_the_copy_itself_keeps_its_row_out_of_an_empty_place_by_an_image_and_by_an_archive`, `rp_3_a_delete_here_outranks_an_approval_of_retained_rows_and_a_relink` |
   | RP-4 | live | `rp_4_a_machine_behind_an_erase_gets_a_fresh_state_and_never_what_was_erased`, `a_replacement_takes_out_what_was_derived_here_from_an_erased_row_and_keeps_no_copy_of_it` |
   | RP-5 | live | `rp_5_sync_carries_signed_acts_and_judges_nothing_about_standing` |
   | RP-6 | live | `rp_6_a_machine_is_sent_only_what_its_grant_admits` |
   | RP-7 | live | `rp_7_dropping_a_local_copy_is_never_a_delete`, `an_eviction_takes_the_shared_counts_back_once_for_all_its_rows` |
   | RP-8 | copies | `rp_8_only_a_full_copy_becomes_the_home_machine_and_no_key_moves`, `the_residence_levels_are_one_table_read_by_both_halves` |
   | RP-9 | copies | `rp_9_the_old_home_freezes_before_anything_is_sent_and_the_new_one_waits_for_adoption` |
   | RP-10 | live | `rp_10_two_payloads_under_one_identity_are_set_aside_and_never_merged` |
   | RP-11 | live | `rp_11_a_machine_says_caught_up_only_after_both_sides_compared` |
   | RP-12 | copies | `rp_12_a_restored_copy_that_has_not_joined_starts_no_work`; the live part's side: `rp_12_a_restored_copy_that_has_not_joined_sends_nothing_and_confirms_no_erase` |
   | RP-13 | live | `rp_13_a_removed_machine_is_believed_only_up_to_the_point_its_remover_saw` |
   | RP-14 | live | `rp_14_a_write_that_gives_way_when_a_part_is_replaced_is_kept_for_its_writer` (the table's row) and inside the RP-4 test |
   | RP-15 | copies | `rp_15_two_copies_of_one_image_cannot_join_each_other` |
   | RP-16 | copies | `rp_16_a_copy_landed_in_an_empty_place_brings_no_choice_of_one_install` |

   Every RP has a test here; what each test cannot show without the Gate or two processes is under "Invariants not tested
   here" of each half, unchanged.

2. **What Memory's second pass asks of Replica.**
   - `mark_key_of` and `archive_key_of` replace the re-derived layout (`unit::mark_key_in` for Memory's table, `reach`).
     TRIAL[replica-4] is half closed: Memory gives no way back from a mark key to its row, and a mark unit names its row by
     the mark key; `marked_by` reads the key back and keeps it only when Memory's own function gives the same mark key, so a
     change of Memory's layout fails closed.
   - ONE `index::Upkeep` per batch: `reach::Removal` (each row, its lineage, its archive mark, its index entries; the marks
     of this machine's reach) is used by an arriving mark, a replacement, an eviction, `mark_delete`, a restore over a live
     vault and an approval of retained rows. Test `an_eviction_takes_the_shared_counts_back_once_for_all_its_rows`: with the
     first pass's per-row `remove_entries` joined, two records of one partition leave a count of one document behind; with
     `eviction` now, no count is left.
   - `admit_way_in` (inside `reach::kept_out_here`) for every arriving row: the row, every row that travels with it, a
     catalogue row, every row of a replacement, a re-link, every row an image or an archive lands or an approval brings in
     force. Test `an_arriving_vector_entry_of_a_row_erased_here_is_refused`.
   - An arriving document edit indexes its entity (`receive::owes_index`): test `an_arriving_document_edit_indexes_its_entity_in_either_order`.
   - Index entries of an arriving row are made in the same commit with Memory's `index_arrived`, over a view that lays the
     carried rows and the batch over the store (`copies::pending::Pending`, now shared: `stand_in`, `take_ops`): one unit is
     one row under one upkeep, carried with its own stamp, so the entries' moment is exact. Behaviour changed: `receive` no
     longer owes `replica.index_arrival` (test renamed `an_arriving_row_of_an_indexed_kind_is_indexed_in_the_same_commit`).
     The marker stays where one commit lands many rows: a replacement now owes `replica.index_arrival` per landed row (it
     owed none before), the image and the archive owe `replica.index_owed` (a document edit included now). TRIAL[replica-13]
     says why: `index_arrived` keeps one upkeep per call, so two of its batches joined would count a partition twice.

3. **The gap in the first proof** (`src/reach.rs`, `local_reach`). An arriving mark asks Memory for THIS machine's reach of
   the marked row over this machine's view: an erase, Memory's `erase_statement` (parts, and every row derived by lineage at
   any depth, under Memory's reading `DERIVED_ON_ERASE`); a delete, the parts of the row here (Memory's delete takes its parts),
   and a drop by retention also seals what was derived here (ME-13); a redaction (it travels as a row) seals what was derived
   here. Each reached row gets Memory's mark of the same case and leaves with its lineage and index entries in the batch of
   the arriving mark, so the confirmation this machine writes in that commit covers them, and its keys are retired
   (`Then::RetireKeys` for each). A row of the authority log, a custody row or a protected table is never reached; a reached
   row under a hold makes the whole unit wait. The same reach runs for the marks of a replacement, of an image restored over
   a live vault, and of approved retained rows. TRIAL[replica-18]: Memory has no move for an erase that arrives (its
   `erase_arrived` is left to build), so Replica writes Memory's marks with Memory's public types; Memory should give the
   move. TRIAL[replica-21]: a row of local authority derived here is in the reach and goes. Tests, on two stores and three:
   `the_first_proof_rows_derived_on_the_receiving_machine_go_with_the_erase` and `..._go_also_when_it_does_not_know_the_kind`
   (B derives D from A's row and sends it to C; C derives D2 of the pack's kind and sends it to B; A's units name neither; in
   the one commit of the asked row's unit B loses the row, D and D2, their lineage, every index entry, every count, and writes
   its confirmation; later copies of all three from C are refused on B and, once B's marks travel, on A; C takes D and D2 out
   by its own reach), `a_delete_that_arrives_takes_the_parts_written_here_and_a_retention_drop_seals_what_was_derived_here`,
   `a_replacement_takes_out_what_was_derived_here_from_an_erased_row_and_keeps_no_copy_of_it`. With the reach switched off,
   the five tests fail (checked).

4. **The two halves' seams against each other.**
   - **A restored copy that has not joined** (`copies::copy_state(view).joined`) is checked wherever the live part acts
     outward: `units_for_peer` sends nothing, `fresh_state_for` and `carry_erase` refuse with `replica.waits_for_join`,
     `confirm_here` gives an empty batch, and an arriving erase is taken in (the join's own work, C58) without this copy's
     confirmation. Not checked, and why: `receive` itself (the join's own work); `take_replacement` (its receiving side);
     `eviction` (local); `exchanged`/`caught_up` (an unjoined copy's digest is of what it may send, nothing, so it never
     says caught up before the join); `record_holding` (written, but it leaves only after the join); `retry_exchange` (a due
     row Run does not claim on such a copy, `copies::may_run`); `who_else_holds`, `predict` (reads). TRIAL[replica-22]: seam 11
     names the sends of `call`; sync's own sends are read as sends too. Behaviour changed: a store with no first commit
     (no storage id) counts as not joined (the copies part's rule) and sends nothing; the live tests' stores now make the
     first commit. Test `rp_12_a_restored_copy_that_has_not_joined_sends_nothing_and_confirms_no_erase` (then joins on the
     owner's word and sends and confirms), `a_snapshot_of_a_store_with_no_first_commit_counts_as_not_joined`.
   - **RP-3 by every way in** (`reach::kept_out_here`: Memory's `admit_way_in`, then Memory's delete mark and Replica's own,
     whatever the way). A peer: as before. A replacement: the fresh state's marks join the marks here by strength (they were
     skipped when a mark was held). An image or an archive into an empty place: a mark of the copy itself keeps its row out.
     An image over a live vault: a delete here keeps the image's row out (it was taken: Memory admits a deleted row from a
     backup, and Replica's own mark was not read); the image's marks join this vault's by strength and a mark that keeps a row
     out takes the live row out with its reach (Memory's marks declare `OverLive::Live`, so an image's erase that the live
     vault lacked was dropped). An approval of retained rows: a delete here keeps the row out; retained marks join by strength.
     A re-link: a row deleted since it was set aside is not brought back. A hand-over's adoption goes through the restore
     over a live vault. TRIAL[replica-19]: Memory's `admit_way_in(RestoreFromBackup)` reads ME-9 ("a deleted row can come back
     from a backup") as letting the row back while its mark stays; RP-3 keeps the mark for good, and a row beside its own
     delete mark is sent to no peer and refused by every peer. Built: over a live vault the delete wins by every way in; ME-9
     holds into an empty place, where no mark stands (and the restored copy loses the row again when it meets the vault).
     With Replica's delete check switched off for restores, two of these tests fail (checked).
   - **Marks an archive brings back keep their strength**: the bodies land untouched; test
     `marks_an_archive_brings_back_keep_their_strength_when_the_live_part_sends_them` (an erase mark brought back by the
     owner's archive, sent once the copy joins, takes the row and what was derived from it off an old copy).
   - **Stamps**: TRIAL[replica-copies-13] extended. `BroughtIn::into_change` and `Restored::into_change` give the Gate one
     change with every landed row under the stamp it had in the copy it came from, as `Taken::into_change` does for a peer's
     row; `batch()` stays and restamps. Test `a_row_brought_back_keeps_its_first_stamp_and_does_not_win_over_a_later_edit`:
     with `batch()` a note brought back from the owner's archive, once the copy joined, overwrites the edit a peer made after
     the export; with `into_change` the later edit stands on both.

5. **Residence levels: one table** (`src/residence.rs`, `pub const RESIDENCE_LEVELS`): number, the page's name, what a
   machine at that level holds, whether it may become the home (only the full copy). From CROSS-ARCH-0024 `#my-network`
   items 02 to 04, `#path-e-residence` and ARCH-0023b `#partial-sync`, `#predicted-residence`: 1 thin, 2 shallow (the
   default), 3 follow worlds, 4 recent N months, 5 predicted, 6 full copy. The page names "thin" and says nothing of what it
   holds (built: no copy). The live part reads it (`Level::of`, `Level::residence`, `who_else_holds`); the copies part reads
   it in `judge_full_copy`: a machine whose own holding row names a level that may not become the home is refused even when
   its signed mark matches. Machine's record is not read for the level: Machine's fold writes the default (2) there for every
   machine (machine-10). **What Machine must change**: its fixed `Residence` comment says "6 the level that predicts with the
   graph"; it should say 5 predicts and 6 is the full copy, as its own `ResidenceLevel` and this table have it; and
   `MachineRecord.residence` should follow the Setting `machine.residence` in force, or go, since no reader can take the
   level from it now. DESIGN.md 3.13 ("The sixth residence level predicts") needs the same correction.

### Two builders, one design, two readings (each pair is a trial result)

1. **A stamp a batch cannot carry.** Live: kept each arriving row's writer's stamp beside the batch (replica-1). Copies: let
   the act's stamp replace the row's (replica-copies-13). At the seam: a row brought back wins every later-stamp merge
   against what peers wrote after the export, silently. Joined (`into_change`).
2. **What proves a full copy.** Live: the level 6 and a compare, in the machine's own holding row (replica-16). Copies: a
   signed mark of what the copy holds, and the level not used at all (replica-copies-10). Joined in the judge; it is still two
   records of one fact (`Holding` and `FullCopyMark`).
3. **The numbering of the dial.** Live: the page's order. Copies: would not use a number. Machine: the page's order in its
   enum, the other order in its fixed comment. DESIGN.md: the other order.
4. **Marks on a way in.** Live: marks join by strength, and a delete or erase keeps a row out (its own and Memory's marks).
   Copies: marks land as plain rows by their kinds' `OverLive`, and only Memory's erase was checked on the way back in. Four
   RP-3 holes (image over live, approval, re-link, the copy's own marks) and the dropped erase of a newer image were at this
   seam.
5. **Whether a copy has joined.** Copies: a store with no first commit has not joined, a restored copy waits. Live: no such
   check, and its tests ran stores with no first commit. At the seam: a restored copy sent its image's rows (bounds and
   nothing more, RP-16) and confirmed erases for bytes that came with an image.
6. **"Every row of a view".** Live: `&Snapshot` and `raw_rows`. Copies: a trait `WholeView`. One need, two forms; kept, since
   the Gate calls both.
7. **A view of the store after this commit.** Copies: `Pending`. Live: none (it owed markers). Joined: the live part uses
   `Pending` for the index of what arrives.
8. **The marker for an index owed.** Live `replica.index_arrival`, copies `replica.index_owed`, and Memory's own
   `memory.index.owed`: three names for one marker, each drained with `index_arrived`. Kept (public names); one should stay.
9. **"Not the home".** Live `replica.not_home`, copies `replica.not_the_home`: two words for one refusal. Kept; one should go.
10. **The place of Replica's own rows.** Live writes them at `log_place()`; copies at `copies_place()`, the same place behind
    TRIAL[replica-copies-2]. One reading, two spellings.
11. **Rows held for a person.** Live "set aside" (re-link or drop), copies "retained" (approve or drop): the design's own two
    words for two states, so two tables; their checks (RP-3, marks by strength) are now one.

### The trial points, plainly

- **Does step 3's rank-1 proof hold on two stores now, for every way in?** For what Replica can show inside the crate, yes:
  a peer, a replacement, an image over a live vault and into an empty place, the owner's archive, an approval of retained
  rows, a re-link and an adoption all keep an erased or deleted row out, including rows derived on the receiving machine and
  rows of kinds it does not know, and an erase removes every index entry and count on the receiving machine in the commit
  that confirms. What it still cannot show without the Gate: (1) that each `Taken` is committed alone (two joined into one
  commit join two upkeeps and count a partition twice again); (2) that the Gate applies `into_change` and not
  `Change::from_batch`; (3) the drains at `tick` (`memory.erase.carry` through the port, the index markers, Memory's
  confirmations one commit at a time, the purge retried, ME-12); (4) two processes over a real port; (5) the derived rows
  follow only under Memory's reading `DERIVED_ON_ERASE = ErasedWithSource` (memory-9): under the other reading the statement
  names no derived row, and a row derived before the erase stays readable on every machine by the marks it copied, so the
  proof holds for parts only.
- **Is Replica one notion or two?** One. Every fault found at the seam was a place where one half needed the other's rule:
  what keeps a row out and how marks join (the live part's) on every way back in; whether this copy may send (the copies
  part's) on sync; which stamp a row keeps (the live part's) on a restore. Those rules are one for every way in, which is
  step 2's reason for one notion. What does change apart is form and protocol: the unit encoding, the archive's files, the
  image's seal, the hand-over, the join. A split would cost exactly what this pass had to build: a shared module of "what
  keeps a row out, how marks join, which stamp a row keeps, whether this copy may send" (`reach`, `merge`, the join check),
  which both halves must call and which would sit below both as a third notion. Built apart, the two halves left four RP-3
  holes, an RP-12 hole and a lost update at the seam, each invisible to each half's own tests.
- **What the join cost.** In the first pass's files: 121 lines of code removed, 461 added (`copies/archive.rs` +107,
  `receive.rs` +102, `behind.rs` +93, `copies/image.rs` +58); three new files of 380 lines (`reach.rs` 211, `residence.rs`
  88, `notion.rs` 81); tests 775 new lines (`tests_second_pass.rs`, 18 tests) and 71 changed in `tests.rs` (the harness's
  first commit, its table of kinds, the index test).
- New TRIAL ids of this pass: replica-18, replica-19, replica-20, replica-21, replica-22; changed: replica-4, replica-6,
  replica-13, replica-copies-10, replica-copies-13.

### For the lead (second pass)

- Gate, `open`: read `core_replica::notion::{kinds, words, purposes, work, jobs, ACT_KINDS, INVARIANTS}` in place of the
  two concatenations in `tables.rs`.
- Gate, `receive`: commit each `Taken` alone, by `Taken::into_change`; a unit of an erase now also retires the keys of this
  machine's reach (`Then::RetireKeys` per row). Gate, a way back in: apply `BroughtIn::into_change` / `Restored::into_change`.
- Gate, `tick`: `replica.index_arrival` is still owed by a replacement; `replica.index_owed` by an image or an archive.
- Memory: a move `erase_arrived` (replica-18) and the inverse of `mark_key_of` (replica-4); a ruling between ME-9 and RP-3
  for a restore over a live vault (replica-19). Machine: the `Residence` comment and the record's level (item 5 above).
- Outside crates: none added in this pass.

### Size (whole crate, second pass)

`wc -l`: code 5,391 lines (live part 2,614 with `reach.rs` 211, `notion.rs` 81, `residence.rs` 88; `src/copies/` 2,777),
tests 2,462 lines (`tests.rs` 1,016 with 26 tests, `tests_second_pass.rs` 775 with 18, `copies/tests.rs` 671 with 16): 60
tests, all pass (first pass: 42). Last `nice -n 10 cargo check -p core-replica` after a touch of `lib.rs`: 1.9 s; last
`nice -n 10 cargo test -p core-replica`: 3.4 s (the tests 0.94 s).

---

# The first pass, live part (wave 2): notes of its builder

This part covers everything in `crates/replica/` except `src/copies/` (the other builder's: images,
the vault archive, the sealed copy, the join of a restored copy, the home hand-over). `CopyState` and `pub mod copies;` are
kept as they were.

## Built

- **What travels** (`src/unit.rs`). One enum `Unit` with a versioned encoding (`encode`, `decode`: a format byte, then
  postcard): `Row(CarriedRow)` (key, the row with its writer's stamp, the merge rule, the rows that travel with it: its
  lineage), `Act(SignedAct)` (proof: its signature, Vault's frame), `DeleteMark(MarkUnit)`, `EraseMark(MarkUnit)` (the
  mark row as it stands, keyed by the marked row's key), `Catalogue(CatalogueUnit)` (proof: the plain content hash of the
  declaration). Every other unit carries a digest of exactly what it carries. A row of a kind this machine does not know
  keeps its kind's name and untouched body bytes, and is sent on unchanged (test `a_row_of_a_kind_this_machine_does_not_know_is_carried_on_untouched`).
- **`receive`** (`src/receive.rs`): `receive(view, &Unit, &Handed) -> Result<Taken, Refusal>`. `Handed` holds the values
  the Gate hands down (this machine, the proved sender, `MachinePart`, this machine's and the sender's `Carriage`, the
  table of kinds, the rows under the engine's hold, the protected tables, the removal cut per removed machine, the catalogue
  pins, the recording clock). `Taken` holds the outcome (`Applied`, `Unchanged`, `Waiting`, `SetAside`, `KeptAsEvidence`,
  `Refused`), the arriving rows as stamped ops, this machine's own batch, and what the Gate does next (`Then::Fold`,
  `RebuildTables`, `RetireKeys`, `ConfirmErase`). Each line of step 2's table of 4.4 is built: an ordinary row (form,
  carriage of both machines, marks, merge, lineage sealed on arrival, a marker for the indexes); a signed act (VA-12, Vault's
  `append`, the fold owed; held aside when its parents are missing; `retry_held` from Vault's marker); a signed Setting and the
  revocation of a key or the removal of a machine (signed acts; nothing destroyed by the arrival); a delete or an erase (the
  mark merged by strength, the row, its lineage, its archive mark and every index entry removed in the same commit, keys to
  retire, this machine's confirmation); a catalogue row (digest against the pin, tables rebuilt). The refusals: a replayed
  purge under a hold (`replica.purge_under_hold`), a row of local authority never replaced or removed by a peer
  (`replica.local_authority`), a custody row not revoked by a peer's marker (`replica.custody_needs_act`), a delete mark for a
  protected row kept as evidence while the row stays. `relink` and `drop_set_aside` for a person.
- **The merge** (`src/merge.rs`), said in the module head: by identity (an immutable row; two contents under one identity:
  the smaller version stands on every machine and the other is set aside, RP-10), by the later stamp (moment, machine id,
  version), by the union of a change log with Scope's own fold (room roster, thread audience; gone in the core wave's run 3: a roster row that arrives is refused), by the stronger mark (redacted,
  deleted, erased; two erase marks join: earlier moment, further stage, union of reach and confirmations). A merged row takes
  the later stamp, so both machines hold the same row, stamp included. `mark_delete`: Replica's delete mark for a row outside
  Memory's tables.
- **What each machine holds** (`src/holding.rs`). `Carriage` (the reach of a machine's standing Grants that name
  `replica.carry`, less narrowings; `admits`, `admits_world` for marks). The travelling row `Holding` (level, carriage, last
  compare). `who_else_holds` (each other machine: holds, does not hold, unknown; saved copies count as unknown; verdict
  recoverable elsewhere, intentionally the last, unknown). Carrying an erase on: `carry_erase` (from Memory's marker
  `memory.erase.carry`: the erase marks of every reached row, and the carrier's record of whom it waits for),
  `EraseConfirmation` rows (one per machine, travel), `confirm_here`, `erase_progress` (complete only when every holder
  confirmed, ME-6), `next_memory_confirmation` (feeds Memory's `confirm_erase` one machine per commit).
- **A copy that is behind** (`src/behind.rs`). `Level` (the six levels in the docs' order), `PeerWants`, `units_for_peer`
  (decided by the sender, RP-6: nothing to a removed machine, to one whose Grant admits nothing, or to a thin one; the log and
  the catalogue to the rest; marks by world; rows by place and level; a kind that stays on one machine never; a row in an
  erase never), `holding_digest` and `exchanged`/`caught_up` (RP-11), `fresh_state_for` (only the home machine sends one),
  `take_replacement` (no merge of the old copy; own unsent writes that provably win carried over, the others kept in
  `replica.conflict` for their writer, RP-14; every mark stays), `eviction` (no mark, RP-7), the per-peer state row.
- **The path** (`src/path.rs`). The trait `Port` (`send`, `take`) and `MemoryPort` (queues in one process; `cut`, `mend`).
  `retry_exchange` arms a due row with `core_schedule::arm_retry` (job `replica.retry_exchange`, a deadline). `predict` calls
  `core_memory::index::graph_walk` directly and adds each predicted entity's parts.
- **Tables** (`src/life.rs`): `ARRIVAL_LIFE` ("a row that arrives", 12 rows) and `BEHIND_LIFE` ("one machine's copy of a part",
  7 rows); `INVARIANTS`: RP-1 to RP-7, RP-10, RP-11, RP-13, RP-14. Every change of state passes `go`.
- `kinds()` (7: holding, erase confirmation and delete mark travel; erase carry, set aside, conflict, peer stay on one
  machine), `words()` (21), `work()` (`replica.index_arrival`), `purposes()`.
- **Tests**: 26, all pass. One per invariant (rp_1, rp_2 over all 720 orders of six units applied twice, rp_3 twice, rp_4,
  rp_5, rp_6, rp_7, rp_10, rp_11, rp_13, rp_14), step 3's first proof
  (`the_first_proof_an_erased_row_never_comes_back_on_two_machines_not_alike`: A with the pack's declaration and the indexes,
  B with neither, C an old copy; both orders end equal; the late copy is refused on A and B; ME-6 complete only after A, B and
  C confirmed), ME-7 on arrival, the index marker, each refusal of step 2's table, the catalogue, the merge table, the
  encoding, who holds what, the port and the retry, the predicted level.

## Not built as designed

- **replica-1** Step 2's rule 1 has a body answer with a `Batch` and the Gate stamp it. An arriving row must keep its
  writer's stamp (who, when, basis, machine), or the later-stamp rule and RP-2's "the same rows" cannot hold. `Draft` has no
  stamp. Built: `Taken.carried` holds stamped `Op::Put`s beside the batch; `Taken::into_change(stamp)` joins them.
- **replica-2** The merge rule per kind has no field in `KindDecl`. Built: a rule in Replica, by table (marks, rosters,
  `memory.record`) then by shape, and the unit carries the sender's rule so a machine without the declaration merges the same
  way.
- **replica-3** The brief says an immutable row (record, claim) merges by identity. Memory rewrites a record in place for a
  redaction and a claim for a close or an approval (ME-1 allows three such changes), so by identity would set aside every
  close and could bring redacted words back. Built: Memory's records by the later stamp; by identity for other
  `Shape::Record` kinds (a pack's own record table, the signed act). Of two concurrent in-place changes of one claim (a close
  here, an approval there) both versions stand and the later reads (row what-people-write-keeps-both-versions): a person
  keeps one by `replica.settle_versions`; a field-wise merge would be needed to join them.
- **replica-4** Memory's `mark_key` and `key_bytes` are private; Replica re-derives the layout (the postcard form of the
  marked row's key) to find and send marks.
- **replica-5** A body's `Want::Delete` writes no mark, so the delete of a travelling row outside Memory's tables would not
  travel and a late copy would bring it back. Built: `mark_delete` (Replica's mark `replica.delete_mark`); the Gate must use
  it for every such delete.
- **replica-6** What each level of the dial holds is not written anywhere in the design. Built: thin nothing; shallow the
  structure plus content since the window; follow worlds; recent months; predicted the structure plus the walk's rows; full
  copy everything admitted. The docs order the dial with predicted fifth and full copy sixth; Machine's comment says 6 is "the
  level that predicts"; DESIGN.md's "sixth level" means the sixth added. Built the docs' order.
- **replica-7** RP-13 "believed only up to the point the remover saw" is a point of the log; built as a recording moment per
  removed machine handed in by the Gate.
- **replica-8** Table 1.13 lacks four rows a build needs: a held act still waiting after one parent arrived; an exchange that
  leaves the copy behind; caught up back to behind; any move into "behind an erase". Added and marked.
- **replica-9** Grant's table of powers has no power for "a machine may hold this place". Built: `replica.carry`.
- **replica-10** A row has no signature of its own: "form and signature" is a digest for a row, and the stamp's basis is not
  checked (RP-5). A digest proves the bytes, not the writer.
- **replica-11** Pack sits above Replica: the catalogue row is checked by the plain hash of its body against the pin the fold
  handed in; Replica cannot read the declaration, and the Gate must name the catalogue's table to `units_for_peer`.
- **replica-12** Confirmations are Replica's rows, one per machine, because Memory's case on one mark row loses one of two
  confirmations written at once (memory-10). Memory's case is fed from them one commit at a time.
- **replica-13** "Markers for the indexes": Memory has no move that makes index entries from a stored row. Built: the marker
  `replica.index_arrival`; Memory must give that move, and it must refuse a sealed row.
- **replica-14** See the trial points: RP-13 asks sync for a judgement of standing that RP-5 forbids it.
- **replica-15** "A replayed purge is refused while ... under that hold": no notion keeps such holds. Built: the Gate hands in
  the held rows' keys; the refusal writes nothing and the sender's retry brings the mark again when the hold has ended.
- **replica-16** Replica knows what a machine may hold (level and Grant), not which rows it took in. Built: only a full copy
  that has compared counts as holding; every other admitted machine is unknown, and every unknown machine must confirm.
- **replica-17** The lineage travels inside its row's unit (ARCH-0099 C4) and is sealed on arrival (ME-7); a sealed lineage
  is written under this machine's stamp, so lineage rows may differ by machine, and the digest of RP-11 leaves lineage out.
- **fo-replica-4** (the fan-out) A REDACTION does not reach a machine whose Grant no longer reaches the row's world. The
  case: machine W took record S while its Grant reached S's world; the Grant is taken back or moved to another world, and W
  stays in; S is redacted on machine A. The redacted row is an ordinary row and the redaction mark is carried by world
  (`receive::may_carry`), so W refuses both (`replica.not_carried_here`) and no machine sends them to W
  (`behind::unit_for_peer`): W keeps the old words, and what W derived from them stays shown there, for as long as W is in.
  Neither does an erase or a delete (fo-replica-3, below). Built: neither of the two options; the question goes to
  the owner's card on machines. Option A: a redaction is carried like an erase: its mark and the row's new content land on,
  and are sent to, every machine that is in (a row then lands at a place this machine's Grant does not reach; and see
  fo-replica-3 for what crosses to a machine that never held the world). Option B: a machine drops what it holds of a world when the take-back or the narrowing of its Grant is
  folded (an eviction, RP-7, no mark): then no copy outlives the Grant, and neither an erase nor a redaction needs an
  exception. B is the root, and it decides what a machine keeps.
- **fo-replica-3** (the fan-out; finding H11 of the read of the whole core) A DELETE OR AN ERASE does not reach a machine
  whose Grant does not reach the row's world NOW. Built: as before the fan-out, a mark goes only where the Grant reaches
  the row's world now, on both sides (`behind::unit_for_peer` does not send it, `receive::may_carry` refuses it with
  `replica.not_carried_here`), and `who_else_holds` asks every machine that is in. So a machine whose Grant was taken back
  or moved keeps the erased bytes for as long as it stays in, and with a machine paired at another world an erase waits
  for a machine that never could hold the bytes. The fault's test, kept as a note and not as code: B takes a record of
  world w1 from A while B's Grant reaches w1; B's Grant is moved to w2 (B stays in); A erases the record; expect the erase
  mark to land on B, the bytes to be gone there and B's confirmation after its sweep; today B answers
  `replica.not_carried_here` and keeps the bytes. A first mend (a mark that keeps a row out lands on, and is sent to,
  every machine that is in; the holders of an erase asked by the Grants each machine holds now) was taken out again for
  two faults: it carried the marked row's key, its kind and the keys an erase reaches to machines whose Grant NEVER
  reached that world, and it read "ever reached" from the Grant each entry of the fold holds now, which loses a reach
  that was replaced by a widening or put back by a take-back that had not seen the widening. What the mend needs FIRST:
  one public reading in `core-grant` of every reach a holder's Grants ever had, replaced and reverted widenings included.
  Then both sides ask "ever reached": the Gate fills it on `PeerWants` and `Handed`, a mark is sent to and lands on a
  machine whose Grant once reached the world, the holders of an erase are the machines it once reached, and no key of a
  world crosses to a machine that never held it. Its test goes through the fold, with a widening and a take-back that
  had not seen it. Option B of fo-replica-4 would end the case at its root.

## The trial points, plainly

- **Where "the rules for content are not run again" and "what this machine may carry now" cannot be told apart.** Three
  places. (1) RP-13 makes sync refuse a removed machine's rows written after its removal: that is a judgement of who could
  write, which RP-1 and RP-5 keep out of sync (replica-14). (2) ME-7 seals a derived row that arrives after its source was
  erased here: a read rule of Memory run again on arrival, from the row's lineage. "Not run again" holds for the write's
  rules, not for the read's. (3) A row's sensitivity level is in its body (Memory's), so "a work laptop may not hold
  restricted rows" cannot be judged without reading content; `Carriage` judges by place only. Local authority (#7793) and
  custody are judged from the declaration and the table, which is clean.
- **What an erase mark must contain to stop a late arrival.** Only the exact key the late copy carries; the merge and the
  progress need the moment and the stage. Memory's mark is keyed by the row's key, sits at the whole world, and its asked
  row's mark lists the key of every reached row and every confirmation. It is no fingerprint of the content, because Memory
  makes ids from a kind and an origin; it is a stable id of the erased thing for anyone who knows the origin. Found here as
  well: the mark row travels with its stamp (who asked and when, replica-1), its place names the world, and the reach list
  names every derived row in one row. A blinded key (a keyed hash of the row key under a vault key, checked at `receive` by
  blinding the arriving key the same way) would stop the late copy and say nothing outside the vault; Replica sits above
  Secret and could do it, Memory cannot.
- **Can the merge rule be data in `KindDecl`?** Yes, and it should be: every machine holds the declarations (DESIGN.md 4.1),
  so a field read on both sides gives one rule. Shape alone does not decide it (Memory's records and claims change in place,
  Scope's rosters are plain tables that need a union, Scope's kinds are not even `KindDecl`s). Until the declaration has
  arrived the unit must carry the rule, or such rows must wait. A new field changes the journal's format (store-14).
- **What `receive` needs from the Gate that the design does not list.** The proved sender and the sender's carriage (step 3
  names "the sender may carry this row", step 2 does not); `MachinePart` and the removal cut per removed machine; the rows
  under the engine's hold; the protected tables (receipts, project revisions: no declaration says which); the catalogue pins;
  the recording clock for its own rows; a RAW view (marks and unknown kinds), not the shown view bodies get; leave to keep
  arriving stamps (replica-1). Beside `receive`: the outbox of unsent writes for a replacement (nothing keeps it), which
  peers are reachable and how many saved copies exist (for the statement), and the catalogue's table name.

## Open questions and choices marked

`OPEN[B2-02]` (a kind not known here is sent as travelling), `OPEN[S1-Q2]` (the prediction leaves the core under B).
`CHOICE[C18]`, `CHOICE[C30]`, `CHOICE[C36]`, `CHOICE[C39]`, `CHOICE[C57]`, `CHOICE[C58]`, `CHOICE[C61]`, `CHOICE[C74]`.

## Invariants not tested here

- RP-8, RP-9, RP-12, RP-15, RP-16: carried by `copies` (the other builder).
- RP-2 holds here for every row but the authority log's: Vault's `append` answers with a batch the Gate stamps, so `vault.act`
  rows differ by machine in their stamp; their ids and bodies are equal. Tested over six units in all orders, not by a model.
- RP-11 is tested as the digest rule; the exchange itself (who sends a digest when) is the Gate's `tick` with the port.
- ME-6's close with a removed machine (`close_erase_case`) is Memory's and Machine's; not exercised here.
- Two real processes over a real port: only the driver in memory exists.

## Lifted

Nothing was copied from the engine clone. Rules taken as the specification: delete wins over a lingering body
(`src/sync/ingest/entity.rs:796`), a protected row's delete mark refused and kept (`EntityStep::Protected`,
`src/sync/ingest/entity.rs:122-125`), a custody row not revoked by a peer's marker (`src/deletion/erase/replay.rs:554-610`),
both as step 2 and step 3 quote them.

## For the lead

- Gate, `receive`: hand a raw snapshot; build `Handed` (with `Carriage::of(grants, machine)` for this machine and the
  sender); apply `Taken::into_change(stamp)`; on `Then::Fold` fold in the same commit; on `RebuildTables` rebuild the tables;
  `RetireKeys` to Secret; on `ConfirmErase` call `next_memory_confirmation` until `None`, after this machine's sweep.
- Gate, `tick`: drain `memory.erase.carry` with `who_else_holds` and `carry_erase`, send through the port, arm
  `retry_exchange` when a peer is unreachable, clear the marker when `erase_progress(..).complete`. Drain
  `replica.index_arrival` with a Memory move that does not exist yet (replica-13).
- Gate, `call`: every delete of a travelling row outside Memory's tables through `mark_delete` (replica-5).
- Grant: the power `replica.carry` for machines' Grants (replica-9). Machine: the numbering of `Residence` (replica-6).
- Store: a `merge` field and a "protected" flag in `KindDecl` (replica-2, RP-3), minding store-14.
- Memory: a public `mark_key_of(row)` (replica-4); the index move above; `Mark`'s strength as public.
- Pack: the catalogue's table name, handed to `units_for_peer`.
- At the merge with `copies`: join its `INVARIANTS`, `kinds()`, `words()` and `purposes()` into the crate's lists (this file's
  lists hold the live part only). `Level` and `Carriage` may serve RP-8 ("only a full copy").
- Outside crates added: none.

## Left to build

File bodies freed when no other row uses them (an arriving erase writes no `Op::DropBlob`: a row does not say which blob it
uses); the exchange as a protocol (per-peer cursors on the Store's feed, the order "authority log first, then the catalogue,
then the rest" of a joining machine); the outbox of unsent writes; "the set last signed for it" when nothing predicts; a bound
on a peer's stamp far in the future (the later-stamp rule trusts the machines' recording clocks); waiting rows other than
signed acts (a row whose large bytes have not arrived).

## Size

`wc -l`: code 2,075 lines (`lib.rs` 219, `receive.rs` 532, `behind.rs` 389, `holding.rs` 294, `merge.rs` 252, `unit.rs` 163,
`life.rs` 125, `path.rs` 101), tests 989 lines (`src/tests.rs`, 26 tests). Last `nice -n 10 cargo check -p core-replica` after a
touch of `lib.rs`: 0.6 s (the first check with dependencies: 13.6 s); last `nice -n 10 cargo test -p core-replica`: 1.5 s,
26 tests in 0.75 s.

## Core wave 2, the export of personal rows (the mail pack's request R3)

check_s: 0.56 | test_s: 2.51 | rust_lines: 11324 (from `tools/crate_seconds.sh core-replica`, on the builders' host beside other builds)

`take_out_judged` reads `KindDecl::personal_export_setting` and the facts handed in (`PersonalRows`); `take_out` keeps its signature. Tests: `src/copies/tests/personal_export.rs`.

x1e-1 | CONTRACT-GAP | heavy | The tree holds no fact of whose a place is, and none of whether an organisation or a person owns a vault: the person a place names is handed in (`PersonalRows::person_of`), and only the Setting path of the design's chapter 6 ("The releases: a closed list", the Owner's whole export) is built; the member's one tap is not.
x1e-2 | TYPE-GAP | heavy | `take_out` hands no facts, so it leaves out every row of a kind that declares its rows personal, the exporter's own too, and names them with no person: the Gate's two callers move to `take_out_judged` before a pack declares the line (marked `TRIAL[cw2-x1-export-1]`).
x1e-3 | MENDED | medium | A row in the erase closure of a member's row that is left out is carried when its place names the exporter (the owner's word W13), with its side rows and the large bytes it uses; the member's row it hangs on stays out. A row of the closure at a place that names no one person still goes with the member's row, counted under its own kind and that member.
x1e-4 | SILENT | medium | A row held retained (`replica.retained`) is judged and counted by the kind and place of the row it holds. Not followed: a delete or erase mark keyed by a row left out; and a retained row whose own kind declares nothing while the row it would be erased with is a member's (the closure reads live rows, a retained row is in none of them): a pack declares the line on every kind that holds the person's content.
x1e-10 | SILENT | medium | The entry with no facts (`take_out`) writes no attached file once a row is left out, and lists each as `AttachedFileNotHere`: with no facts nothing says which file a row uses. The line's name says less than the truth for that entry; it goes when the Gate's callers move to `take_out_judged`.
x1e-5 | TYPE-GAP | light | `Missing::PersonalRowsWithheld` is a new line of the manifest with no new version of the form: an archive that left nothing out has the bytes it had; one that did is not read by a core built before the line.
x1e-6 | SILENT | light | `MembersRowsCarried` counts the rows of the personal kind itself; the rows carried with them (their parts, what is erased with them) are carried and not counted.
x1e-7 | CONTRACT-GAP | light | Large bytes are left out only through `PersonalRows::large_bytes_of`; a file a carried row also uses is carried.
x1e-8 | ORDER | light | One closure of Memory's is asked per row left out, and each reads the lineage table: an export that leaves out many rows is slow until the closure is asked once for many rows. Nothing is asked when no kind declares the line.
x1e-9 | CONTRACT-GAP | medium | This part does not know who is an Owner: an exporter who is not one must be handed no Setting (`PersonalRows::settings_on`), or a member's export would carry another member's rows while the Setting is on.


## Core wave 2, the bytes of a signed act in an archive and in a unit (card T23)

check_s: 0.42 | test_s: 1.93 | rust_lines: 11559 (from `tools/crate_seconds.sh core-replica`, on the builders' host beside other builds; after the mend of the export's personal rows and this piece)

An act that names no actor is written in the layout a signed act had before it could name one (`SignedAct::to_layout_before_actor` in `core-vault`): its line of `authority-log.jsonl` and its unit of format 1 are byte for byte what they were, and what was written then reads. An act that names an actor says so: `ActLine::layout` = 2 beside its bytes, and unit format 2 (`UNIT_FORMAT_NAMES_ACTOR`); each holds an act that names an actor and nothing else. Tests: `src/copies/tests/act_layout.rs`.

x1e-11 | TYPE-GAP | medium | The layout that names an actor is the derived positional bytes of today's `SignedAct` (the tests hold them by hand). The next entry added to an act's body changes them again: it needs its own layout number here and its own pair of functions in `core-vault`, as the actor did.
x1e-12 | TYPE-GAP | light | A build from before the actor ignores `layout` and reads `act` in the old layout: it finds no act that verifies and refuses the archive (`replica.archive_not_signed`); a unit of format 2 it refuses by its number. An archive written between the actor's arrival and this mend (the derived bytes with no `layout`) is read by no build.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A retained row is judged for personal export by the kind and place of the row it holds. Guard: `copies::tests::personal_export::a_retained_row_is_judged_by_the_kind_and_place_of_the_row_it_holds`. Break: in `src/copies/archive.rs`, `judged_as`, `let held = (key.table == TABLE_RETAINED)` becomes `let held = (false && key.table == TABLE_RETAINED)`.
- **read/write beyond grant**: A machine whose grant was taken back is sent nothing new, not even acts, catalogue rows or other structure. Guard: `tests::rp_6_a_machine_whose_grant_was_taken_back_is_sent_nothing_new`. Break: in `src/behind.rs`, `sends_to`, `!peer.carriage.is_nothing()` becomes `true`.
- **read/write beyond grant**: A restored copy that has not joined sends nothing to any peer. Guard: `tests_second_pass::a_restored_copy_that_has_not_joined_sends_nothing_and_confirms_no_erase`. Break: in `src/behind.rs`, `sends_to`, `copy_state(snapshot).joined` becomes `true`.
- **read/write beyond grant**: An archive is the owner's own only when its manifest signature verifies under the maker key it names. Guard: `copies::tests::an_archive_is_the_owners_only_when_its_manifest_signature_verifies`. Break: in `src/copies/archive.rs`, `verify`, `if !core_secret::verify(` becomes `if false && !core_secret::verify(`.
- **read/write beyond grant**: The next home adopts only the image the old home sealed for this hand-over. Guard: `copies::tests::the_next_home_adopts_only_the_image_the_old_home_sealed`. Break: in `src/copies/home.rs`, `adopt`, `let sealed_ok = record.image == Some(image.content) && record.sealed_by_from.as_ref().is_some_and(|sig| { signed_by(machines, record.from, PURPOSE_HANDOVER_SEALED, &sealed_statement(record.id, record.compare, image.content), sig) });` becomes `let sealed_ok = true;`.
- **read/write beyond grant**: A copy landed in an empty place brings no choice of one install into force on this machine. Guard: `copies::tests::a_copy_landed_in_an_empty_place_brings_no_choice_of_one_install`. Break: in `src/copies/image.rs`, `land_into_empty`, `Some(d) if !d.travels() => count(&mut plan.report.install_choices_left_out, &row.kind),` becomes `Some(d) if false && !d.travels() => count(&mut plan.report.install_choices_left_out, &row.kind),`.
- **read/write beyond grant**: two copies of one image cannot join each other, and a copy that has not joined vouches for no other. Guard: `copies::tests::rp_15_two_copies_of_one_image_cannot_join_each_other`. Break: in `src/copies/join.rs`, `join_through_joined_machine`, `if own_keys.contains(&act.body.signer) {` becomes `if false && own_keys.contains(&act.body.signer) {`.
- **read/write beyond grant**: two copies of one image cannot join each other, and a copy that has not joined vouches for no other. Guard: `copies::tests::rp_15_two_copies_of_one_image_cannot_join_each_other`. Break: in `src/copies/join.rs`, `may_vouch`, `copy_state(view).joined` becomes `true`.
- **read/write beyond grant**: A removed machine is believed only for rows whose basis act the remover saw. Guard: `tests_third_pass::a_removed_machine_is_believed_only_for_a_row_whose_basis_the_remover_saw`. Break: in `src/receive.rs`, `believes`, `Cuts::Given(c) => c.get(&writer).is_none_or(|cut| cut.believes(stamp)),` becomes `Cuts::Given(c) => c.get(&writer).is_none_or(|_| true),`.
- **read/write beyond grant**: A row from a machine that is not in the vault is refused. Guard: `tests::a_row_from_a_machine_not_in_the_vault_is_refused`. Break: in `src/receive.rs`, `may_carry`, `if !h.machines.is_in(&h.from) {` becomes `if false && !h.machines.is_in(&h.from) {`.
- **cash leaves**: On a copy that has not joined, no work is claimed, no send leaves and no hold is written. Guard: `copies::tests::on_a_copy_that_has_not_joined_no_work_is_claimed_sent_or_held`. Break: in `src/copies/join.rs`, `may_run`, `Err(refuse(words::WAITS_FOR_JOIN, "this copy has not joined a live machine: the work waits until it joins"))` becomes `Ok(())`.
- **sole-copy data lost**: A held write that gives way when a part is replaced is kept on its machine and shown to its writer. Guard: `tests::rp_14_a_held_write_that_gives_way_when_a_part_is_replaced_is_kept_for_its_writer`. Break: in `src/behind.rs`, `keep_conflict`, `) .put(copy)` becomes `)`.
- **sole-copy data lost**: A write that gives way when a part is replaced is kept on its machine for its writer. Guard: `tests::rp_14_an_unsent_write_that_gives_way_is_kept_for_its_writer`. Break: in `src/behind.rs`, `keep_conflict`, `return batch.put(copy);` becomes `return batch;`.
- **sole-copy data lost**: Dropping a local copy is never a delete and writes no travelling delete mark. Guard: `tests::rp_7_dropping_a_local_copy_writes_no_travelling_delete_mark`. Break: in `src/behind.rs`, `eviction`, `for key in keys.iter().filter(|k| view.get(k).is_some()) { removal.remove_including_versions(key); } removal.finish()` becomes `let mut marks = Batch::new(); for key in keys.iter().filter(|k| view.get(k).is_some()) { removal.remove_including_versions(key); let row = view.get(key).expect("held"); let mk = mark_key_in(TABLE_DELETE_MARK, key); let is = view.get(&mk).map(|r| Expected::Version(r.version())).unwrap_or(Expected::Absent); marks = marks.expect(mk.clone(), is).put(crate::draft_in_form(mk, crate::KIND_DELETE_MARK, core_rows::scope::Place::whole_world(row.place.world), &crate::merge::DeleteMark { at: row.stamp.when, by_stamp: false })); } marks.and(removal.finish())`.
- **sole-copy data lost**: A saved image lands into an empty place only; it never lands over a live store. Guard: `copies::tests::an_image_lands_into_an_empty_place_only`. Break: in `src/copies/image.rs`, `land_into_empty`, `if !is_empty_place(view) {` becomes `if false && !is_empty_place(view) {`.
- **sole-copy data lost**: A restored copy that has not joined confirms no erase. Guard: `tests_second_pass::a_restored_copy_that_has_not_joined_sends_nothing_and_confirms_no_erase`. Break: in `src/holding.rs`, `confirm_here`, `if view.get(&key).is_some() || !copy_state(view).joined {` becomes `if view.get(&key).is_some() || false && !copy_state(view).joined {`.
- **sole-copy data lost**: A delete mark from another machine for a project's revisions is refused and the signed revision rows stay. Guard: `tests_third_pass::a_delete_mark_from_another_machine_for_a_projects_revisions_is_refused`. Break: in `src/receive.rs`, `take_mark`, `if marked.table == TABLE_ACT || h.protected.contains(&marked.table) {` becomes `if marked.table == TABLE_ACT {`.
- **owner locked out**: Only a full copy becomes the home machine; a copy at a lesser residence level does not. Guard: `copies::compare_tests::only_a_full_copy_may_become_the_home_machine`. Break: in `src/copies/home.rs`, `level_may_become_home`, `Some(l) if !crate::residence_level(l).may_become_home => Err(refuse(` becomes `Some(l) if false && !crate::residence_level(l).may_become_home => Err(refuse(`.
