# core-memory: notes of the builders

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `address_claim`, `entry_admitted_as_held`. A line below that names one tells how it was; the code stands in the history at 461504815.

`cargo check -p core-memory` after a warm one-line edit: 0.40 s | `cargo test -p core-memory`: 2.76 s | 16,916 lines of Rust

(`tools/crate_seconds.sh core-memory` at the last code commit of the fan-out's fifth run, on the builders' host at 5 jobs, beside other builders; the workspace checks again in 2.41 s after a one-line edit here. At the last code commit of the fourth run: 0.68 s, 4.39 s, 14,217 lines; the workspace in 4.58 s. At the last code commit of the third run: 0.71 s, 3.69 s, 13,742 lines; the workspace in 3.33 s. At the last code commit of the second run: 0.68 s, 4.85 s, 13,159 lines; the workspace in 4.49 s. At the last code commit of the fan-out's four mends: 1.04 s, 5.97 s, 13,110 lines; the workspace checked again in 6.31 s. At the code commit of "the erase marks found by a row's key": 0.78 s, 8.41 s, 12,616 lines; the workspace checked again in 5.88 s. At the last code commit of "three things the joins lean on": 0.46 s, 5.19 s, 12,230 lines; the workspace checked again in 2.58 s. At the last commit of the third mend that touches code: 0.37 s, 5.14 s, 12,071 lines; at the last code commit of the second mend: 0.70 s, 8.24 s, 11,978 lines, on a busier host; the host's load moves the seconds more than the change does.)

## Fan-out, fifth run: three needs of the packs source-import and lane-economy

- memory-v1 | CONTRACT-GAP | medium | cw2r-6 mended for an ENTITY (need SI-ENTITY-FROM-OWN-ROW): `put_entity_with_claims_from_own_rows` reads each source as `put_table_row_in_batch` reads one that stands, so an entity is written from a row of the calling pack's own plain table, is read only by that row's readers and goes with its erase. The entity doors without a pack (`put_entity_with_claims_over`, `_admitted`) refuse such a source as before. `ScopedMemory`'s door for one pack now judges an entity's sources by `gives` (over the body's view AND the whole view), as its table rows are judged, and reads a claim's account row as the Gate's door does. The Gate's door: one call, in the chain's patch.
- memory-v2 | CONTRACT-GAP | light | need LANE-N2 answered by the erase-only bind with ONE change: `bind_goes_with` takes a Record of the pack's own kind as well as an Entity (a family's seats and an arm's reviews are Records). An erase of a project reaches the rows bound to it, and from each of them the rows bound to it in turn; no reader is narrowed. A plain row about a project keeps the by-key rule (`KindDecl::goes_with` naming the project's kind, the row's key starting with the project's id). No change at the Gate: its door calls the same function.
- memory-v3 | CONTRACT-GAP | light | need SI-EDGE: `put_edge_in_batch` puts an edge between two entities of the pack's own kinds that the same batch puts (or that stand and are shown), written FROM both ends, so only a reader of both ends reads it and an erase of either takes it. A pack cannot declare a kind in `memory.edge` yet: `core-pack`'s list of Memory's shape tables (`validate.rs`, `MEMORY_SHAPE_TABLES`) names records, claims and entities only (a line for the lead).

## Fan-out, fourth run: the second reading of the third run, and what packs filed

- memory-u1 | CROSS-NOTION | medium | THE fence of a reach: a key enters an erase's or a delete's reach only where Memory takes a row out by that key when asked (`shapes::is_taken_by_key`), at the one place the walk pushes a key (`lineage::erase_statement_said`). It covers the three ways a key comes in: the parts a held delete mark names, the kinds a kind declares, and the key a lineage row sits under. The same fence stands where an arriving delete mark's parts are landed (`arrived::delete_arrived_by`) and at the one reader of a held erase case (`marks::erase_case`), which the purge, the sweep and the retiring of keys read. Three tests in `tests/memory/another_notions_row.rs`, each seen failing first. A kind of ANOTHER NOTION named in `erased_with` or `goes_with` would no longer be walked into a reach: none is declared today, and that notion's own moves take its rows out.
- memory-u2 | TYPE-GAP | medium | an unknown reading no longer closes a row for good (memory-t2 above, the lead's ruling corrected: it opens again AT THE SAME KEY when written again from one known state). `Lineage::kept_levels` keeps, beside each unknown reading, the highest level a known reading of that source had on the row; `Lineage::join` gives a source the later write read again that write's place and moment at the higher of the two levels, also across an unknown reading. So "a floor only grows" holds by the band, and a source that MOVED closes nothing. What the floor does not hold: a PLACE has no order, so a reader of the source's new place who never reached the old one reads the row written again, on the writer's word that its words are of the source as it stands.
- memory-u3 | TYPE-GAP | light | `kept_levels` is the LAST field of the positional lineage body, not written while empty and read as "none kept" where the bytes end (`stored::legacy_tail`, TRIAL[seam-T16], as a mark's kind): no stored byte of a lineage of today changes (`unknown_reading::a_lineage_with_no_kept_level_keeps_its_stored_bytes_and_a_kept_level_reads_back`). A lineage whose bytes after the seal are no map reads as "none kept": a later known reading then stands at its own level.
- memory-u4 | CONTRACT-GAP | medium | two reads of lineage for a pack's body at Memory's edge: `body_moves::sources_of` (the direct sources of a row the reader is shown, each by its key where shown, counted where not) and `body_moves::rows_written_from` (the rows of the pack's own kinds, shown, that name a shown source directly). `ScopedMemory` answers both; it holds no register, so it judges a row of a plain table by the strictest rule a kind declares (`ScopedMemory::gives`). The Gate's door answers the contract's defaults until its two methods land (a patch handed to the lead).
- memory-u5 | CROSS-NOTION | medium | "its own writer opens a sealed row": `read::read_row_by_one_reader` beside `read_row`, for ONE reader's own value. The rule is Scope's (`sealed_row_opened_by_its_writer`); Memory says which row is the reader's own (the stamp's `who`) and that a row sealed by its LINEAGE is not such a row. `read::read_document_by_one_reader` does the same for the document of a sealed entity, over one fold shared with `read_document` (an edit another person wrote withholds the document whole). `read_row`, `read_rows`, the index and `read_document` are unchanged: a value met into one keeps the caller's name, so the rule must not sit in a read that is handed such a value. The Gate's view judges each reader alone and takes the two new reads with two lines (handed to the lead).
- memory-u6 | ORDER | light | NOT built: "newest first by the log's order" from a pack's seat. A `View` gives the number of its last commit and no position of a row (`WholeView::written_at` is for trusted readers; a narrowed view has none on purpose, NI-12), and a row's stamp holds the recording clock of the machine that applied the write. An order by the log is made where the Store's positions are: at the Gate's door, which can order the rows an act is shown and hand back rows and no number.

## Fan-out, third run: the second reading of the second run, and what packs filed

- memory-t1 | CROSS-NOTION | medium | another notion's row is refused by Memory itself, asked and arriving (memory-f1-c above). The list of the notions' names stands in `core-rows` (`CORE_PREFIXES`, `core_only_table`) because Memory sits below Pack, and stands a second time in Pack until that constant is a re-export; a test of `proofs-host` holds the two equal.
- memory-t2 | TYPE-GAP | medium | an unknown reading stays unknown through `Lineage::join` (memory-f6b above, ruled). What it costs: a row whose source moved to another place, or that one write made from a source in two states, is closed at its key for good; a delete's mark keeps the key out, so its words are written under a new key. What would lift that: every reading of a source kept in the lineage form (memory-f6-b), not built.
- memory-t3 | CONTRACT-GAP | medium | three moves for a pack's body at Memory's edge: `accept_claim_shown` (a person accepts a claim the reader is shown), `withdraw_claim_shown` (by the claim's key), `sources_seen` (how many direct sources of a row are shown, withheld, gone; answered only for a row whose own place, moment and band admit every reader). `ScopedMemory` answers them; the Gate's door answers the contract's defaults until its holder adds its lines.
- memory-t4 | SILENT | heavy | NOT Memory's to mend: the writer's class reaches Memory as the body wrote it. `accept_claim_shown` reads `cx.writer.class`, as `state_claim` and `may_replace` do; a pack's body builds that value itself, the Gate's door hands it on, and the commit compares the writer's id only. The seam is `MemoryCalls::writer` (default `None`); the proved class is the Gate's to fill and to put in place of the body's.
- memory-t5 | CONTRACT-GAP | medium | `KindDecl::goes_with` (need SLATE-CR-2): `lineage::declared_with` reads, beside the `erased_with` of the row's kind, the kinds in force that name that kind from their side. A pack's row keyed by a person goes with the erase and the delete of that person. Nothing sorts or validates the new list yet (the declaration's canonical form and the build of the tables are Pack's).
- memory-t6 | TYPE-GAP | light | `Lineage::grown_by` is public for Replica: one lineage grown by another with its own readings kept. `Lineage::join` stays private: it is the rule for two writes of one row.
- memory-t7 | DOCS-DIFFER | light | `NarrowedMemory::read_document` still answers a shorter text over a view that withholds one edit (the second reading's third LOW line): the door holds the body's view alone and cannot count against a whole view. The Gate's door answers `None` there, proved at the door in the third run.


## Fan-out, second run: what packs filed as needs, and the second reading of the four mends

- memory-n1 | CONTRACT-GAP | heavy | the stored forms of a claim and of an edge (`ClaimBody`, `EdgeBody`, with `BeliefState`, `ApprovalState`, `claim_key`, `edge_key`, `TABLE_EDGE`) are values of `core-rows` and are named here from there; a test in `core-rows` reads the bytes this crate wrote before the move. `DocumentEdit` stays here: a body reads a document whole (`MemoryCalls::read_document`), never an edit.
- memory-f6b | TYPE-GAP | medium | `Lineage::join` keeps the later moment of a source at the HIGHER of the two levels; two readings at two places are unknown (second reading, MED 2). RULED in the third run (unknown stays unknown): an unknown reading on EITHER side of the join stays unknown, since it kept no band to compare. A row closed by a change of its source's place, by one write of two states, or by a source a write could not read stays closed to every write over it; its words open only in a row made anew (`unknown_reading.rs`, two cases that opened at the lower level before). The mark `TRIAL[memory-f6b]` is gone. The price: a pack that keeps a row fresh over a source that moves to another place writes a new row under a new key.
- memory-f4b | FAULT | medium | an entity whose edit was sealed (its entry went with the seal) and whose sealed edit then goes is owed its entry (`index::Upkeep::owe`, drained at tick by `index_arrived`); before, it was found by no word until written again (second reading, MED 1). Nothing is owed while another edit that stays is sealed: the entity stays out as that seal left it, and the index gains no word of the sealed edit. The marker is also owed for an entity whose kind indexes nothing: the kind is not at hand in that move, and the tick then writes nothing.
- memory-f4c | DOCS-DIFFER | light | a sealed edit leaves its entity's entry in the commit of the seal; a later write of the entity indexes every edit that reads, the sealed one included, in an entry that admits no one. The words are then in the index rows again while no search finds them. Leaving a sealed edit out of the indexed text would shift every later splice; not built.
- memory-sq6 | FAULT | heavy | need SQ-N6 of the pack saved-query (a row over an entity put again refused `memory.not_shown` in some runs and taken in others) was the join before memory-f6: two readings of one source that differed met as unknown, and they differed only when the two puts of the entity had different stamps. In a run where both puts fell in one millisecond the row stayed open. `derived_again.rs` holds it with the moments fixed; no judgement of this crate now reads whether two stamps are equal, except `Lineage::add` inside ONE write (memory-f6-b, ruled).

## Fan-out: four mends from the core audit of 2 Dec 2026 (memory findings 1, 4, 5, 6)

What was mended, each with a test that failed first (`tests/memory/asked_key.rs`, `derived_again.rs`, `erased_edit.rs`, `edit_key.rs`):
- memory-f1 | FAULT | heavy | a delete or an erase ASKED for the key of a side row (a lineage row, a mark, an index entry) is refused (`moves::asked_for_content`), and so is a mark that ARRIVES for one (`arrived::marked_row`).
- memory-f6 | FAULT | heavy | a row written again keeps the later write's reading of a source it read again (`Lineage::join`); before, the two readings met as unknown and the row was read by no one for good.
- memory-f4 | FAULT | heavy | every move that takes an edit of a document out builds its entity's index entry again without it, under the same upkeep (`indexing::reindex_entities_losing_edits`).
- memory-f4-s | FAULT | medium | the twin for a seal: an edit sealed because its source was redacted or dropped takes its entity's index entry out in that commit (`moves::seal_derived_keys`); the entity is found by no word while an edit of its document is sealed, as an entry made again would say (TRIAL[memory-17]).
- memory-f5 | FAULT | heavy | a new edit's number is past every number that stands and past every marked key of its writer (`moves::next_edit_key`); the key's layout and every stored key are unchanged.

Not built as designed:
- memory-f6-b | TYPE-GAP | medium | ONE write that reads a source in two states (`written_from = [N, D]` where D's words came from N as it stood before N was written again) stays unknown: `Lineage.sources` holds one reading per source, and "the newer one wins" would show a row that quotes D to a reader D withholds it from, when N's band was lowered in between. It stays closed when it is written again (third run, memory-f6b); a row made anew from one state opens. What would hold both: a lineage form with every reading of a source (a new version of the stored form; an index entry already carries a set of marks). Not built.
- memory-f1-c | CROSS-NOTION | medium | MENDED in the third run: a key in a table of another notion of the core (`core_rows::store::core_only_table`) is refused by Memory itself, asked (`moves::asked_for_content`) and arriving (`arrived::marked_row`), with and without a register (`another_notions_row.rs`). Before, with a register in hand a key outside `memory.*` passed when ANY kind in force declared its table, and the guard stood only in the Gate's three bodies (`not_another_notions`), which can now go.
- memory-f8 | CROSS-NOTION | medium | one person on two machines, apart, still writes ONE key twice (finding 8): both machines hold n edits, both write (entity, n, the person), and when they meet the later stamp stands and the other edit is lost. The key needs a part no second machine uses, and `WriteContext` carries the writer and the moment, not the machine. What would mend it: the Gate's body hands the machine's id in the write context, and a NEW edit's key gets it as a fourth part (a stored key keeps its 74 bytes; `keys::document_key_parts` reads both lengths). The case is the ignored test `edit_key::two_edits_by_one_person_on_two_machines_get_two_keys`.

## Second core wave: the erase marks found by a row's key (what the commit check of every plain put leans on)

One line per point: `id | kind | weight | one line`. It ends cw2s-9 and cw2t-7 below: `TRIAL[cw2-m1-memory-3]` is gone.

- cw2v-1 | CHOICE | medium | A SECOND ROW beside each erase mark, not a new order of the mark's key. A mark's key is its row's key in stored form (the table, the LENGTH of the key, the key); it travels, Replica finds marks by it, and every stored mark is read by it, so a new order would rewrite every mark on every machine at once. The row beside it sits in `memory.erased_by_key` (a kind of that name; it stays on one machine and is kept over a live vault): its key is the DIGEST of the erased row's BARE key (purpose `memory.erased_key`), then the table's name. The erase marks AT one bare key, in whatever table, are one prefix. Every stored mark stays byte for byte.
- cw2v-2 | CHOICE | medium | `kept_out_by_a_mark` keeps its signature and its answers: for each key the put's key hangs on (`hangs_on`, the one rule; the prefixes of the key from its first stored id) one prefix read, and each row found is proved on the mark itself. Rows read for a put under an erased row in a vault of a thousand marks: 3 (the row that says "all there", the row beside the mark, the mark); under no erased row: 1; a key that starts with no stored id: 0. The scan read 1,001.
- cw2v-3 | CHOICE | medium | A vault of BEFORE these rows, and a copy made of the marks alone (the rows stay on one machine), is told from a vault whose rows are whole by ONE row (key `all`): without it the scan of every mark answers, as before, so no mark is missed. The row is written with the rows of every mark in the view by the first move here that makes an erase mark (`erase_begin`, `erase_taken`, the purge, `erase_arrived`), or by `erase_marks_by_key(view, world)`, which the Gate may commit at every `open` (a join; it is empty once the rows are whole, and it writes the row `all` in a vault that holds no mark yet, so that a vault which only ever takes delete marks does not scan them either). Memory starts nothing, so it does not build at `open` itself.
- cw2v-4 | ORDER | medium | Which paths write the row: every erase mark Memory drafts passes `marks::mark_batch` (the mark and, where no erase mark stood, its row, one batch); an erase that ARRIVES where the caller lands the mark row itself (`MarkLanding::ByCaller`, Replica) gets its row in Memory's batch of the same commit, and a repeat writes nothing (RP-2). A delete mark gets none: a delete keeps out its own key only, which is one read of the mark. A way in that would land a row of `memory.mark` with NO move of Memory's in the same commit must commit `erase_marks_by_key` after it. Read in Replica: a unit's mark, the chain of a catch-up, of the owner's archive and of an image over a live vault all pass `erase_arrived`; an image landed into an EMPTY place lands its marks as rows, and the rows beside them with the row `all` are left out there (they stay on one machine), so that place scans until its rows are built: no mark missed. Its merge writes only Replica's own delete marks, none of Memory's.
- cw2v-5 | CROSS-NOTION | medium | `admit_way_in` asks the wider question for an arriving row of a PLAIN table (any table not Memory's): one keyed at or under the key of an erased row is refused `memory.row_erased` by both ways in. In a vault without the row `all` that is the scan of every mark for each arriving plain row whose key starts with a stored id: a cost the arrival did not have before, until `erase_marks_by_key` is committed there.
- cw2v-6 | CONTRACT-GAP | medium | `delete_of_table_row` judges a body's BARE delete of a plain row as the put is judged (a row that stands, of a kind with a reader rule, only where the act's view gave it; else `memory.not_shown`). Nothing calls it yet: the commit check is the Gate's, and the call is a line for the join. Until then such a delete passes.
- cw2v-7 | DOCS-DIFFER | light | NOT DONE: the four moves without kinds keep their names (`delete`, `erase_taken`, `erase_arrived`, `delete_arrived`). `core-replica` still calls `erase_arrived`, `delete_arrived` and, in its tests, `delete`; the short names move when it calls the `_with` forms.
- cw2v-8 | CHOICE | medium | What the new rows hold: a digest of the erased row's key and the name of its table; NOT the key, not the id, no content, no place but the world. So the promise two pack suites hold by name stands as it was (after an erase, no row of Memory's but the erase mark names the erased row): a first form that kept the bare key in the new row's key broke both, and was changed before the hand-in. The rows are kept for good, as the marks are. A body's view gives no row of the table (the Gate's read view gives a body only the tables of Memory's it names).

## Second core wave: three things the joins lean on (the lines the third mend's builder left)

One line per point: `id | kind | weight | one line`. It changes cw2t-1 and cw2t-2 below.

- cw2u-1 | FAULT | light | MENDED: a body that handed `put_table_row` the very bytes of the row that stands at the key (kept from an earlier act) was answered a batch where its reader is not shown that row, and the one word where the row was erased or deleted (what cw2t-2 left). The door (`ScopedMemory`) now judges the row that stands by its reader's sealed scope over the whole view (`plain_row_shown_to`), inside the move at the point of the old refusal (`body_moves::put_table_row_over`), so the order of the refusals is as it was. The core's own `put_table_row` keeps its signature and judges no reader. Test: `fifth_mend::a_body_that_hands_the_very_row_that_stands_unseen_is_answered_as_for_an_erased_row`, seen failing first.
- cw2u-2 | FAULT | light | MENDED, for an erase only (the lead's ruling): an erase of a row that is HELD and whose kind is not in the register in force took nothing declared. `declared_with`: such a row is as a gone row with no kind kept (cw2t-1), and what every kind in force of its table declares goes with it. A delete of such a row takes nothing declared, as before. Test: `fifth_mend::an_erase_of_a_held_row_takes_what_every_kind_of_its_table_declares_when_its_kind_is_not_in_the_register`, seen failing first.
- cw2u-3 | CONTRACT-GAP | light | NEW, for the Gate's piece that tells a pack of changes: `read_row_ignoring_archive(view, scope, key)`, the scoped read with the archive mark alone ignored ("would this reader be given the row but for its archive?"). A row that is sealed and archived is judged at the sealed band, as any sealed row; a deleted row and a row at any stage of its erase are never given; it lifts no mark. It is no entry of `MemoryCalls`: no body asks it. A row of a plain table needs no such read: it carries no archive mark (`archive` refuses a table that is not Memory's content), and `plain_row_shown_to` reads none.
- cw2u-4 | FAULT | light | NOT NOW (the lead's word): an erase finds what goes with a row through the kinds IN FORCE, so where no kind in force of the row's table declares the rows (the pack is gone and no other kind of that table names them) nothing is found by a kind: a mark keeps the kind's NAME, not what the kind declared. A whole mend would keep on the delete's and the erase's mark the names the kind declared as erased with it when the mark was written, and an erase would read them from the mark wherever the register no longer holds the kind.
- cw2u-5 | CROSS-NOTION | light | NOT NOW (the lead's word): the fallback of cw2t-1 and cw2u-2 reads the register of THIS machine, so two machines with different registers can take different rows for one erase, the machine without the pack the wider set; the marks of the rows taken travel, so the copies meet at the wider set. A whole mend would keep on the erase's mark the declared names the erase was first walked with (the field of cw2u-4), so that every machine walks one erase by one set of kinds, whatever its own register holds.
- cw2u-6 | CROSS-NOTION | light | LEFT of cw2u-1: the door holds ONE sealed scope, the caller's value met with everyone the answer reaches, and Scope's rule for a kind read by `ReaderRule::SubjectAndOwner` reads the reader's name from the value it is handed. So the door counts a row that stands as shown when the CALLER is its subject, also where another reader of the answer is not shown it; the Gate's view judges each reader alone and does not give such a row, so only a body that hands the row's very bytes meets this. Closing it wants the door handed each reader's value, which the seam's sealed scope does not hold.

## Second core wave: the third mend, after the reading of the second

One line per point: `id | kind | weight | one line`. It changes cw2s-3, cw2s-7 and cw2s-9 below.

- cw2t-1 | FAULT | medium | MENDED: an erase of a row that is GONE took nothing declared when the kind its mark kept (cw2s-7) was not in the register in force (its pack removed, the kind renamed, a machine without the pack). `declared_with`: such a kept kind counts as no kind kept, and what every kind in force of the row's table declares goes: too much rather than too little. Proved by `fourth_reading::an_erase_of_a_gone_row_takes_what_every_kind_of_its_table_declares_when_its_kept_kind_is_not_in_the_register`, seen failing first.
- cw2t-2 | FAULT | medium | MENDED: `put_table_row` asked the view its CALLER hands in whether a row stands at the key, so a view of the body's own making and the true view, in two calls, told a row that stands unseen from an erased or a deleted one (cw2s-3 promises one word). Whether a row stands is asked of the side rows, and the body's view counts only where it gives the very row that stands there (all its bytes: a version is an id of them). Proved by `fourth_reading::two_calls_with_two_views_do_not_tell_a_row_that_stands_unseen_from_an_erased_or_a_deleted_one`, seen failing first.
- cw2t-3 | CONTRACT-GAP | light | NOT MENDED, left of cw2t-2: a body that hands every byte of the row that stands (kind, place, stamp, body) is answered a batch where that row is not shown to its reader. The door would judge the row that stands by its reader's sealed scope over the whole view (`plain_row_shown_to`) at the same point.
- cw2t-4 | CONTRACT-GAP | light | NOT MENDED, left of cw2t-1: the fallback reads the kinds IN FORCE on this machine. Where no kind in force of the row's table declares the rows, and for rows of a kind that is itself not in force, an erase finds nothing by a kind; and a row that is HELD under a kind the register does not hold takes nothing declared, as before. The mark keeps the kind's name, not what the kind declared.
- cw2t-5 | CHOICE | light | The door's check of "the pack's own kind" reads the table's name on a kind the body hands in (cw2s-2): a first refusal, and the doc line of `for_reader_with_side_rows` now says the commit check stays the judge. The signature is unchanged; the join hands the door the pack's declared tables.
- cw2t-6 | CHOICE | light | A rewrite of a plain row is refused while a source it ever named is ARCHIVED (cw2s-4 named the hidden and the deleted): said in the doc line of `put_table_row`, not changed.
- cw2t-7 | TRIAL | light | TRIAL[cw2-m1-memory-3] (cw2s-9) stays: a mark's key is its row's key in stored form (the table, the LENGTH of the key, the key), so no prefix of the mark table selects the marks of the keys under one stored id, and the erased row's table is not known to the move. The table of erase marks by the row's key is left to build, before the commit check asks `kept_out_by_a_mark` for every put.

## Second core wave: the second mend, after the reading of the first

One line per point: `id | kind | weight | one line`. It changes cw2r-1, cw2r-2, cw2r-3 and cw2r-5 below.

- cw2s-1 | FAULT | heavy | MENDED: the boundary of a key in parts (cw2r-5) made an erase and a delete MISS a row whose key does not keep the rule (`<id>print`: a bare draft in a body's batch passes no check of its key). `hangs_on`: a longer key that keeps the rule of parts hangs only where a part begins; one that does not hangs on every key it starts with, as before the boundary. The Gate's commit check must refuse a NEW plain row whose key is not in parts, so that the second arm empties.
- cw2s-2 | CHOICE | medium | The door with side rows is made for ONE pack (`ScopedMemory::for_reader_with_side_rows(reader, side, pack)`): a kind whose table is not under the pack's name is refused (`memory.wrong_shape`) before anything is read. It replaces cw2r-2's "it reaches nothing else through it", which no code held.
- cw2s-3 | CHOICE | medium | Of what `put_table_row` reads in the side rows a body is answered ONE word and one sentence (`memory.not_shown`, `body_moves::cannot_be_made`): for an erased row, a deleted one, a key that hangs on an erased row's key, a row that stands and that the body's view does not give, and a lineage that is sealed, does not read or names a row the reader is not shown. It replaces the two words of cw2r-3 for a body; the core's own moves and an arrival still answer `memory.row_erased` and `memory.row_deleted`.
- cw2s-4 | CHOICE | medium | A body's rewrite of a plain row joins the row's old lineage only when the reader is shown every row it names and it is not sealed; else the rewrite is refused. So a batch that is answered holds no byte of a lineage its reader was not shown, and a row whose source was since deleted is not rewritten by a body.
- cw2s-5 | CHOICE | medium | In a plain put through the door a row counts as shown only when the sealed scope also admits it over the whole view: the `view` a move is asked with is the body's to hand in. The other moves of the door still judge over the handed view alone (they read nothing beyond it).
- cw2s-6 | CHOICE | medium | `NarrowedMemory` makes no write that carries a document (`memory.side_rows_not_handed`): through a view it trusts, a document its reader is not shown reads as empty. `ScopedMemory` judges each edit by its reader.
- cw2s-7 | CHOICE | medium | A delete's mark AND an erase's mark keep the NAME of their row's kind (`Mark::kept_kind`), filled in one place (`marks::mark_draft`: as the mark says, else from the row while it stands, else from the mark it replaces). The walk of an erase reads it for a row that is gone: both orders of a delete's and an erase's mark, and the erase heard again (it is walked each time a later form of its mark arrives), end with the same rows. Every kind of the row's table counts only where no kind was kept. It replaces cw2r-1's "its mark keeps none".
- cw2s-8 | TRIAL | medium | TRIAL[seam-T16], one more place: a body of Memory is positional, so the new field is the LAST of `Mark::Deleted` and of `Mark::Erased` and has a reader (`stored::legacy_tail`) that takes the end of the bytes as "not kept". A mark written before the field reads; a mark with no kind is written as the same bytes. A `Mark` is nested in no other stored value. When Memory's bodies are stored forms with names the function goes.
- cw2s-9 | TRIAL | medium | TRIAL[cw2-m1-memory-3]: `put_table_row` refuses a key that hangs on a key which carries an erase mark, in whatever table, found by a scan of every mark (a mark's key begins with its row's table). A table of erase marks by the row's key is left to build. `kept_out_by_a_mark` is the same question for the Gate's commit check of a bare draft.
- cw2s-10 | CONTRACT-GAP | medium | NOT MENDED: a plain row that ARRIVES from another machine under the key of an erased row is admitted (`admit_way_in` reads the mark of the row's own key). MENDED in the same run: where a machine never held a row and holds no mark of it, the walk of an arriving erase reads the kind the arriving mark carries (`erase_statement_said`), so every kind of the table counts only for a mark that kept none.
- cw2s-11 | CHOICE | light | The walk is told whose it is (`Walk::Erase(reading)`, `Walk::Delete`), also at `erased_with`: the switch TRIAL[memory-9] decides only what an erase does to a row derived before it.

## Second core wave: the mend after the second reading of the body's moves

One line per point: `id | kind | weight | one line`.

- cw2r-1 | CHOICE | medium | A row that is gone (deleted before its erase, or never held on this machine) has no kind to read and its mark keeps none, so the walk takes what EVERY kind in force of the row's table declares in `erased_with`. Under a gone entity this also takes a row of a kind that another entity kind declares, when it hangs on that key: the erase errs toward taking. Only an ERASE reads it so (the walk under `DerivedOnErase::ErasedWithSource`): a delete's mark heard again takes no row written under the deleted row's key since (ME-10), and a delete mark that arrives where the row was never held takes nothing declared.
- cw2r-2 | CHOICE | medium | `put_table_row` takes `SideRows` (the Gate's whole view) beside the body's view and reads the plain row's mark and lineage row there, nothing else. `ScopedMemory::for_reader_with_side_rows` is the door for a body that puts plain rows; `ScopedMemory::for_reader` and `NarrowedMemory` refuse the move (`memory.side_rows_not_handed`). The type cannot tell a whole view from a narrowed one: handing the body's own view as `SideRows` brings the fault back.
- cw2r-3 | CHOICE | medium | A deleted plain row follows the rule of a record (ME-4): a later put does not make it again. An erased one is never made again.
- cw2r-4 | CHOICE | medium | `delete_with` answers the statement of what its batch takes; a `Reached` carries the row's writer and place for the judgement, skipped where the statement is written (`#[serde(skip)]`): a kept statement names keys, kinds and reasons.
- cw2r-5 | CHOICE | light | A row hangs on another by key only where a part begins after that row's whole key (`hangs_on`): nothing, a part begun by `KEY_PART` (`/`), or one more stored id after a key of whole stored ids. `put_table_row` refuses a key that starts with a stored id and is not in parts. `KEY_PART` and `key_in_parts` are the seam's (`core_rows::store`, beside `subject_of_key`).
- cw2r-6 | CONTRACT-GAP | light | A source that is itself a row of a plain table is refused (`lineage_for`: `memory.source_not_memory`; the doors show only content rows). Not mended: judging it needs the source kind's declaration at the door and a source mark for a row with no level.
- cw2r-7 | CHOICE | light | A body's document write replaces the document whole and is refused (`memory.not_shown`) when one edit of the entity is not shown to its reader; an edit of a document is no source of a body's move.
- cw2r-8 | CROSS-NOTION | light | `ReaderRule::SubjectAndOwner` is not refused in this crate or in Scope: the place where kinds are validated is the seam's. Until the subject's id is settled a pack should not declare it.
- cw2r-9 | SILENT | light | `erase_begin` (the two-commit path, TRIAL[join-T11]) still has no form with the kinds in force, as the first run noted.

## Second core wave: a body's moves beyond a record, what goes with an erased row (needs G85, G95)

One line per point: `id | kind | weight | one line`.

- cw2m-1 | CONTRACT-GAP | medium | A claim's subject must already be in the view. `put_entity_with_claims` puts an entity and claims ABOUT IT in one batch; a claim about an entity that ANOTHER move of the same act puts, an edge between two entities of one act, and the restore of an archived entity in the write that mentions it (need G129) are not built. Two moves about different rows do join: two entities with documents, built over one view, were applied as one commit and both found (run once by hand, no test kept).
- cw2m-2 | CHOICE | medium | A body's move REFUSES a source its reader is not shown (`memory.source_not_shown`, one word for withheld, never there and not shown); the core's own moves (`lineage_for`) still record such a source as unknown, which admits no one.
- cw2m-3 | CHOICE | medium | `erased_with` reads a declared kind two ways and needs no mark on the declaration to choose: a row of that kind goes with a row when its key starts with the row's whole key (the row's key must start with a stored id, so a short key of a plain table is never taken as a prefix) or when its lineage names the row. Memory's side kinds in a list (lineage, archive mark) are skipped: they go with their row by its key in every removal.
- cw2m-4 | CHOICE | medium | A delete follows parts and declared kinds and no other lineage (TRIAL[memory-12] stands); an erase follows all lineage as before, so for an erase the declared list adds the rows by key prefix.
- cw2m-5 | CROSS-NOTION | medium | The moves without the kinds in force (`erase_taken`, `delete`, `erase_arrived`, `delete_arrived`, `erase_begin`) are kept beside the `_with` forms until the Gate and Replica hand the kinds in; then they go. `erase_begin` (the two-commit path, TRIAL[join-T11]) has no `_with` form.
- cw2m-6 | FAULT | medium | MENDED here: a rewrite of an entity expected the entity's row and not its lineage row, so for a kind that indexes nothing a seal written between the body's view and its commit was written over by the rewrite's lineage (the test `a_rewrite_of_an_entity_built_before_its_seal_is_refused_and_the_seal_stands` committed over the seal before the mend). `put_entity_in` and `put_table_row` now expect the lineage row as read. A record's and a claim's lineage is written once at birth, under the row's own "absent".
- cw2m-7 | CONTRACT-GAP | light | `put_entity_with_document` answers `memory.row_exists` for an entity that is archived (the reader is not shown it): a new mention does not restore it in the same write (need G129).
- cw2m-8 | TYPE-GAP | light | `level_of` answers `None` for the lineage row of a plain table's row (the row it is about is no content row): a reader of side rows must take the plain row's band from its kind's rule, not from this.

## Core wave, fifth run: where the graph pays, the arrival's call checked, the second reader's MED lines

One line per point: `id | kind | weight | one line`.

- cw5-1 | MEASURED | heavy | The graph was slower than the scan at the old threshold (1,024 nodes), and the measurement in a release build (the build the engine ships; the workspace sets no release profile of its own) says why: THE BEAM IS AS WIDE AS THE SPACE. With 64 neighbours and a search beam of 128 one search reads 994 of 1,000 vectors, 1,859 of 2,000, 3,401 of 5,000, 4,580 of 10,000 and 5,540 of 20,000 (random vectors of 64 numbers, recall at 10 = 1.000 at each, 0.996 at 20,000), so under some thousands of vectors the walk reads every vector the scan reads and pays a point read, a set of visited names (64 names checked for each node it widens) and its heaps on top. Through the Store a vector read by the graph costs two to three times one read by the scan, and one search took, graph against scan: 1,000 vectors 2.5 ms against 0.8 ms; 2,000 7.3 against 3.5; 4,000 6.1 against 3.8; 8,000 9.1 against 8.9 (recall 1.000; `the_time_of_one_search_by_the_graph_and_by_the_scan_through_the_store`, `src/index/tests/graph_store_time.rs`). Over maps without a Store (`the_size_from_which_one_search_by_the_graph_is_faster_than_the_scan`, `src/index/tests/graph_recall.rs`; both paths copy each vector they read, the stand-in for a decode) the scan is cheaper still per vector: 1,000 1.9 ms against 0.06; 5,000 2.4 against 0.35; 10,000 5.1 against 1.8; 20,000 6.0 against 3.2. DONE: (1) the mend that was cheap: the graph's search decoded each vector entry three times (the walk's port, the admission, the score) and now once (`SearchedGraph` in `index/vector.rs`); (2) `GRAPH_FROM` set where the numbers put the crossing through the Store: the two paths are even at 8,000 vectors, and above it the graph reads an ever smaller share of the space, so 8,192. Longer vectors (the hosts' embedders give hundreds) make each read dearer for both paths alike and the walk's own cost does not grow, so the graph pays earlier with them: 8,192 is the bound from short ones. NOT DONE: a measurement through the Store above 8,000 vectors (each fill through the Store takes tens of milliseconds; 8,000 took eleven minutes to grow); the cost of the size check (`nodes_up_to(GRAPH_FROM)` reads up to 8,192 node keys per search of a space under it; through the Gate's view the whole tail of the range until the limit reaches the Snapshot). A narrower beam brings the crossing down at some recall: beam 64 reads 2,893 of 10,000 vectors at recall 0.990 and 2,379 of 5,000 at 0.996; at 20,000 it falls to 0.950; beam 32 falls to 0.902 at 10,000. The beam stays the old engine's 128 here; a narrower one is the lead's word (LEAD.md GRAPH-CROSSING).
- cw5-2 | CROSS-NOTION | heavy | Replica's landing of a vector entry (`core-replica/src/receive.rs`, `with_vector_node`) joins `index::vector_arrived_over` rightly: on both paths that land the row (the set-aside that keeps a merged row, and the main path), only when the row landed, only for `memory.index.vector.entry`, only on a machine that keeps an index, and with the space read from the row held BEFORE the landing (`view.get` taken before the batch). A vector never travels as a companion row (only the lineage does), so no third path lands one. What is still open is the Gate's: the drain of the owed fill needs an embedder port (cw5-5).
- cw5-3 | CONTRACT-GAP | medium | The second reader's MED on `index/upkeep.rs` (a fill that lands after a removal's view writes a vector and a node of a space the removal does not know, and the removal deletes the vector and leaves the node) does not hold: the removal reads the vector through `Upkeep::read`, which expects it as read (absent, or at its version), so such a removal is refused as stale, and built again it takes the vector and its node out. Held by `a_removal_built_before_a_fill_landed_is_refused_as_stale_and_no_node_outlives_its_row` (`src/index/tests/removal_after_fill.rs`), which fails when that expectation is taken out. The comment at the place now says so.
- cw5-4 | TEST-CONDITION | medium | Baseline `me_8_after_removal_no_index_row_names_the_row_and_the_counts_are_as_before` (`src/index/tests.rs`): its condition was changed in the fourth run (cw4-1, the lists mended lazily) and is recorded here as the second reader asks. It holds as before that no index row's key or body names a removed row and that every other index row, counts included, is as before; for the rows of the vector graph it holds the SET of nodes as before and that a list names a node or a removed row (until the next fill that rewrites the list, bound 64 names per list). An immediate clean-up of the lists would need the writer to read and expect the neighbours' lists, which is what cw4-1 took away (two removals of different rows refused each other).
- cw5-5 | CROSS-NOTION | medium | `index::vector_relink(view, marker_key)`, beside `vector_fill`: with no embedder, it links the node of a vector that is there for the row's text in the vector's OWN space (a vector that arrived from another machine), and gives `NoAnswer` (the marker stays) when a vector must be made. It is the step the Gate's drain of vector markers takes when the host has no embedder port (the second reader's MED on that drain); `vector_fill` and it share the link (`link_held`). Test: `with_no_embedder_an_arrived_vector_of_the_text_is_linked_and_a_vector_still_to_make_waits`. NO CRATE CALLS IT YET (a line for the Gate's builder).

## Core wave, fourth run: the lists of the vector graph mended lazily, the arrival on values, the recall measured

One line per point: `id | kind | weight | one line`.

- cw4-1 | CONTRACT-GAP | heavy | Takes cw3-10's remedy and the second reader's HIGH on `index/upkeep.rs`. A writer that takes a vector out (a removal, an archive, a delete, a new text) deletes the vector's own node by its key (`vector_rows::node_gone`) and reads and expects NOTHING of the graph. So (1) a pack's body, whose view shows its vector and never a node, still takes the node out, and the Gate's commit check admits that delete (its key ends with the row's encoded key); (2) two writes of different rows built on one moment no longer refuse each other over the graph: the test of the third run is turned round (`of_two_removals_built_on_one_moment_both_apply_and_no_search_answers_a_removed_row`). A write that keeps the vector (the same text) leaves its node as it is, with the place it was linked with (a node row is given to no reader, and it goes by its key with its vector). THE LAZY MEND: a neighbour's list may still name a removed row. The search steps over the name (it has no vector: one read that finds nothing), and the next fill that rewrites that list drops every name with no vector of the space (`SpaceGraph::link`). BOUND: a list holds at most `Sizes::DEFAULT.neighbours_max` (64) names, so a search pays at most 64 empty reads for each node it walks; a name stays until a fill links a node next to that list's node. Tested by `a_list_that_names_a_removed_row_loses_the_name_when_a_fill_rewrites_it` and, with a view that shows no node, `a_removal_and_an_update_over_a_view_that_shows_no_node_take_the_node_out`. THE COST: the former neighbours of a removed node are no longer linked again (cw3-4's reinsertion is gone from the writer's commit), so a graph that loses many nodes and gains none loses paths; the recall below is of a graph with no removal. Only the fill, the index's own step at tick, rewrites lists, each expected at the version it read (a refused fill keeps its marker for the next tick).
- cw4-2 | CONTRACT-GAP | medium | The graph's entry point is the first node by key. The vector leg asks the graph only when that entry has a vector of the space (`SpaceGraph::usable_entry`); otherwise it scans. With cw4-1 a node goes in the commit that takes its vector out, so the entry has one; the check is for a node left by a write that could not see the vector.
- cw4-3 | CROSS-NOTION | heavy | `index::vector_arrived(view, row)` reads only the held vector's space through the view; `index::vector_arrived_over(row, held_space)` is the same move on values (reads nothing, expects nothing): the held vector's node goes by its key and the vector work is owed. Its caller is Replica's landing of a `memory.index.vector.entry` row (the hand-in has the exact line); the fill of the owed marker links the arrived vector's node without asking the embedder.
- cw4-4 | CONTRACT-GAP | light | Two first fills of one space built on one empty moment would both apply and leave two nodes that do not know each other (the second reader's MED on `vector_rows.rs`). Not mended here: a row every first fill expects would outlive the last node, and ME-10 (`me_10_removing_entries_again_changes_nothing`) holds that no index row is left when every row is removed. The Gate's tick fills the markers one commit at a time, each on the moment after the last, so it does not arise there.
- cw4-5 | MEASURED | medium | The recall of the graph against the scan, at the sizes and the beam shipped (`Sizes::DEFAULT`: 64 neighbours, insert beam 200; search beam 128), on random vectors of 64 numbers, 50 queries, recall at 10, the kernel over maps (no store), a release build: 5,000 vectors, recall 1.000, one search by the graph 2.70 ms, by the scan 0.30 ms; 20,000 vectors, recall 0.996, the graph 3.43 ms, the scan 1.41 ms. At these sizes the beam of 128 with 64 neighbours walks much of the graph: the recall is near full and one graph search costs MORE than the scan. The graph's time grew by a quarter from 5,000 to 20,000 and the scan's by nearly five times, so by these two points the scan stops being the faster near 50,000 vectors; `GRAPH_FROM` (1,024) is far below that. A measurement through the Store (a decode for each list and each vector) is not made. The selector through the door is held by `the_search_takes_the_graph_from_its_threshold_of_nodes_and_the_scan_under_it` (`src/index/tests/graph_selected.rs`, ignored: 1,024 fills take over two minutes in a debug build). The tests are `the_recall_and_the_time_of_the_graph_against_the_scan_on_5000_random_vectors` and `..._20000_...` in `src/index/tests/graph_recall.rs`, ignored (minutes in a debug build): `cargo test -p core-memory --release --lib graph_recall -- --ignored --nocapture`. The scan's time is the cosine of every vector and a sort; the graph's is the beam's walk over a map. Neither is the time through the Store.
- cw4-6 | SILENT | light | The graph's admission (`score_by_graph`) only says yes or no; the scores are taken from the nodes the beam gives, so a node the beam let go of scores nothing (the second reader's MED on `index/vector.rs`).
- cw4-7 | SILENT | light | The node range of a space ends at the space's last key (`stored_nodes`), so a view that reads a range for real reads no node of another space (the second reader's MED on the Gate's view, the part that is Memory's).
- cw4-8 | TABLE-GAP | light | `moves::archive` of a sealed row that has no archive mark puts the mark back and leaves the seal: the inverse of cw3-7's restore, which the Gate declares (`the_archive_of_a_sealed_row_puts_the_mark_back_and_the_seal_stands`). Beside the table, like the restore.

## Core wave, third run: the old-fix properties, the vector graph serves, the second reader's lines

One line per point: `id | kind | weight | one line`.

- cw3-1 | CONTRACT-GAP | heavy | Ruling "retrieval has one executor": the vector leg of the one search (`index/vector.rs`, `score`) asks the graph of the query's embedding space when that space has `GRAPH_FROM` (1,024) nodes or more and the query asks for no more hits than a beam gives (`vector_graph::BEAM_SEARCH`, 128); otherwise it scans every vector of the space. No caller chooses and there is no second door. Either way a row's score is its own vector's cosine; a row the words already scored gets its vector's score by a read of that one vector, so only a row found by its vector ALONE can differ between the paths. STATED RECALL: the graph gives the nearest admitted vectors its beam reaches from the entry point; where the beam holds every node (a space smaller than the beam) the two paths give the same rows in the same order with the same scores, which the property test `the_graph_of_a_space_and_the_scan_of_its_vectors_give_the_same_rows_in_the_same_order` holds over random small spaces with hidden and removed rows. NOT MEASURED: the recall on a space larger than the beam, and the choice at 1,024 through the door (a test of it writes a thousand rows; the two paths are compared directly).
- cw3-2 | TYPE-GAP | heavy | The graph's rows: table `memory.index.vector.node`, keyed by the embedding space and then the row, body the list of neighbours (`index::NodeEntry`, `index::node_key`); it stays on one machine like every index row but the vector. No row is shared by a space's writers: the entry point is the first node by key (one range read) and the size is a range read up to `GRAPH_FROM`. A node is linked by `vector_fill` in the commit that writes its vector and taken out by `Upkeep` in the commit that removes the vector (a delete, an erase, a new text), every changed list expected at the version read. `index/vector_rows.rs` is the port over a view.
- cw3-3 | CROSS-NOTION | heavy | A vector ARRIVES from another machine as a row landed outside Memory's upkeep. Two of its three cases need nothing: one that lands before its row is indexed here is kept by the upkeep, which links its node; one that lands while the row's vector work is still owed gets its node from the fill of that marker (`vector_fill` links the node of a vector that is there without one). The third does: a vector landed OVER a vector this machine holds, possibly of another embedding space, leaves the old node in the old space's graph (it would outlive an erase of the row) and has no node in its own. `index::vector_arrived(view, row)` is what that landing joins to its batch: the held vector's node leaves its graph and the vector work is owed. NO CRATE CALLS IT YET (a line for the lead). `owe_vectors_again` owes the same work for every row, so it also makes a graph again.
- cw3-4 | CONTRACT-GAP | medium | A node taken out: each node that was linked to it is put again, so what the gone node held together is linked through the nearest that are left (at most 64 inserts for one removal). The old engine's rebuild (`crates/oneiron/src/hnsw/rebuild.rs`, `one_way.rs`) is not brought.
- cw3-5 | CONTRADICTION | medium | Card T31 under a beam (`CHOICE[T31]` in `index/vector.rs`): a row the reader may not see is walked over and never given, and moves no score and no count; it can move WHICH rows the beam reaches. "As if the hidden row did not exist" is exact on the scan path and inside the beam, not beyond it.
- cw3-6 | CROSS-NOTION | medium | A node row names rows its reader may not see, so `index::entry_of` reads none and no narrowed view gives one: behind a view the Gate narrowed a space has no graph and `search_narrowed` scans, exact as before. The node table is in `INDEX_TABLES`, so its kind is declared with the others.
- cw3-7 | TABLE-GAP | medium | Resolves cw2-12: `moves::restore` lifts the archive mark of a row that was archived and then sealed and leaves the seal; the Owner then reads it. The table of "whether a row is still there" has no row Restore from Sealed: the move is taken beside the table, for this one case.
- cw3-8 | TYPE-GAP | light | The index admission is a judgement on values: `index::row_admitted_as_held(scope, of, held)` and `index::entry_admitted_as_held(scope, key, row, held)`; the scan layer fetches the lineage (`admitted_now`). `entry_admitted` stays as it was for its callers.
- cw3-9 | SILENT | light | The vector score is the leaf's `cosine_similarity`, one rounding: `1 - distance` rounded a small positive cosine to no hit. The leaf's `PreparedCosine::similarity` is not public, so the scan no longer prepares the query once.

- cw3-10 | FAULT | heavy | What the graph costs the upkeep, shown by the test `of_two_removals_built_on_one_moment_the_second_is_refused_as_stale_and_no_list_names_a_removed_row`: a node's list is a row its neighbours' changes rewrite. A fill links one node at tick, one commit at a time, and a new row has no node until its fill, so gate G1's two cases (two records in one batch; two writes one after the other at one place) are untouched and pass. But a removal or a new version of a row that HAS a vector rewrites its neighbours' lists, each expected at the version read; two such changes built on one moment, of rows that are neighbours (in a small space, any two), no longer both apply: the second is refused as stale and must be built again. Before this run they were independent (the fourth pass took the shared count row out for the same reason). The remedy, if that refusal is not wanted: the removing commit deletes only the row's own node, and the neighbours' lists are work owed at tick.

## Old-fix properties

The ids are those of brief 08's table (the old engine's fixes, as properties). A property with a test is named in that test's
doc comment by its id; `tests/memory/old_fix_properties.rs` holds the three that had no test of their own (ME19, ME27, ME30). The
lines here are the properties, or the parts of one, that have no test in this crate, and why.

- ME20 | fell away from Memory | Memory has no hold: a legal hold is a copy's state, and `core-replica` keeps it (`src/copies/`, its test names ME20). What Memory keeps of it: a scrub that could not finish is recorded with what it left (`erase_steps::sweep_step_scrubbed`, held by the test of card T11), and a row under an erase mark is refused by every way in (`life::admit_way_in`), a hold included.
- ME21 | the mechanism no longer exists | The old engine kept a body or a version apart from its row and counted the references that pinned it. Here a body is in its one row (ME6) and a version is a row of its own with its own lineage; nothing is shared by reference, so no purge waits on a count of pins. What an erase removes is decided by lineage alone (`lineage::erase_statement`).
- ME18 | part | "Distinguishes a storage failure": a failure of the Store is the Store's refusal and reaches the caller as it is; Memory records only what a scrub left and whether this machine swept. The other parts are held by the test of card T11.
- ME24 | part | "Only the attesting machine, after signing": which machine speaks is proved by the Gate before the move is called, and the signature is the Gate's; Memory's move takes the machine as a value. The parts Memory holds (after the cleanup, added and never written over) have tests.
- ME27 | part | Memory has no advisory size: no move refuses or cuts a text or a cohort at a length, so "internal pages" has nothing to page. Held by the long text indexed whole and by the cohort of arrived rows.
- ME30 | part | The old queue in memory (`crates/oneiron/src/embed/space.rs`) is not brought: the queue is the Store's markers, one for each row, so "in order" is the order of the markers' keys and a blocked row is a marker that stays. Held by the two tests that name ME30.
- ME12 | part | "Only deletes archived rows whose revision and archive mark still match the preview" has no test: Memory has no purge of archived rows by a preview. An archive is a mark that a restore lifts; a delete is its own move.

## Core wave, second run: the two seams, the old word score, the graph walk's rounds, the vector graph as a kernel

One line per point: `id | kind | weight | one line`. Old code is named by its path in the old repository.

- cw2-1 | TYPE-GAP | heavy | The sealed reader scope is the seam's value now: `core_rows::scope::ReaderScope`, an opaque box (`holding`, `held`). Memory seals a type of its own into it (`narrowed::Sealed`, private) and opens only that type, so a `ReaderScope` made anywhere else admits no row and no holder reads a sight out. `ScopeSeal` (a trait of Memory on the seam's type) gives `ReaderScope::sealed(scope)` and `less(place, from)`. It is a box and not a struct over `ScopeValue` because the pack contract names all of `core-rows` again, so every public constructor there is in a pack's reach. `TRIAL[seam-1]` is resolved.
- cw2-2 | TYPE-GAP | medium | `Query::vector_space` (the seam) names the embedding space of a query's vector; the vector scan compares a row's vector only with a query of its own space, with the leaf's prepared cosine, once per query. A query that names no space is of the space of an embedder that names none. `index::vectors_owed_in(view, space)` counts what is left of a backfill after `owe_vectors_again`: the host serves a new space only when it is 0 (ME29); until then the old space still answers.
- cw2-3 | CONTRACT-GAP | heavy | The word score is the old engine's BM25F (`crates/oneiron/src/bm25/scoring.rs`): for a term, one sum over the analyzer's four channels (surface 1.00 with b 0.75, stem 0.35 / 0.65, normalised overlay 0.55 with no length rule, character n-gram 0.45 / 0.30; `crates/oneiron-store/src/config/bm25.rs`), each frequency over its own channel's length rule, then one saturation with k1 1.2. A posting and a word document count by channel (`ByChannel`); a channel's mean length is over the rows that have text in it. Not brought: a weight per query term, the "plus" formula's delta, and the old codec (a posting is a row of the Store here, not a packed value of one key). The weights are constants (`index::CHANNELS`).
- cw2-4 | SILENT | medium | The corpus guard holds with no word document at all: a term's own rows are the least the corpus is taken as, so postings whose documents are lost still score (RT22).
- cw2-5 | FAULT | heavy | An index entry keeps the marks of its write. A row whose lineage stopped reading after it was indexed was still scored and counted from its entries, while the scoped read admits no one to it. `Narrowing::admits` now also asks the row's lineage as it stands (one read of the lineage row for each entry that the marks admit). The Gate's view gives index rows by `index::entry_admitted`, which has no view to ask: it should ask `lineage_held` too.
- cw2-6 | CONTRADICTION | medium | Ruling "a sealed row is sealed from everyone else, and the Owner opens it", its limit made exact: a row sealed because a source was erased or dropped by retention is unproved for every reader, the Owner included, whatever marks its lineage arrived with; only a seal by redaction is opened by the Owner. A sealed row that is also archived stays out of every read. A source whose own lineage does not read makes a lineage built on it unproved.
- cw2-7 | CONTRACT-GAP | medium | The graph walk has the old engine's round maths (`crates/oneiron/src/ppr/walk.rs`): in a round a node sends `1 - RESTART` of its mass along the edges that leave it and the same again along the edges that enter it, each direction normalised by its own weights; `RESTART` of the round's mass returns to the seeds; a node's weight is the mass that reached it over all rounds. Cut: the edge gate, the hop count, the shared cache, the push threshold, seed weights and the salience multiplier. Memory's edges carry no kind, so there is one group for each direction where the old walk had one for each kind and direction. The restart share is still a constant (`TRIAL[memory-index-8]`).
- cw2-8 | CONTRACT-GAP | heavy | The old vector graph (`crates/oneiron/src/hnsw/`: one list of neighbours for each node, links held from both sides, a beam from one entry point) is ported as a kernel behind a narrow port, `index::vector_graph`: `GraphRead` in, `GraphChange` out, sizes handed in, every tie by key, a search that walks every node and gives only those its caller admits. IT DOES NOT SERVE: the plain search still scans (`TRIAL[memory-index-3]`). The join needs four answers: (1) what a narrowed view gives of a node's row, which names its neighbours; (2) a vector that arrives from another machine has no node here; (3) a delete does not link a node's neighbours to each other, so a graph can fall apart and then misses rows silently (the old engine rebuilt: `hnsw/rebuild.rs`, not brought); (4) card T31: under a beam a hidden row moves no score but can move which rows are found.
- cw2-9 | TYPE-GAP | light | `read::read_page` with `read::Cursor` is the one cursor of Memory's listing read (the narrowing before the cut; a cursor names only a row its reader was shown); `read_rows` is its first page. The plain search has no cursor yet. Short ids (design chapter 7, "Which ids a model sees") are not built: minting a number in the batch of a put needs a row every writer reads and expects, which the fourth pass took out of the index for good reason; it has to be work owed at tick.
- cw2-10 | ORDER | medium | The flip of the row bodies to the stored form still waits. The places outside Memory that decode a body of Memory by hand: the Gate's view (11) and its commit check (10), Replica (`reach.rs` 4, `receive.rs`, `behind.rs`, `merge.rs`, `copies/archive.rs`), People (`person.rs`), the seam's `read_entity` and `entity_draft`, and the notes pack (`body.rs`).

- cw2-11 | CONTRACT-GAP | medium | Belief over time has two reads now: `read::believed_about(view, scope, subject, at)` gives the claims the vault believed at an instant, the instant capped at the reader's present (`scope.at`; ME5); `read::succession(view, scope, subject, from)` gives the chain of replacements from a claim on and says how it ends: `Last`, `Broken` (a successor the reader is given no claim for) or `Ambiguous` (two claims replace one, as two machines apart can; ME3). Neither is called by a verb yet.
- cw2-12 | TABLE-GAP | medium | A row that is archived and then sealed (its source redacted) cannot be restored: presence reads it as sealed, and the table of "whether a row is still there" has no move Restore from Sealed. So its archive mark stays for good and the Owner, who opens a sealed row, never reads this one. Built: the read keeps it out (the archive mark is asked apart from the seal). Left for a ruling: a move that restores a sealed row, or an archive mark that goes when a row is sealed.

## Core wave, first run: the join with Scope's reader rule, the sealed reader scope, the erase taken in one commit

One line per point: `id | kind | weight | one line`. Cards are named by their id (T11, T13); the design by chapter.

- cw-1 | CROSS-NOTION | heavy | The reader rule is asked in ONE place of Memory, `lineage::reader_admits`, which calls `core_scope::reader::readable`. The scoped read (`lineage::admits`) and every index entry (`index::IndexedRow::admitted`) go through it. Three hand copies went: the two comparisons, and the count rows' own admission in `index/words.rs`.
- cw-2 | SILENT | heavy | `lineage_of` gave `None` both for "no lineage" and for "a lineage row that does not read", and the read took `None` as ground truth. `lineage_held` tells the two apart: an unreadable lineage is Scope's `Sources::Unproved` (no reader passes, the Owner included), and a later write or an index entry made from it carries one unknown source (`lineage_carried`).
- cw-3 | CONTRADICTION | medium | Ruling of 1 Dec 2026, "a sealed row is sealed from everyone else, and the Owner opens it": a sealed row goes to the reader rule at `core_rows::scope::level::SEALED` (design chapter 6, "The reader rule in full"). Before, a sealed row was withheld from everyone. A row sealed because its source was erased or dropped by retention also holds that source as unknown, so it stays closed to all; the index holds no entry of a sealed row, so the Owner reads one by key or by list and finds none by search.
- cw-4 | TYPE-GAP | heavy | Card T13: `narrowed::ReaderScope` stands in for the sealed scope value of the pack contract (TRIAL[seam-1]): no public field, no sight given out, `less` asks for a place under it or a later start. `narrowed::scoped::*` are the reads and the search by that value; `narrowed::ScopedMemory` is `MemoryCalls` for one reader with the value inside, so a body holds no scope. The functions that trust the view stay beside them until the Gate hands `ScopedMemory` over (TRIAL[join-T13]); `TRIAL[memory-21]` is answered by the card.
- cw-5 | TABLE-GAP | heavy | Card T11: `erase_taken` is the erase's first commit with the purge in it (the mark, the live rows, their lineage and index entries gone, the sweep and the carry owed). Step 3's table 1.5 has no row from "shown" to "erased, sweep owed" in one step: the code takes the two rows of the table in one batch. The state "erase begun" is reached only by the two-commit path kept for the present erase verb (TRIAL[join-T11]).
- cw-6 | CONTRACT-GAP | medium | Card T11: "erased here" is recorded by `sweep_step_scrubbed` with the names of what the Store's scrub left; `erase_progress` gives the state (`Erased::Taken`, `Here`, `InVault`) and `left`. Memory cannot see that the keys of kept copies were retired (that is Secret's), so `Erased::Here` says "swept here": the Gate retires the keys before it lets the machine confirm.
- cw-7 | TYPE-GAP | medium | `KindDecl` has no "can be erased" yet (TRIAL[seam-2], was memory-15): the check on ids made from content still runs for every kind of the three shapes.
- cw-8 | CROSS-NOTION | light | The vector scan calls `leaf_analyzer::distance::cosine_similarity` (one cosine in the workspace; `f32`) in place of Memory's own `f64` loop. Memory is the first core crate that names a leaf. The old graph kernel (`crates/oneiron/src/hnsw/`) is not ported: the scan stays exact (TRIAL[memory-index-3]).
- cw-9 | DOCS-DIFFER | light | Card T11, "a read's answer is not kept": Memory keeps none. No table of Memory holds the answer of a read; the index rows are made from stored rows and go in the erase's first commit.
- cw-10 | ORDER | heavy | Row bodies are still positional, and the place that decides it is one file now: `stored.rs` (`draft`, `bytes`, `Body::body`); every body of Memory is written and read through it. The move to the stored form is two lines there. It waits for the decoders outside this crate (the Gate's view and commit check, Replica, People, the notes pack, and the seam's `entity_draft` and `read_entity`), which read Memory's bodies by hand: they call `Body::body` first, then the encoding changes. Tried: every body type round-trips through `core_rows::form`; a record's body is 98 bytes there against 40, a lineage 240 against 91. `index::entry_of` is public for the first such join. Key material (`shapes::key_bytes`, the partition key and the sources' id in `index/words.rs`) still names `postcard` directly: 4 places.
- cw-12 | SILENT | medium | PORT of the old marker token's rule (`crates/oneiron/src/store/pending_embedding.rs`): the trial bound a vector to its text and row, not to the embedding space, so a vector made by an older model was kept and scored for good. Now an entry carries `space` (`Embedder::space`), a fill by another space replaces it, and `index::owe_vectors_again` is the move of a change of space. Not built: the scan cannot yet leave out vectors of another space (the search's `Query` names none), and the old space is not served until the backfill is whole (ME29).
- cw-13 | CONTRACT-GAP | heavy | The word rule is version 2: terms are the surface tokens and the CJK n-grams of the multilingual analyzer (`leaf-analyzer`, its portable lanes: no dictionary and no file, so every machine cuts alike). Before, `index::tokenise` cut at anything that is not a letter or a digit, and text written without spaces (Japanese, Chinese) was one term per run. Still not the old engine's kernel (`crates/oneiron/src/bm25/scoring.rs`, `crates/oneiron-store/src/config/bm25.rs`): one stream of terms and plain Okapi BM25 where the old score is BM25F over four channels (TRIAL[memory-index-7]), and an analyzer with dictionaries is a port not built. Ported from the old score: the corpus is never taken as smaller than the rows a term is found in.
- cw-11 | FAULT | light | Found while testing: a mark's row holds the table name `memory.record`, so a test that looks for erased words in what an erase leaves must not look for a word inside a table's name.

### Where a stopwatch or a counter of the engine will hang (none is built)

- `moves::put_record` and `index::Upkeep::finish`: seconds and index entries per write.
- `read::plain_search` (through `index::search_by`): milliseconds to retrieve, rows scored; `index/words.rs` `corpus`: word documents scanned per search (the cost of having no shared count row).
- `lineage::reader_admits`: rows asked of the reader rule and rows withheld, per read.
- `lineage::derived_from`: lineage rows scanned per erase, redaction or retention drop (TRIAL[memory-8]).
- `index::vector_fill`: seconds per embedding, markers kept for a later tick; `index::owe_vectors_again`: rows owed per change of space.
- `moves::erase_taken`: rows reached per erase; `erase_steps::sweep_step_scrubbed`: time from taken to erased here.


Notion 7, Memory. First wave: two builders, the rows (this file) and the index kernels (`src/index/NOTES.md`), who met only
through a fixed interface. Second pass (wave 3, one builder): the two halves joined; this file covers the whole crate now, and
its part "Second pass" says what changed. Third pass (wave 5, one builder, copy `build/w5/memory-3/core`): what the builders
above Memory asked for, added beside the surface they are joining against; part "Third pass". Fourth pass (wave 8, one
builder, copy `build/w8/memory-4/core`): two faults mended, one move added, the shared count gone; part "Fourth pass".
`src/index/NOTES.md` stays the record of the kernels as first built.

## Fourth pass (wave 8): what was found above Memory after the third

No public name or signature was renamed, re-typed or removed. Two items are MENDS OF FAULTS (item 1); the rest are additions.
Tests: `tests/memory/fourth_pass.rs` (8 tests).

### 1. Two faults of `erase_arrived` (Replica's third pass, "For the lead", "Memory:")

- **(b) mended: an erase reaching another erase's asked row lost that row's case.** Order A then B, RB in A's reach and B
  asked for RB: A's arrival marked RB with A's case; under `InBatch` B's own mark was then never landed ("an erase mark
  stands"), so B's case and its details were lost; in the order B then A they were kept. The two orders ended in different
  rows. Mended by one rule, `case_kept(row, a, b)` (new, public, `marks.rs`): a row keeps its OWN erase's case over a case
  that only reached it; between two cases that only reached it, the smaller asked key (Replica's merge rule). `mark_draft`
  applies it to every erase mark Memory writes (so a purge no longer writes over another erase's asked row either), and
  `land_mark` writes the asked row's own mark over a reach mark. Rows two erases reach are found by the walk
  (`lineage::erase_statement_met`, the rows it skips because another erase reached them) and by the arriving case's own reach;
  each gets this erase's mark where `case_kept` keeps it, so both orders end alike. Test (failed on the third pass's code,
  checked in a scratch run, restored): `two_erases_whose_reaches_overlap_end_in_the_same_rows_in_either_order_and_each_asked_row_keeps_its_case`,
  under `InBatch` and `ByCaller`, every row of both stores compared.
- **(a) a repeat of an arriving erase.** Said plainly: as the third pass built it, a repeat changed nothing. Its statement
  skips every row already under an erase, and `land_mark` skipped any erase mark, so nothing was rewritten (the new test
  passed in the same scratch run on the old code). The danger Replica named was real in `mark_draft` itself, which wrote an
  erase mark over an equal one with a new stamp. Mended there: an equal mark, or a mark of the same case at an earlier stage,
  is never written, by any move. Tests: `rp_2_an_erase_that_arrives_twice_changes_no_row_of_the_store_the_second_time`
  (three stores: derived rows at two depths, an entity with parts written here, an entity deleted here first; both landings;
  every row and stamp compared, no second sweep owed), `rp_2_an_erase_mark_written_again_unchanged_or_at_an_earlier_stage_is_not_written`,
  `case_kept_is_the_rows_own_erase_else_the_smaller_asked_key_in_either_order`.

### 2. A redaction that arrives (replica-23; step 2, 5.2 R5; ME-13)

`redaction_arrived(view, mark_key, mark_row, MarkLanding) -> Result<Arrived, Refusal>`, in the form of `erase_arrived`. Every
row derived HERE from the redacted row, at any depth, is sealed in the batch, its index entries out under one upkeep
(`sealed`); the mark lands under `InBatch` and never weakens a delete or an erase mark; `reach` is the redacted row; nothing
is retired and no sweep is owed. Sealed, not derived again: ME-13 says "sealed or withdrawn", and no deriving pack runs below
the Gate (TRIAL[memory-24]). A retention drop that arrives was already built: `delete_arrived` with `by_retention` seals what
was derived here (third pass, test `me_13_a_drop_by_retention_that_arrives_seals_what_was_derived_here`). Tests:
`me_13_a_redaction_that_arrives_seals_what_was_derived_here_in_the_same_batch` (and a repeat changes nothing),
`me_13_a_redaction_the_caller_lands_is_not_written_by_memory_and_never_weakens_a_delete`.

For Replica: in `receive.rs` (about line 370) `redaction_reach` and `Removal::seal` become
`core_memory::redaction_arrived(view, &c.key, &c.row, MarkLanding::ByCaller)?` with its batch joined; replica-23 closes.

### 3. No shared count row (gate-j7c-1; notes-21's cousin)

The design, in ten lines:
1. The root: one count row per (table, place, level, sources) that every writer of the place must read, change and expect.
2. A batch has puts with expectations only, so a count cannot be "added to"; it must be one row per write.
3. Memory already wrote one such row per indexed row: its word document (`memory.index.words.document`), keyed by the
   partition and then the row, holding the row's length and its whole `IndexedRow` (place, moment, level, sources).
4. So the word document IS the count of its one row. The `Upkeep` no longer reads or writes the shared count.
5. Every index row the upkeep reads now belongs to the row it is given (its list, its vector). No writer expects a row
   another writer shares, and no refusal can tell a writer that a row hidden from it exists.
6. The corpus (documents, total length) is summed at read time over the word documents the reader may see:
   `IndexedRow::admitted` on the scoped door; on the narrowed door, every document the view gives (`entry_admitted`, unchanged).
7. R4 holds as before: a row the reader may not see adds nothing to any number. The bit-for-bit tests of "narrow before any
   count" pass unchanged.
8. `TABLE_COUNT` and `WordCount` stay declared; the table stays empty. `index::counts_in(view, tables)` (new) gives the counts
   summed from the documents.
9. The documents stay on one machine and are made again on each, like every index row but the vector. Nothing is merged.
10. Cost per search: a scan of the word documents of the queried tables, one decode and one `admits` each.

Measured (`memory_25_the_cost_per_search_of_summing_the_counts_over_10000_rows`, 10,000 rows of one partition, debug build, a shared build machine
under fleet load, mean of 5):
- 82 ms per search for a reader who sees the place for all time. Before, this reader read one count row.
- 131 ms for a reader whose sight has a window. Before, this reader scanned the same documents (`Admission::InPart`).
- `counts_in` takes 158 ms.

A cache of sums held by the Gate outside the commit brings back the fast case without a shared row in the store. Built by
the row store-commit-copies-rows, for the narrowed door: the Gate's view keeps the corpus beside the store
(`View::kept` and `View::keep`; `core_store::Snapshot::keep`), one sum for each body, list of readers and list of queried
tables, with the tables the sum was read from. It is given again while none of those tables has changed and is summed again
after any write to one of them (a new note changes the word documents). So the first search after a write still scans the
word documents once; a sum that is kept up by the rows that changed is not built. The scoped door sums at every search.

Test: `gate_j7c_1_two_writers_who_see_different_windows_of_one_place_both_write_in_either_order`. Two writers have windows from
50 and from 80 over one place, which already holds rows from 10 and 60. Each builds a put from a narrowed view taken at the
same moment. Neither batch expects a row its view hides. Both land in either order (on the third pass's code both were
refused stale, the first one included), and the two orders end in the same rows. The scoped search equals the narrowed door's
for both writers and for a reader who sees everything.

`memory-index-1` closes with it: two `entries_for` joined in one batch now count both rows. The kernel test
`trial_two_entries_for_on_one_view_joined_in_one_batch_count_one_row` became
`memory_25_two_entries_for_on_one_view_joined_in_one_batch_count_both_rows`. `a_write_built_on_a_moment_another_write_has_passed_is_refused_as_stale`
now writes the same row twice (stale) and another row of the partition (it lands). The tests that read count rows read
`counts_in`.

**Tests outside Memory that read the shared count row will fail. Their owners must change them; I have not run them:**
- `crates/gate/src/view.rs`: about line 497, `get(TABLE_COUNT, partition_key(..)).expect("the partition is counted")`. Use
  `ix::counts_in`.
- `crates/gate/src/view.rs`: about line 543, "the count is in the store". There is no count row now, so this assertion goes.
- `crates/gate/src/view.rs`: about line 565, "her own place's count is given". Assert her place's word documents instead.
- `crates/replica/src/tests_second_pass.rs`: lines 253 and 265-267. They show the second pass's count being left behind, and
  there is no row to leave behind now. Lines 272, 365 and 467 still pass: they assert that no count row is left.
- `crates/gate/src/commit/check.rs`: the count arm still judges a pack's forged count put. A forged count changes no search
  now, because nothing reads the table.

### New TRIAL points of this pass

- **TRIAL[memory-23]** (`marks.rs`, `case_kept`). A row's mark names one case, so a row that two erases reach keeps one of
  them: its own if it was asked, otherwise the smaller asked key. Both asked rows keep their full case on their own marks.
  - Replica's merge (`merge.rs` `stronger_mark`, `case_a <= case_b`) has only the second half. Under `ByCaller` it can
    still put a reach mark over an asked row's own mark. It should call `core_memory::case_kept(&marked, &case_a, &case_b)`.
  - Found with it: when an erase took the bytes of a row out here first, a second erase that reaches the same row owes no
    sweep here. So this machine confirms the second erase at once, before the first erase's sweep has run.
- **TRIAL[memory-24]** (`arrived.rs`, `redaction_arrived`). A row derived from redacted words is sealed here and never derived
  again. The brief asks to seal or re-derive "as ME-ids say". ME-13 says "sealed or withdrawn", and nothing below the Gate can
  run the pack that derived the row.
- **TRIAL[memory-25]** (`index/words.rs`, `corpus`; `index/upkeep.rs`). No shared count row: the word document is the count of
  its row, and every search sums the documents. The cost is measured above.
  Since row a-vault-of-10000-long-turns-fits-512-mib the list (`RowEntries::counted`) is that count: the word document and the
  postings follow from it, the Store gives them as rows and none is written. Both reasons of gate-j7c-1 stand: no writer
  expects a row another writer shares, and a search counts only what its reader is given.

### Size of this pass

- Code: 4,680 lines (third pass: 4,618). `src/` is 3,580 and `src/index/` is 1,100, tests left out of both.
- Tests: 2,968 lines in all: `tests/memory/fourth_pass.rs` 449, `rows.rs` 572, `second_pass.rs` 529, `third_pass.rs` 829,
  `src/index/tests.rs` 524, `src/tests_second_pass.rs` 65.
  - New: `arrived.rs` +60 (`redaction_arrived`, `overlap_marks`).
  - Changed: `marks.rs` +26 (`case_kept`, `mark_draft`), `lineage.rs` +13 (`erase_statement_met`), `index/words.rs` +2 net
    (the corpus over documents, `counts_in`), `index/upkeep.rs` −41 (the shared count gone), `index/mod.rs` +2, `lib.rs`.
- Tests: `tests/memory/fourth_pass.rs` is 449 lines with 8 tests. About 15 lines changed across `src/index/tests.rs`,
  `tests/memory/second_pass.rs` and `tests/memory/third_pass.rs`.
- 84 tests and 2 doctests, all pass, with no warning.
- Last runs: `nice -n 10 cargo check -p core-memory` took 0.7 s after a touch of `lib.rs`. `nice -n 10 cargo test -p
  core-memory` took 5.3 s after a touch; of that, the cost test takes 3 s.

## Third pass (wave 5): what the notions above asked for

Nothing public was renamed, re-typed or removed. Every item below is an addition, asked for by the id named.

### What was added, in the order asked

1. **An arriving erase is Memory's move** (replica-18, gate-g7r-14; `src/arrived.rs`). `erase_arrived(view, mark_key,
   mark_row, MarkLanding) -> Result<Arrived, Refusal>` and `delete_arrived(..)`, with `Arrived { batch, reach, sealed, retire }`.
   - The batch: the marked row's bytes, lineage, archive mark and every index entry go. THIS machine's reach goes in the same
     batch under one `Upkeep`: Memory's erase statement over this view, so rows derived here at any depth and parts written
     here. Each reached row gets an erase mark of the arriving case. The marks stay.
   - Where bytes were taken out here, the sweep of this machine's carriers is owed (`memory.erase.sweep_arrived`, see
     memory-20).
   - `retire` is every reached row (Replica's `Then::RetireKeys`). `reach` comes back so the caller can refuse the whole
     arrival for a hold or a protected row.
   - `MarkLanding::ByCaller`: Replica lands the arriving mark row itself (the sender's stamp, its merge rule) and Memory writes
     no mark for the marked row. `InBatch`: Memory writes it. `InBatch` never writes over another erase's mark.
   - `delete_arrived` takes the parts written here, each with a delete mark, and joins them into the marked row's mark. A drop
     by retention seals what was derived here (ME-13). No key is retired and no sweep is owed (ME-9). It changes nothing over
     an erase mark (ME-10).
   - The inverse of `mark_key_of` is `row_of_mark_key` (replica-4); see item 3 for the rest.
   - `admit_way_in` now also judges a part by the marks of its entities (TRIAL[memory-18]).
   - Tests (`tests/memory/third_pass.rs`):
     - `first_proof_a_row_derived_here_goes_with_an_erase_that_arrives_and_never_comes_back`: D and D2 were derived here.
       They go with R, every index row goes, and R, D, D2 and D's vector are refused by both ways in.
     - `first_proof_parts_written_here_go_with_an_entity_erase_that_arrives_and_late_parts_are_refused`: a late edit, claim
       and edge that never stood here are refused.
     - `me_8_an_erase_that_arrives_takes_every_entry_and_count_out_under_one_upkeep`,
       `a_mark_the_caller_lands_is_not_written_again_by_memorys_batch`,
       `me_4_me_9_me_10_a_delete_that_arrives_takes_the_parts_written_here_once`,
       `me_13_a_drop_by_retention_that_arrives_seals_what_was_derived_here`,
       `a_row_handed_in_as_a_mark_that_is_none_is_refused`.

   **Which of Replica's functions become one call.** In `receive.rs::take_mark`, everything after the hold check on
   `marked` goes: the call to `reach::local_reach`, the `stays` filter, the hold check on the reach, `Removal::new` with
   `.remove(&marked)` and `.reach_of(&reach)`, and the `RetireKeys` loop. In their place:
   `let a = core_memory::erase_arrived(view, &m.key, &m.mark, MarkLanding::ByCaller)?` (or `delete_arrived` for
   `AnyMark::Memory(Mark::Deleted)`); refuse if any of `a.reach` is under a hold or must stay;
   `taken.batch = taken.batch.and(a.batch)`; then `a.retire` as `Then::RetireKeys`.
   - The `stays` filter cannot match: Memory's reach names only Memory's content rows, and the protected tables, the log and
     custody are not Memory's. So refusing on it is the same as filtering it.
   - The same call replaces `local_reach` + `reach_of` in `behind.rs` (the marks of a replacement, line 357) and in
     `copies/archive.rs` (line 808).
   - Then `reach::local_reach`, `LocalReach`, `Removal::mark` and `Removal::seal` have no caller for Memory's marks; `Removal`
     stays for Replica's own rows.
   - `unit::marked_by` for `memory.mark` becomes `core_memory::row_of_mark_key`.
   - `holding::carry_erase`'s `postcard::from_bytes(marker_key)` becomes `core_memory::row_of_erase_marker`.
   - `merge::AnyMark::strength` for Memory's marks becomes `Mark::strength`, and `merge::stage_rank` becomes
     `PresenceState::erase_order`.
   - `holding::next_memory_confirmation` becomes `core_memory::carry_step` (below), handed `HolderFacts` from
     `erase_progress` and `confirmations`.
   - Not replaced: the redaction that arrives as a row (`receive.rs` line 314). Memory gives no `redaction_arrived`, and
     nobody asked.

2. **Who writes** (g7-tick-5, g7r-5, verbs-a-2). `WriterClass::Core` and `WriterClass::Machine` are added at the end, so the
   stored form of `Human`, `Agent` and `Outside` stays (0, 1, 2; tested). TRIAL[memory-22].
   - Core: `belief::writes_content` refuses it in every move that writes words, a label, a field or an edge
     (`memory.writes_no_content`). It can still purge, sweep and fold.
   - Machine: `belief::states_beliefs` refuses it a claim (`memory.states_no_belief`). Its records may be labelled only
     `ToolOutput` or `Imported`. `source_fits_writer` no longer lets a non-Outside class through for `Observed` and
     `Inferred`: they are `Human | Agent` now, which is the same answer for the three old classes.
   - `approval_at_birth` holds anything a Machine or Core claim would be.
   - Test: `the_core_writes_no_content_and_a_machine_states_no_belief`.

3. **What a level is, and the keys both ways** (gate-g3-2, gate-g3-3, replica-4).
   - `level_of(view, key, row) -> Option<u8>` is public now (`shapes`) and covers every table of Memory's:
     - a content row reads its body, and a document edit has its entity's level;
     - a side row has the level of the row it is about while that row is held here;
     - an index entry has its row's level, and a count has its partition's.
   - The new module `keys`:
     - `row_of_mark_key`, `row_of_lineage_key`, `row_of_archive_key`, and `row_of_side_key` for any of them or the sweep
       record;
     - `erase_marker_key` / `row_of_erase_marker`;
     - `document_key_parts` / `entity_of_document_key`;
     - `entities_of_part` (an edit's entity, a claim's subject, an edge's two ends).
     Every inverse fails closed: it answers only when the forward function makes the same key again.
   - Also public: `Mark::strength`, `PresenceState::erase_order`.
   - Tests: `every_side_key_and_marker_key_reads_back_to_its_row_and_fails_closed`,
     `level_of_reads_a_row_of_any_of_memorys_tables`.

   **Every private layout another crate copied** (`rg` in `crates/gate` and `crates/replica`):

   | Where | What it re-derives | Now |
   |---|---|---|
   | `gate/src/view.rs` 189-190 (gate-g3-2) | postcard of a side row's key | `row_of_side_key` |
   | `gate/src/view.rs` 286-289 `entity_of_edit` | the first 33 bytes of a document key | `entity_of_document_key` |
   | `gate/src/view.rs` 294-313 `level_of` (gate-g3-3) | the level from each body type | `level_of` |
   | `gate/src/tick/markers.rs` 412 | postcard of the purge marker's key | `row_of_erase_marker`, or `purge_step` whole |
   | `replica/src/unit.rs` 129-140 `marked_by` (replica-4) | postcard of a mark key, checked against `mark_key_of` | `row_of_mark_key` |
   | `replica/src/holding.rs` 241 | postcard of the carry marker's key | `row_of_erase_marker` |
   | `replica/src/merge.rs` 154-178 | `Mark::rank` and the order of the erase states | `Mark::strength`, `PresenceState::erase_order` |
   | `replica/src/reach.rs` 91-117 `Removal::mark` (replica-18) | Memory's mark draft (kind by mark, the place, never weaker) | `erase_arrived` / `delete_arrived` |

   `gate/src/commit/check.rs` 164 reads `RecordBody` and `ClaimBody`, which are public types: no layout copied. Project's
   `key.get(33..)` is its own revision key.

4. **Many arrived rows in one batch** (g7r-3). `index_arrived_many(view, &[RowKey], kinds) -> Batch` uses one `Upkeep`. A row
   named twice, or several edits of one document, index once. `index_arrived` now shares its body (`index_stored`) and behaves
   as before.
   - Test `index_arrived_many_counts_as_the_rows_indexed_one_commit_at_a_time`: six records (two of them derived), two
     entities, two edits, an edge and a row named twice. Every index row has the same body on both stores (entries, lists and
     counts), 8 documents are counted once each, and the search answers the same.

5. **The erase's life to its end on one machine** (G7-tick: "as built, an erase never completes"; `src/erase_steps.rs`).
   There is one function per marker, each taking the `core_store::Marker`. Each answers
   `EraseStep { batch, done, needs, retire, confirm_here }`. The tick commits `batch` once `needs` is met, clears the marker in
   that commit when `done`, hands `retire` to Secret, and has Replica confirm when `confirm_here`.
   - The brief's `SweepStep` is named `EraseStep`, because the one type serves all four markers.
   - `Needs` is one of `Nothing`, `StoreImageThrough(seq)` (compact first), `Purge`, `Sweep`, `AskedRowsMark` or
     `Confirmations`.

   | Marker | Step | What it does |
   |---|---|---|
   | `memory.erase.purge` | `purge_step` | The purge; it retires every reached row's keys. |
   | `memory.erase.sweep` | `sweep_step` | Records the sweep here and moves "sweep owed" to "complete on this machine" (`sweep_done`) once the Store holds an image through this view's commit. Then this machine confirms. |
   | `memory.erase.sweep_arrived` | `sweep_step` | The same, and it moves no stage (memory-20). |
   | `memory.erase.carry` | `carry_step(.., &HolderFacts { held_by, confirmed, removed })` | Folds ONE confirmation that Replica holds per commit, or closes the case when every silent machine was removed. It clears the marker in the commit that makes the erase complete or closes it. It waits while `held_by` is empty: unknown is never complete (ME-6). |

   `erase_progress(view, asked) -> Option<EraseProgress>` gives the asked row, the stage, the reach, `purged`, `swept_here`,
   `confirmed`, `never_confirmed` and `complete`. `None` means no erase was taken here.
   - Tests:
     - `an_erase_is_walked_to_complete_on_one_store_by_the_steps_alone`: a tick loop that knows only the steps. Begin, then
       purge (keys retired), sweep (one compaction), carry waits; Replica's confirmation comes, then complete. Every marker
       is cleared.
     - `me_6_an_erase_waits_for_every_holder_and_closes_only_when_the_silent_one_was_removed`.
     - `the_sweep_on_a_machine_an_erase_arrived_at_moves_no_stage_and_then_this_machine_confirms`.

6. **The reader's scope value, and a pack** (notes-2, verbs-a-1, gate-g3-25, gate-g3-27; `src/narrowed.rs`). The module
   `narrowed` holds the scoped reads with no `ScopeValue`: `read_row`, `read_rows`, `count_rows`, `read_by_kind`,
   `read_by_place`, `read_by_time`, `read_record`, `read_entity_seen`, `read_claim`, `claims_about`, `read_document`,
   `plain_search` and `graph_walk`. They trust the view, and the module head says plainly what goes wrong otherwise.
   - Since row recall-walks-the-graph-from-seeds a body asks for the walk (`MemoryCalls::graph_walk`), and the walk reads
     through the view each edge it crosses and each entity it stands on, as `plain_search` reads back each hit. An entry
     carries the marks its edge was written with and not who holds either end, so before that a walk crossed an entity
     held by others or archived since. Test: `held_rows::a_walk_crosses_no_row_its_reader_is_not_given`.
   - Behind them in `index` are `search_narrowed`, `graph_walk_narrowed` and the rule for the Gate's view,
     `index::entry_admitted(scope, key, row)`. The kernels take one `Narrowing` (scope or view), so both doors run the same
     code.
   - Only presence is still judged on this door: a sealed row is withheld whatever the view.
   - Tests:
     - `a_body_behind_a_view_narrowed_by_entry_searches_exactly_as_the_scoped_search_without_a_scope_value`: five readers,
       with window cuts through partitions, a hidden source and a sealed row. Hits, scores and cuts are equal bit for bit, and
       so are the walk, the reads, the counts and the claims.
     - `a_view_that_withholds_the_index_finds_nothing_and_one_that_gives_all_of_it_moves_the_scores`.
     - `the_narrowed_door_on_a_whole_view_shows_what_the_reader_may_not_see_but_never_a_sealed_row`.

   **The design point, both sides.** Can "narrow before any count" hold on a body's door without the reader's scope value?
   - **Yes, exactly, if the view narrows the index rows by entry.**
     - Every index entry but a count carries its row's place, moment, level and source marks (the second pass). So an entry
       can be given or withheld row by row, by the same rule as the read.
     - Gate-g3-27 ("an index row holds the words of many rows") is true only of the shared counts.
     - A count may be given only where the reader sees its whole partition (`Admission::Whole`). The narrowed corpus then
       adds the given counts and counts every other partition from the word documents it is given, one by one. That equals
       the scoped corpus (tested).
     - What the Gate must hand in instead of the value: nothing more to the body. Its view needs one more arm in
       `memory_admits`: for a table under `memory.index`, `core_memory::index::entry_admitted(&scope, key, row)` for every
       reader. For `Reader::Everything`, a value over the entry's worlds, as G3 already makes per row.
     - The cost per search is one `ScopeValue::admits` per distinct mark, per entry the body reads, per reader.
   - **The other side: hand the body the reader's `ScopeValue`** (`CoreFacts`, `ActContext`).
     - For a pack's body this does not suffice. The index rows must still be in its view to search at all. Given whole, a
       posting names a hidden row's key, place, level and term ids, a text entry holds a hidden row's text, and a count tells
       how many hidden rows a partition has. The body reads them directly, whatever value it passes the search.
     - So the view must narrow index rows in any case, and once it does the value adds nothing.
     - For a core verb's body (trusted code, the whole view: gate-g3-25, verbs-a-1), the value in `CoreFacts` IS the simplest
       answer. The body calls the scoped reads and `plain_search`. The narrowed door over a whole view would show it
       everything.
   - **Built and recommended:** pack bodies use the narrowed view with `entry_admitted` and the `narrowed` doors; core verbs
     get `scope: ScopeValue` in `CoreFacts` and use the scoped doors.
     - The stand-ins of notes-2 and verbs-a-1 (a value with one sight at the call's place, any level) over-admit, and neither
       is needed then.
     - Limits that stay: memory-17 (an entity's entry carries its edits). A document the view withholds reads as an empty
       document here and as `None` on the scoped door: no leak, but a different answer.

### New TRIAL points of this pass

- **TRIAL[memory-18]** A late part. The second pass judged an arriving row by its own mark only. A claim, an edit or an edge
  written on another machine before the erase, never here, has no mark here, and it would bring an erased entity's words back.
  Built: `admit_way_in` judges a part also by the marks of the entities it hangs from (`keys::entities_of_part`). This refuses
  more than before: on arrival after a delete, and by any way after an erase. No caller's test in the workspace sends such a
  part (checked by reading Replica's tests; their cargo was not run here).
- **TRIAL[memory-19]** What "the old carriers" are on one machine (table 1.5, "sweep the old carriers"; ARCH-0038 lists 21
  carriers in 5 tiers). Memory can name one: the Store's journal. Records before the purge hold the erased bytes until a
  compaction, so the step needs `StoreImageThrough(view.seq())`; a view that sees the purge bounds its commit. Not swept by
  this:
  - LMDB's free pages: the Store's notes say its file does not shrink after a compaction and freed pages are kept for reuse,
    so on the LMDB engine "swept" is not true of the disk;
  - images and archives Replica keeps on the machine: their keys are retired;
  - blob files: freed only if the Gate joins `DropBlob`, and no row says which blob it uses.
  The Store should say whether a compaction overwrites freed pages.
- **TRIAL[memory-20]** Where "complete on this machine" lives. Table 1.5 puts it on the erase's state, and the state sits on
  the asked row's mark. The mark travels, and Replica merges two erase marks by the further stage. So a receiving machine's
  `sweep_done` would move the asking machine's stage to "complete on this machine" before that machine swept.
  - Built: the stage moves only through `memory.erase.sweep`, which the purge owes on the machine that asked. A machine the
    erase arrived at owes `memory.erase.sweep_arrived`, whose step moves no stage. Each machine's own sweep is a local row,
    `memory.erase_swept` (kind of that name, stays on one machine; `swept_here`).
  - Found with it: Replica writes the receiving machine's confirmation in the arriving commit, before that machine's journal
    is compacted. So ME-6's "every machine that held the bytes has confirmed" means "has removed them from its live vault",
    not "has swept them". `EraseStep::confirm_here` is the moment to confirm; Replica should move its confirmation there.
- **TRIAL[memory-21]** A body's door has no scope value. Built: the `narrowed` doors trust the view. The search is exact only
  when the view gives index rows by `index::entry_admitted`, and G3's view gives none today. Both sides are written above.
- **TRIAL[memory-22]** Writer classes the design does not name. Built: the core's upkeep writes no content; a machine states
  no claim, and its content is a tool's output or an import. The docs say nothing of a machine as a writer of a record.

### The trial points, plainly

- **Can `erase_arrived` be Memory's alone?** Yes for everything it decides. It works out what must go here, the marks, the
  index entries, the keys to retire and the sweep owed, from this machine's view alone. It needs no fact of Replica's.
  - Who else holds the bytes is not needed to take an erase in. It is needed only for "complete" (`carry_step`'s
    `HolderFacts`) and for the statement before the ask (ME-11).
  - What stays outside it is the gate around it: whether the mark may be taken at all (digest, carriage, custody, local
    authority, a protected row, a hold: Replica's and the Gate's, judged on `Arrived::reach` before the commit).
  - Also outside: landing the mark row with the sender's stamp and joining two erase marks of one row. A batch cannot carry a
    stamp (replica-1), and the join is Replica's merge rule; hence `MarkLanding::ByCaller`.
  - And this machine's confirmation, which belongs after its sweep (memory-20).
- **Can a body search "narrowed before any count" without the reader's scope value?** Yes, and only if the Gate's view
  narrows the index entry by entry and gives a count only where the reader sees its whole partition (tested bit for bit).
  Handing the body the value does not help a pack: its view would still have to hide the index rows. It is the right answer
  only for a core verb.
- **ME-1 to ME-13: what three passes leave untested here, and why.**
  - ME-5's second half, "the receipt holds none of what was erased": the receipt is the Gate's.
  - ME-6 with the true record of who held the bytes: `HolderFacts` are handed in by the test. That they are Replica's record,
    and that each machine confirms after its own sweep, needs Replica and two machines.
  - ME-8 "on each machine", in ONE commit of `receive`: here the arrival's batch alone, without Replica's carried mark row and
    without the Gate's commit.
  - ME-11's other half (recoverable elsewhere, intentionally the last, or unknown): Replica's record.
  - ME-12's retry at `open` after a crash between the two commits: the Gate's (`purge_step` is ready for it).
  - Step 3's first proof (1.19) on two machines that are not alike: shown here on one store with hand-made marks. The two
    stores, the port and the receive commit are Replica's and the Gate's to join.
  - Every other invariant has a test named after it in `tests/memory/rows.rs` or here. ME-8 on one machine is in
    `tests/memory/second_pass.rs` and here.

### What changed for callers

No public name or signature changed or went. Behaviour changed on purpose:
- `admit_way_in` refuses a late part of a kept-out entity (memory-18).
- `source_fits_writer`, `approval_at_birth` and the writes refuse or hold the two new classes. The three old classes are
  answered as before.
- `kinds()` holds one more kind, `memory.erase_swept`, which stays on one machine. The crate's own test of which kinds stay
  on one machine (`tests/memory/rows.rs`) names it.
- `words()` has 20 words: `memory.writes_no_content`, `memory.states_no_belief` and `memory.not_a_mark` were added.
- `words::work()` holds `memory.erase.sweep_arrived`.
- Index kernels: the private `score` and `walk` take a `Narrowing`; `search` and `graph_walk` are unchanged.

### Size of this pass

- New code: `arrived.rs` 148, `erase_steps.rs` 224, `keys.rs` 108, `narrowed.rs` 139.
- Changed code: about 330 added lines across `index/` (+100), `belief.rs` (+29), `moves.rs` (+34), `shapes.rs` (+29),
  `marks.rs` (+28), `indexing.rs` (+24), `words.rs` (+24), `lib.rs` (+16), `life.rs` (+13) and `kinds.rs` (+6).
- Tests: `tests/memory/third_pass.rs` 829 lines (18 tests), and 5 lines of `tests/memory/rows.rs`.

## Second pass (wave 3): the two halves joined

### What was joined, in the order asked

1. **Narrow before any count, exactly.** `IndexDoc` has a new field `sources: Vec<SourceMark>` (and `IndexDoc::new`; default
   field values are still unstable on rustc 1.96, so a literal must name it; no crate outside Memory builds an `IndexDoc`).
   `IndexedRow` and `WordCount` carry the marks too. One rule, `lineage::sources_admit`, is called by the scoped read
   (`admits`) and by the index (`IndexedRow::admitted`). A derived row is counted in a partition of its own: (table, place,
   level) plus the fingerprint of its marks (`index::partition_key_of`, purpose `memory.index.sources`); a reader's sources
   admit such a partition whole or not at all, because each mark's place, moment and level is fixed. For the index to be
   exact, every entry must admit a reader only where `read_row` shows the row; three more things had to change for that:
   (a) an entry carries the moment of the row's stamp: a claim's close stamps the old claim again, so a close now rewrites
   its entries (`indexing::reindex_in_place`), and `edit_document` no longer gives the entity's entry the edit's moment (the
   entity row keeps its own stamp); (b) the index holds only rows that are shown (TRIAL[memory-14]): an archive and the first
   commit of an erase take entries out, a restore owes them, a rewrite that seals an entity removes them; (c) an entity's
   entry carries its document's edits as sources (TRIAL[memory-17]). `plain_search` now hands its cut to the index;
   `narrow_hits` stays as a guard. Tests: `index::tests::a_derived_entry_whose_source_the_reader_may_not_see_adds_nothing_to_any_hit_count_or_score`
   (source hidden by place, level, window, or unknown: hits, scores, the cut and the walk equal bit for bit);
   `item_1_a_derived_row_whose_source_the_reader_may_not_see_adds_nothing_to_any_hit_count_or_score` (through
   `plain_search`, cuts 1 and 2); `every_index_entry_admits_a_reader_only_where_the_read_shows_the_row` (7 readers, every row
   of records, claims, entities and edges, with closed, withdrawn, archived, restored, erasing, redacted and sealed rows).
2. **One upkeep for a whole batch.** Every move builds one `index::Upkeep` and joins its `finish()` last. The first pass joined
   per-row batches in five places (a delete with its parts, the purge, the seals of what was derived after a redaction or a
   retention drop, a redaction joined with those seals, a contact with its address). Tests that failed before: a delete of an entity with two claims of
   one partition; a purge of a source with two derived rows; a redaction that seals two derived rows.
3. **One list per sort.** `kinds()` holds `index::index_kinds()`; `words()` all 17 words (the kernels refuse nothing; one new
   word, `memory.id_from_content`); new `purposes()` (the three id purposes and `index::INDEX_PURPOSES`, now 3);
   `words::work()` holds `memory.index.vector` and the new `memory.index.owed`.
4. **For Replica.** `mark_key_of(&RowKey) -> RowKey` and `archive_key_of` (replica-4). `index_arrived(view, &RowKey,
   &Register<KindDecl>) -> Batch` (replica-13, replica-copies-4): indexes a stored row from its key as its kind declares when
   it is shown here, else takes its entries out (sealed on arrival, archived, a proposed claim, a kind not known here); an
   arriving document edit indexes its entity; only Memory's shapes are read (a pack's own table body is not Memory's to read).
   Confirmations: **Memory points to Replica's rows** (one per machine) as the record; `confirm_erase` keeps its form and folds
   one machine per commit, and its rewrite of the case now expects the mark as read, so two folds built on one moment cannot
   lose one (TRIAL[memory-10]). Also: `admit_way_in` judges a vector entry by the mark of the row it was made from.
5. **The vector fill.** `vector_fill` is named in `index`'s head and in `fill_vector`'s doc as the way at `tick`; `fill_vector`
   is unchanged.
6. **ME-7 against DESIGN.md 3.5 (memory-9).** Reading built, *a row derived before the erase is erased with its source*,
   rests on DESIGN.md 3.5, "Why core": "Who may read a derived fact, and what an erase must also remove, follow from lineage";
   DESIGN.md 3.5, "The one decision it hides": "a derived row knowing its sources, so that who may read it and what an erase
   must reach both follow one rule"; DESIGN.md 4.3 item 5: "the core then decides who may read it and follows an erase through
   it"; step 2, 3.8: "What must go follows lineage: Memory". The other reading, *it keeps what it had and stays readable by
   the marks it copied*, rests on step 3, 1.5, ME-7: "one that was judged against its source before that keeps what it had",
   and on ARCH-0100 1.6, which ME-7 quotes: "A fact born (or arriving) after its input was erased is sealed; one that took
   the input's floor first keeps it"; DESIGN.md part 5 names only the row born after ("a row born from an erased source is
   sealed"). Against the other reading: under it an erase reaches a derived row less than a redaction does (R5, ME-13 seal
   what was derived). A third reading, seal it as a redaction does, is not built. The switch is the one line
   `pub const DERIVED_ON_ERASE` in `src/lineage.rs`, marked `TRIAL[memory-9]`; tests:
   `memory_9_built_a_row_derived_before_the_erase_is_erased_with_its_source` and, inside the crate,
   `memory_9_the_other_reading_a_row_derived_before_the_erase_keeps_what_it_had`.
7. **What an id may be made from.** One rule, written once above `record_id` in `src/shapes.rs`: a kind (for a claim its
   subject and predicate) and an origin from outside the content (an act's id and a number; the outside thing's own id);
   never the content, a part of it, or a hash of it, because the erase mark keeps the key for good. `record_id`, `claim_id`,
   the new `entity_id`, `contact_id` (= `entity_id` of the contact's kind) follow it. The check (`check_origin`,
   `check_entity_id`, word `memory.id_from_content`) runs in `put_record`, every claim write and `put_entity`: it refuses an
   origin that is the content, holds it (content of 8 bytes or more) or holds its BLAKE3 hash (bytes or hex), and an entity
   id that `entity_id` or `EntityId::of` makes from the label or a field. A hash by another function passes; the check catches
   the plain cases, the rule binds the rest. A kind cannot declare itself erasable: `KindDecl` lacks the field
   (TRIAL[memory-15]). The contact's address claim collided with the rule (TRIAL[memory-16]). No existing caller in the
   workspace is refused (Replica's and Project's ids and origins checked).

### What changed for callers

No public name or signature changed or went. Added: `IndexDoc::sources`, `IndexDoc::new`, `IndexedRow::sources`,
`WordCount::sources`, `index::{partition_key_of, sources_id, PURPOSE_SOURCES, WORK_INDEX_OWED}`, `index_arrived`, `purposes`,
`entity_id`, `mark_key_of`, `archive_key_of`, `sources_admit`, `Lineage::marks`, `DerivedOnErase`, `DERIVED_ON_ERASE`,
`shapes::CONTENT_IN_ORIGIN_MIN`, `words::ID_FROM_CONTENT`, the module `indexing`. Behaviour changed on purpose: `kinds()` is
longer (Replica's tests declare the index kinds twice: see "For the lead"); `erase_begin` and `archive` delete index rows;
`restore` owes `memory.index.owed`; a close of a claim rewrites its index entries; the writes refuse an id made from content;
the address claim of a new contact has another id; a fold of a confirmation built on an old moment is refused stale;
`admit_way_in` refuses a vector entry of an erased row; `plain_search` hands the cut to the index.

### The trial points, plainly

- **What the join of two halves built apart cost.** In the files of the first pass, 156 lines removed and 571 added
  (`moves.rs` alone 280 changed lines; the kernels 24 removed and 162 added, most of them tests), plus three new files
  (`indexing.rs` 174, `tests/memory/second_pass.rs` 528, `src/tests_second_pass.rs` 65). The kernels' algorithms did not change;
  each interface type grew one field. What the fixed interface got wrong, each invisible to both builders because each
  half's tests passed alone: (1) `IndexDoc` had no lineage, so the index could not narrow a derived row (the fault asked
  about); (2) the per-row `entries_for` and `remove_entries` could not share a count, and the rows half joined them in five
  moves, so every batch of several rows counted wrong; (3) `written` was "when the row was written", not "the moment of its
  stamp, each time it is stamped": the rows half gave an entity the moment of an edit that did not stamp it, and never
  rewrote a claim's entries when its close stamped it again; (4) the interface assumed the index holds what is stored, while
  the read shows only what is shown, so archived and erasing rows stayed findable and counted; (5) `fill_vector`'s `None`
  meant two things (the index builder found it); (6) nothing indexed a row already stored, though an arrival and a restore
  need it, because only Memory can read the text in a body.
- **Is "narrow before any count" exact now for derived rows?** Yes on one machine, for every number the index computes
  (each term's document frequency, the document count and mean length, every cosine, the walk's weights), tested bit for bit,
  on one condition: the Gate stamps a Memory batch with `WriteContext.at`. Two losses of recall remain, no leak: an entity
  with an edit a reader may not see (TRIAL[memory-17]); a restored row until the next `tick` (TRIAL[memory-14]). **Cost per
  search**: no extra read (the marks are inside each entry); per entry looked at, one `ScopeValue::admits` more per distinct
  mark; the corpus reads one count row per partition, and partitions split by distinct source marks: rows derived from the
  same sources share one, and in the worst case (each derived row from its own sources) the search reads one count row per
  derived row of the queried tables, the same order as scanning their word documents. The read back is one `read_row` per
  hit returned, not per hit of the whole index. **Cost in bytes**: every entry of a derived row (each posting, its word
  document, its list, its text, its vector, each edge twice) carries the marks, 39 to 147 bytes each (an id is 33 bytes, a
  place 36 to 135); a derived row of 200 distinct words from 5 sources carries about 40 kB more.
- **What the rank-1 proof of step 4 (an erased row never comes back, on two machines that are not alike) still needs from
  Memory.** (1) Memory's local reach for an erase that arrives: the sender's marks name the sender's reach; a row derived on
  the receiving machine from the erased row (not yet sent) is not named and stays readable by its copied marks, so under the
  reading built (memory-9) a derived row survives its source's erase there. A move `erase_arrived(view, cx, asked)` that
  makes the local statement and takes those rows out is left to build. (2) Mark strength (`Mark::rank`) is private and
  Replica's merge re-implements it. (3) From Replica, not Memory, but the proof would fail on it: one `Upkeep` per batch in
  `behind.rs` and `eviction` (counts left behind on the receiving machine, against ME-8's "every index"); `admit_way_in` for
  an arriving vector entry (built here); an index marker for an arriving document edit. Built and ready for it: arrivals are
  indexed from the key alone (`index_arrived`), sealed on arrival (`seal_arrival`), refused after a mark (`admit_way_in`),
  confirmations fold without loss.

## Built

- **The three shapes** (`src/shapes.rs`). A record (`RecordBody`, table `memory.record`; its writer may say when what it
  tells of `occurred`, and its stamp says when the vault learned it, which no writer can say), an entity (the fixed
  `EntityBody`, table `memory.entity`) with a text document kept as one row per stamped edit (`DocumentEdit`, table
  `memory.document`), and a claim (`ClaimBody`, table `memory.claim`, keyed by its subject first). A claim has two clocks:
  `holds` (when it is true) and `believed` (when the vault believed it). Edges between entities (`EdgeBody`, table
  `memory.edge`) carry a weight that is written in place. Every row carries who wrote it (the stamp, plus `Writer` in the
  body), when (the stamp), where (its `Place`, whose four keys are four fields with no default; a doctest shows that a
  place with three keys does not compile) and what it came from (its `Lineage`). Ids come from a kind and an origin, never
  from content (`record_id`, `claim_id`).
- **Lineage** (`src/lineage.rs`). A derived row's `Lineage` sits beside it in `memory.lineage` (ARCH-0099 1.3: "in the side
  table, not in the row's body"). It holds the rows it was written from and every source its words came from, at any depth,
  each as it was read at the write: place, written moment, level. It only grows. From it alone: `admits` (a reader sees the
  row only where the row and every source admit it, by the reader's `ScopeValue`); `erase_statement` (what an erase reaches);
  the seals of a redaction and of a retention drop, in the same batch (R5); `seal_arrival` for a row that arrives after its
  source was erased.
- **The life of a row** (`src/life.rs`). Table 1.5 as three `Life` statics, because "three things move apart":
  `BELIEF_LIFE` (believed, replaced, withdrawn), `APPROVAL_LIFE` (written, approved, proposed, rejected), `PRESENCE_LIFE`
  (born, shown, archived, deleted, the five erase states, sealed). `INVARIANTS` holds ME-1 to ME-13. Every move calls
  `go` or `only` before it builds its batch.
- **The moves** (`src/moves.rs`), each `fn(view, values, input) -> Result<Batch, Refusal>`: `put_record`, `put_entity`,
  `edit_document`, `state_claim`, `supersede_claim`, `withdraw_claim`, `accept_claim`, `reject_claim`, `put_edge`,
  `set_edge_weight`, `archive`, `restore`, `delete`, `drop_by_retention`, `redact`, `erase_begin`, `purge`, `sweep_done`,
  `confirm_erase`, `close_erase_case`; and the judgement `admit_way_in` (an arrival or a backup restore). Since the second
  pass every move builds one `index::Upkeep` for its whole batch (see "Second pass").
- **The marks** (`src/marks.rs`). Redaction, delete and erase marks under the row's key in `memory.mark`; they outlive the
  row and a stronger one replaces a weaker one, never the other way. The archive mark is in `memory.archived` and stays on
  one machine. `presence` works out a row's state from the row, its marks and its lineage.
- **The erase**, in the two commits of table 1.5. First: the soft mark and the emptied body on every row reached, the case
  (the reach) on the asked row's mark, and the marker `memory.erase.purge`. Second (`purge`): rows, lineage and index entries
  gone, the permanent mark, the markers `memory.erase.sweep` and `memory.erase.carry` (for Replica). Then `sweep_done`,
  `confirm_erase` (complete in the vault when every machine Replica says held the bytes has confirmed) and
  `close_erase_case` (each machine that never confirmed was removed; the case names them).
- **The scoped read** (`src/read.rs`): `read_row`, `read_rows`/`count_rows` with a `Filter` by kind, place and time, the
  short forms `read_by_kind`, `read_by_place`, `read_by_time`, and `read_record`, `read_entity_seen`, `read_claim`,
  `claims_about` (history included), `read_document`. Each narrows before any cut or count; a withheld row reads exactly as
  one never written. `plain_search` hands its cut to `index::search`, which since the second pass narrows by the same rule,
  and reads every hit back through `narrow_hits` as a guard.
- **How far content is believed** (`src/belief.rs`): `source_fits_writer`, `approval_at_birth(writer, source, stake)`,
  `may_replace`, `waits_beside_a_persons_word`. See the section below for what the docs leave open.
- **The contact** (`src/contact.rs`): an entity of kind `memory.contact` with claims of `memory.contact.address`;
  `add_contact`, and `contacts_for_address` for the Gate when it binds an audience. A contact is not `people.person`.
- **Kinds, words, purposes, work**: `kinds()` (record, claim, contact, document edit, edge, lineage, three marks that travel
  and stand over a restore, the archive mark that stays on one machine, and the seven index kinds), `words()` (17 words),
  `purposes()` (5), `words::work()` (5 kinds of work owed). Each is the whole crate's.
- **The index kernels** (`src/index/`): the word index with BM25, the vector index by exact cosine, the graph walk, their
  upkeep (`Upkeep`), their erase from the row key alone, `search`; see `src/index/NOTES.md`.
- **The join** (`src/indexing.rs`): what each shape's index entry is told (text, edges, the stamp's moment, the sources'
  marks), for a write and for a stored row (`index_arrived`).
- **Tests** (76, all pass, through `Store::open_in_memory`): `tests/memory/rows.rs` 27 (one per invariant ME-1 to ME-7, ME-9 to
  ME-13, the tables' faults, reads, search narrowing, content trust, documents, edges, contacts, kinds); `tests/memory/second_pass.rs`
  13; `tests/memory/third_pass.rs` 18; `src/index/tests.rs` 17; `src/tests_second_pass.rs` 1. Two doctests (the four keys).
- **Third pass**: `arrived` (an erase or a delete that arrives), `erase_steps` (one step per marker of the erase, and its
  report), `keys` (every side-row and marker key both ways), `narrowed` (the read door behind a narrowed view), a public
  `level_of`, `index_arrived_many`, and the writer classes `Core` and `Machine` (see "Third pass").

## Not built as designed

- **TRIAL[memory-1]** Who wrote a row. DESIGN.md 3.5 judges content by "who wrote it (a person or a model)". The
  `core_store::Stamp` holds only `who: Id`, and People's `PersonKind` sits above Memory. Built: a `Writer { id, class }` and
  the `Source` label in every body Memory writes, handed in by the Gate in `WriteContext`. The Gate must check
  `writer.id == stamp.who` at the commit; nothing in this crate can. A `class` field on the Stamp would remove the doubling.
- **TRIAL[memory-2]** Where a pack's rows of Memory's shapes live. ARCHITECTURE.md: "a pack's tables sit under the pack's own
  name as a prefix". The fixed `entity_draft` already puts every entity kind in `memory.entity`. Built: every record, claim
  and entity, of any kind, is in Memory's table for its shape; the kind's own name is the row's `kind`. So the Gate's rule
  can be one line: only Memory's moves write a `memory.*` table. A pack's `KindDecl` for a record then names `memory.record`.
- **TRIAL[memory-3]** Table 1.5 has no row for a redaction, for sealing a row that is already there (ME-13 asks for it "in the
  commit that redacts or drops"), or for deleting a sealed row. Five rows were added at the end of `PRESENCE_LIFE`, marked.
- **TRIAL[memory-4]**, ENDED by row a-text-rewritten-on-two-machines-is-kept. The document of an entity was one row per
  edit, keyed by entity, number and writer, folded in key order, so one writer's edits on two machines met at one key. Now
  every write over an entity that stands is a text operation; the old form is read for ever and written only for the text
  an entity is born with. A text put whole says so (`OperationRow::whole`) and the entity's row names it
  (`EntityBody::text_version`): of two put apart the head reads the named one, or the newest put after it
  (`text_ops::standing`).
  LIMIT: one writer who makes ONE entity on two machines apart, with a text on each, still makes one birth key.
- **TRIAL[memory-5]** The search. R4 says the core narrows before any cut, count or score. First pass: `IndexDoc` carried
  only the row's own place, so a row whose sources withheld it took a slot of the index's cut (#10215) and counted in its
  word statistics (#9980); Memory asked the index with no cut. Second pass: exact (see "Second pass", point 1); the index is
  handed the cut. Left as a mark because the read back stays as a guard, and two limits remain (memory-14, memory-17).
- **TRIAL[memory-6]** The place of a mark. A Store row must have a place. Built: the whole world of the row, so the mark
  names no facet, relationship or project and reaches every copy of that world. Whether Replica carries a mark by place
  is Replica's to say.
- **TRIAL[memory-7]** The sweep job. Table 1.5: "the core, at `tick` (a Schedule row, taken as a Run)". Memory sits below
  Schedule and Run and cannot write either. Built: a marker `memory.erase.sweep` in the purge commit; the Gate turns it into
  the due row.
- **TRIAL[memory-8]** Finding what was derived from a row scans every lineage row. ARCH-0100 has a table by source
  (`FLOOR_OPEN_BY`); not built.
- **TRIAL[memory-9]** What an erase does to a row derived BEFORE the erase. Two readings; the sentences are in "Second
  pass", point 6. Built: it is erased with its source (`DerivedOnErase::ErasedWithSource`). The other reading is the one line
  `pub const DERIVED_ON_ERASE` in `src/lineage.rs`; each reading has a test.
- **TRIAL[memory-10]** Who confirmed an erase. First pass: kept on the asked row's mark only, so two confirmations written at
  once could lose one. Second pass: Replica's rows (one per machine, replica-12) are the record; Memory's case is a copy folded
  from them one machine per commit (`core_replica::next_memory_confirmation`), and each fold now expects the mark as it read
  it, so two folds built on one moment cannot write over each other (the second is refused `store.stale`, tested). A
  confirmation that arrives before this machine's sweep waits in Replica's rows.
- **TRIAL[memory-11]** A source the writer cannot read (not on this machine, withheld from the writer's view, deleted) is
  `Unknown` and admits no one (ARCH-0099 C5). ARCH-0100's waiting state (an open entry taken in when the source lands) is
  not built: a derived row that arrives before its source stays unreadable here.
- **TRIAL[memory-12]** A delete asked by a person does not follow lineage; what was derived stays readable by the source
  marks it carries. R5 names erase, redaction and retention drop, not delete; ARCH-0038's built code clears derived rows on
  delete too. One line to change if he wants delete to seal them.
- **TRIAL[memory-13]** Redaction rewrites a record's text or a claim's value. A document's past edits and an entity's
  `fields` cannot be redacted here: the old words of a document stay in its edit rows.
- **TRIAL[memory-14]** (second pass) The index holds only rows that are shown. Table 1.5 says an archive is "a local mark",
  and ME-8 that an erase removes index entries "in the same transaction as the purge". Built: an archive takes the row's
  entries out and a restore owes them again (`index::WORK_INDEX_OWED`; `restore` is not handed the kind, so the Gate drains
  the marker with `index_arrived`); the first commit of an erase takes the reached rows' entries out with the emptied body
  (the index keeps a copy of the text, memory-index-4, which must not outlive the body), and the purge removes what is left.
  Without this an archived or erasing row would take a slot of the index's cut and count in its statistics. Cost: a restored
  row is not found until the next `tick`, and a vector is filled again.
- **TRIAL[memory-15]** (second pass) `KindDecl` has no field that declares a kind erasable. Built: every kind of Memory's
  three shapes is taken as erasable (table 1.5 lets an erase begin from every state), so the rule of ids binds all of them.
- **TRIAL[memory-16]** (second pass) ARCH-0002 type 82 keys a contact by the vault person and the counterparty's first
  address; the address claim used the same origin, so its id held its own value and the rule of ids refuses it. Built: the
  address claim's origin is the contact's id; `address_claim` finds it from the contact's origin as before. The contact's own
  id still holds the address: its erase mark tells whoever knows the person and the address that the vault knew that contact.
- **TRIAL[memory-17]** (second pass) An entity's index entry holds its document's words, and `read_document` withholds the
  document from a reader who may not see every edit and every edit's source. Built: the entity's entry carries each edit's
  place, moment and level and each edit's lineage as sources. So a reader who may see the entity but not one edit finds the
  entity by no word, its label included (a loss of recall, never a leak). Two entries per entity (label apart, document apart)
  would mend it.
- **TRIAL[memory-18]** to **TRIAL[memory-22]** (third pass): a late part judged by its entities' marks; the one old carrier
  Memory can name on a machine (the Store's journal); "complete on this machine" on a mark that travels, so a local record of
  each machine's sweep and a second sweep marker; a body's door with no scope value; the writer classes of the core and of a
  machine. Each in full under "Third pass", "New TRIAL points of this pass".

## The trial points of the first pass, plainly

- **Can "who may read a derived row" be decided from a ScopeValue alone?** Yes, if the lineage carries each source's place,
  written moment and level, copied at the write. Then the read is the row's own check and one `ScopeValue::admits` per
  source, and needs no other notion and no walk. Three limits. (1) `Place::stricter` cannot stand for two sources: a sight
  at the stricter place holds the derived row's place but not its sources' wider places, so one place over-admits (test
  `the_stricter_of_two_places_cannot_stand_for_two_sources`). The rule must keep every source. (2) A source's own rule in the
  docs (a mail policy by its people, a thread by a live grant) must already be a sight of the `ScopeValue`; the Gate builds
  that, and whether every such rule fits a place is not shown here. (3) ARCH-0100's "Waiting: a live owner whom every source
  policy names" needs to know who is an owner; a `ScopeValue` does not say, so it is not built (TRIAL[memory-11]).
- **Is the entity body as fixed (kind, label, fields, level) enough?** For storing, placing and narrowing, yes: the document
  and the lineage fit beside it in their own tables without a field. It lacks: who wrote it as a class and where its content
  came from (so no content trust is judged on an entity's own facts); an approval state (an agent's new entity or a merge of
  two cannot be held for approval). And `fields` are facts that change in place with no history and no source: a second way
  to hold a fact beside claims, against ME-1. They should hold only names of identity that are not beliefs. Also, People and
  Project writing with `entity_draft` alone get no lineage and no index entries; they should call `put_entity`.
- **What an erase must leave behind.** The permanent erase mark under the row's key, for good (RP-3), on every reached row:
  the row's table and id, the moment, the case (the keys of every reached row) and its stage; never content, place or kind.
  A late arrival meets it in `admit_way_in` and in every birth with the same id. **Is it a fingerprint?** Of the origin, yes;
  of the content, no, because ids are made from a kind and an origin. Anyone who can read the marks and knows an origin (a
  mail's message id) can confirm that the vault once held that row. A pack that used a content hash as its origin would make
  the mark a fingerprint of the content and would block those bytes on every machine for good (ARCH-0038 notes the same of
  a mark on a content-addressed id). Memory cannot key its marks with a vault secret: it does not lean on Secret. The
  design should say what an id may be made from (second pass: the rule is written and checked, point 7 above).
- **What in table 1.5 needs Replica or the Gate.** The Gate: who may erase (an Owner on his own proof, the veto window),
  the receipts of both commits, draining the three markers, turning the sweep marker into a Schedule row and a Run, retiring
  the keys (Secret), checking `writer.id == stamp.who`, and refusing any body batch that writes a `memory.*` table directly.
  Replica: who else holds the bytes (the statement's second half, and `held_by` for ME-6), carrying the erase on, calling
  `admit_way_in` and `seal_arrival` at `receive`, merging marks by union, holding a confirmation that arrives before this
  machine's sweep, and the protected rows of RP-3 (a delete mark for them is refused; `KindDecl` has no field that says so).
  Machine: removing a machine that never confirms (close the case).

## How far content is believed: what the docs leave open

Built as three axes (ARCH-0040): writer class, source label, stake. Open in the docs, and built as said:
- Generated content at an ordinary stake: the 2026-07-02 amendment wants "explicit permit + auto_checker"; his words of
  2026-09-22 say a reversible, non-critical claim lands at once. Built: his newer words. The permit is a Setting this crate
  does not read.
- Who decides the stake: handed in. A kind's declaration has no field for it.
- A peer agent replacing another agent's claim "needs a ruling receipt": not built; allowed.
- A person's critical statement: approved (the person is the one who would answer the ask).
- Whether a model may rewrite an entity's label or a document a person wrote: the docs are silent; not judged.

## Open questions and choices marked

- `OPEN[S1-Q2]` at `plain_search` and at `index::search` (and ME-8 holds only under answer A).
- `CHOICE[C48]` the vector fill is work owed by a marker; `CHOICE[C74]` the embedder is a port with an empty state, and Replica
  calls the walk directly.
- `CHOICE[C9]` contacts kept by Memory; `CHOICE[C11]` who may read a derived row is Memory's alone; `CHOICE[C18]` complete
  only after every holder confirms (also at `carry_step`); `CHOICE[C30]` the division of an erase; `CHOICE[C36]` the owed purge
  tried again at `open` and `tick` (also at `purge_step`); `CHOICE[C71]` narrow before any cut, count or score.
- Third pass: `OPEN[S1-Q2]` at `narrowed::plain_search`; TRIAL ids memory-18 to memory-22 (see "Third pass").
- Fourth pass: TRIAL ids memory-23 to memory-25 (see "Fourth pass").

## Invariants not tested here

Since the third pass the list is in "Third pass", "The trial points, plainly" (ME-5's receipt, ME-6 with Replica's true
record, ME-8 in one `receive` commit, ME-11's other half, ME-12 after a crash, and step 3's first proof on two machines). The
first and second passes' lines below stand where the third did not change them.

- **ME-8**: tested here on one machine (every index row of the purged rows is gone, counts included; a late vector is refused;
  third pass: an erase that arrives takes every entry and count of this machine's reach).
  "On each machine" needs the Gate and Replica: see "Second pass", the rank-1 proof.
- **ME-6** is tested only with the holders handed in; that the list is Replica's true record needs Replica and two machines.
- **ME-4, ME-7 for arrivals**: `admit_way_in` and `seal_arrival` are tested as judgements; that `receive` calls them needs the
  Gate and Replica. Step 3's first proof (1.19: ME-3, ME-4, ME-6, ME-8, ME-12 on two machines that are not alike) is not here.
- **ME-11**: only Memory's half (the reach) is tested; "recoverable, the last, or unknown" is Replica's.
- **ME-12**'s retry at `open` and `tick` is the Gate's; here only the record of the owed purge and an idempotent purge.

## Left to build

The trash listing (reads of archived rows); a table of rows by source (TRIAL[memory-8]); ARCH-0100's waiting state
(TRIAL[memory-11]); redaction of documents (TRIAL[memory-13]); normalising an address before `contacts_for_address`, and a
lookup that is not a full scan of claims; two index entries per entity (TRIAL[memory-17]); a cache of corpus sums per
partition outside the store (TRIAL[memory-25]). Done in the fourth pass: `redaction_arrived`. Done in the second pass: the
vector marker of an erased row (`vector_fill` says `NothingOwed`; the Gate clears it). Done in the third pass: the erase as it
arrives from another machine (`erase_arrived`), the erase's steps to its end (`erase_steps`).

## Lifted

Nothing. Today's engine keeps these rules in `src/claim/`, `src/source_audience/` and `src/deletion/`, none self-contained.

## For the lead

- Stamp: a writer class field would remove TRIAL[memory-1]; until then the Gate checks `writer.id == stamp.who`.
- The Gate must refuse a body's batch that writes any `memory.*` table except through Memory's moves (TRIAL[memory-2]).
- The Gate must stamp every batch of a Memory move with `WriteContext.at` as `Stamp.when`: the index narrows by that moment
  and the read by the stamp; if they differ, an entry admits a reader the read does not.
- The Gate's `tick` drains `index::WORK_VECTOR` with `index::vector_fill` (Filled: the batch and the clear; NothingOwed: the
  clear; NoAnswer: keep) and `index::WORK_INDEX_OWED`, `replica.index_arrival`, `replica.index_owed` with `index_arrived(view,
  &index::decode_row_key(key), &tables.kinds)` plus the clear. The three markers name one thing; Replica's two could be
  `index::WORK_INDEX_OWED`.
- The Gate's `open`: Memory's purposes are `core_memory::purposes()` (index ones included); words `core_memory::words()`;
  kinds `core_memory::kinds()` (index kinds included: do not add `index::index_kinds()` again).
- Merge: two tests of Replica add `index::index_kinds()` beside `core_memory::kinds()` and would now declare those kinds
  twice: `crates/replica/src/tests.rs` lines 70-72 (the `has_index` arm of `register`) and `crates/replica/src/copies/tests.rs`
  line 56. Drop those lines (a machine "without the index" then needs the index kinds filtered out instead).
- Replica: every batch that takes the entries of several rows out must use ONE `index::Upkeep` (`Upkeep::new(view)`, `.remove`
  per row, `.finish()`), not `index::remove_entries` per row joined: `behind.rs` (the take-replacement loop and `eviction`)
  and any commit that joins several arriving marks. Today they count one row of each partition and leave counts behind.
- Replica: call `admit_way_in` for every arriving row, a vector entry (`memory.index.vector.entry`) included; owe the index
  marker for an arriving document edit too (its kind indexes nothing, but its entity's entry holds its words); use
  `core_memory::mark_key_of` and `archive_key_of` instead of re-deriving the layout (replica-4).
- `KindDecl.erased_with` cannot say "everything derived by lineage, whatever its kind"; Memory's `erase_statement` is the
  answer; the field should say so or go. `KindDecl` has no field for RP-3's protected rows, none for a claim kind's stake and
  none for "erasable" (TRIAL[memory-15]).
- People and Project should write entities with `put_entity`, not `entity_draft` alone, to get lineage and index entries.
- Third pass, for Replica: the one call that replaces its reach (`erase_arrived` / `delete_arrived` with
  `MarkLanding::ByCaller`) and the lines it replaces are listed in "Third pass", item 1. Move this machine's confirmation of
  an arriving erase from the arriving commit to after its sweep (`EraseStep::confirm_here`, memory-20).
- Third pass, for the Gate:
  - `tick`: drain `memory.erase.purge` with `purge_step`, both sweeps with `sweep_step` (compact when `needs` says so), and
    `memory.erase.carry` with `carry_step` beside Replica's `carry_erase`, writing as `WriterClass::Core`.
  - `receive`: call Replica's arrival, which then calls `erase_arrived`, and use `index_arrived_many` for a run's rows; the
    sending machine's fold writes as `WriterClass::Machine` (g7r-5).
  - G3's view: add `index::entry_admitted` for index tables; use `level_of`, `row_of_side_key` and
    `entity_of_document_key`.
  - `CoreFacts` gains `scope: ScopeValue` for core read verbs (verbs-a-1).
  - Declare a job for the sweep only if the tick should not drain it as a marker. Built: a marker, drained like the purge.
- Third pass, names: `core_memory::erase_progress` (the owner's report) and `core_replica::erase_progress` (the carrier's
  record) are one name for two things. Replica's could become `carry_progress`.
- Fourth pass:
  - Replica: `merge.rs` `stronger_mark` should keep `core_memory::case_kept`'s case (memory-23). `receive.rs` should call
    `redaction_arrived` (replica-23).
  - Gate and Replica: the tests that read the shared count row are listed under "Fourth pass", item 3. Read the counts with
    `index::counts_in`.
  - Gate: TRIAL[gate-j7c-1] closes. A writer with a window now lands, and the view needs no change.
- Outside crates added: none.

## Size

After the fourth pass: code 4,680 lines, tests 2,968 lines, 84 tests and 2 doctests (see "Fourth pass", "Size of this pass").
Whole crate after the third pass, `wc -l`: code 4,618 lines (`src/` 3,481 with the new `arrived.rs` 148, `erase_steps.rs`
224, `keys.rs` 108, `narrowed.rs` 139; `src/index/` 1,137); tests 2,512 lines (`tests/memory/rows.rs` 572, `tests/memory/second_pass.rs`
528, `tests/memory/third_pass.rs` 829, `src/index/tests.rs` 518, `src/tests_second_pass.rs` 65). After the second pass: code 3,661
(2,624 + 1,037; its note said 3,761, a slip), tests 1,678. First pass: code 3,167 (2,208 + 959), tests 1,015. Last runs on a shared build machine
after a touch of `lib.rs`: `nice -n 10 cargo check -p core-memory` 6.5 s wall (cargo: 5.2 s); `nice -n 10 cargo test -p
core-memory` 10.8 s wall, the tests themselves under 0.2 s (76 tests, 2 doctests).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A derived row whose source is redacted is sealed in the commit that redacts or drops it. Guard: `tests/memory/main.rs::fourth_pass::a_redaction_that_arrives_seals_what_was_derived_here`. Break: in `src/arrived.rs`, `redaction_arrived`, `let (seals, sealed) = seal_derived_keys(view, &mut ix, &BTreeSet::from([marked.clone()]), SealCause::SourceRedacted)?; batch = batch.and(seals).and(ix.finish());` becomes `let _ = seal_derived_keys(view, &mut ix, &BTreeSet::from([marked.clone()]), SealCause::SourceRedacted)?; let sealed: Vec<RowKey> = Vec::new(); batch = batch.and(ix.finish());`.
- **secret leaves**: Every holders list on a row's way, including each source's, must admit its reader. Guard: `tests/memory/main.rs::held_rows::a_row_written_from_a_held_row_is_read_by_its_holders_and_the_owner_alone`. Break: in `src/holders.rs`, `on_the_way`, `std::iter::once(key.clone()).chain(subject).chain(sources).filter_map(|on| holders_of(view, &on).or_else(|| held_by_its_kind(&on))).collect()` becomes `let _ = &sources; std::iter::once(key.clone()).chain(subject).filter_map(|on| holders_of(view, &on).or_else(|| held_by_its_kind(&on))).collect()`.
- **secret leaves**: An index entry is given to a reader only where the reader may see the indexed row. Guard: `index::tests::a_narrowed_search_counts_only_rows_the_reader_may_see`. Break: in `src/index/mod.rs`, `entry_admitted`, `key.table != TABLE_COUNT && entry_of(key, row).is_some_and(|of| of.admitted(scope))` becomes `{ let _ = (row, scope); key.table != TABLE_COUNT }`.
- **secret leaves**: A kept row whose roster is not folded here, or whose conversation does not read, is given to the Owner alone. Guard: `tests_kept_readers::a_threads_turn_before_its_roster_is_folded_is_the_owners_alone`. Break: in `src/kept_readers.rs`, `judge_kept_belongs`, `Belongs::MissingRoster | Belongs::NoConversation => Judged::Refuses,` becomes `Belongs::MissingRoster | Belongs::NoConversation => Judged::NoRoster,`.
- **secret leaves**: archive is never erase, and delete is never erase: a deleted row can come back from a backup; an erased one cannot. Guard: `tests/memory/main.rs::erased_key_closed::a_derived_row_that_went_with_an_erased_source_stays_closed_at_its_key_for_good`. Break: in `src/moves.rs`, `admit_way_in`, `Some(m @ Mark::Erased { .. }) => return Err(gone(&m)),` becomes `Some(m @ Mark::Erased { .. }) if way == WayIn::Arrival => return Err(gone(&m)),`.
- **read/write beyond grant**: A model's claim never replaces what a person stated; only a person may close it as replaced. Guard: `tests/memory/main.rs::rows::a_models_claim_never_replaces_what_a_person_stated`. Break: in `src/belief.rs`, `may_replace`, `&& new_writer != WriterClass::Human` becomes `&& false && new_writer != WriterClass::Human`.
- **read/write beyond grant**: A body's claim move refuses a claim about an entity its reader is not shown. Guard: `tests/memory/main.rs::body_moves::a_claim_about_an_entity_its_reader_is_not_shown_is_refused`. Break: in `src/body_moves.rs`, `claim_from_shown`, `if about_entity && !shown(&entity_key(new.subject)) {` becomes `if false && about_entity && !shown(&entity_key(new.subject)) {`.
- **read/write beyond grant**: A body's move refuses any named source its reader is not shown (withheld, absent or other pack's row alike). Guard: `tests/memory/main.rs::layout_in_batch::an_entity_put_from_a_row_of_its_own_act_goes_with_that_row`. Break: in `src/body_moves.rs`, `sources_shown`, `if written_from.iter().all(|key| citable(key) && shown(key)) {` becomes `if written_from.iter().all(|key| citable(key) || shown(key)) {`.
- **read/write beyond grant**: A claim held for approval is accepted only by a person. Guard: `tests/memory/main.rs::claims_from_a_body::a_body_accepts_a_proposed_claim_its_reader_is_shown_for_a_person_and_no_other`. Break: in `src/body_moves.rs`, `accept_claim_shown`, `if cx.writer.class != WriterClass::Human {` becomes `if false && cx.writer.class != WriterClass::Human {`.
- **read/write beyond grant**: A derived row may be built only on an approved claim, never on a proposed or rejected one. Guard: `tests/memory/main.rs::rows::a_row_is_not_built_on_a_proposed_or_rejected_claim`. Break: in `src/lineage.rs`, `read_sources`, `if !allowed {` becomes `if false && !allowed {`.
- **read/write beyond grant**: A document operation counts only when its key id is the hash of its whole content. Guard: `tests/memory/main.rs::text_ops::a_document_operation_whose_id_is_not_its_content_s_hash_reads_as_missing`. Break: in `src/text_ops.rs`, `bound_op`, `op_id(&body) == id` becomes `true`.
- **sole-copy data lost**: An erase reach written by a sender reaches only rows related to the asked row, never unrelated rows. Guard: `tests/memory/main.rs::another_notions_row::an_unrelated_row_named_in_an_erase_reach_stays_out_of_the_purge`. Break: in `src/lineage.rs`, `related_reach`, `let found = of_case(k) || related.iter().any(|from| one_step_from(view, from, k));` becomes `let found = true;`.
- **sole-copy data lost**: A redaction that arrives never replaces a delete or erase mark with a weaker mark. Guard: `tests/memory/main.rs::fourth_pass::an_arriving_redaction_never_weakens_a_delete_or_erase_mark`. Break: in `src/marks.rs`, `mark_draft`, `if &old == mark || old.rank() > mark.rank() {` becomes `if &old == mark {`.
- **sole-copy data lost**: Replacing a belief never rewrites the old claim's value; only its close changes in place. Guard: `tests/memory/main.rs::rows::replacing_a_belief_never_rewrites_the_old_claim`. Break: in `src/moves.rs`, `close_claim`, `body.believed.until = (to != BeliefState::Believed).then_some(at);` becomes `body.believed.until = (to != BeliefState::Believed).then_some(at); body.value.clear();`.
- **sole-copy data lost**: archive is never erase, and delete is never erase: a deleted row can come back from a backup; an erased one cannot. Guard: `tests/memory/main.rs::judged_words::a_deleted_entity_and_a_taken_claim_id_are_told_only_to_a_reader_who_could_see_the_row`. Break: in `src/moves.rs`, `archive`, `.expect(archive_key(key), Expected::Absent)` becomes `.expect(archive_key(key), Expected::Absent) .expect(key.clone(), Expected::Version(row.version())) .delete(key.clone())`.
- **sole-copy data lost**: the erase's receipt and its sweep job commit with the purge, not before it; the receipt holds none of what was erased. Guard: `tests/memory/main.rs::third_pass::me_6_an_erase_waits_for_every_holder_and_closes_only_when_the_silent_one_was_removed`. Break: in `src/moves.rs`, `purge_batch_in`, the line `.owe(words::WORK_ERASE_SWEEP, key_bytes(asked))` is deleted.
- **sole-copy data lost**: Memory never takes out by its own key a row of another core notion; that notion's own moves take its rows out. Guard: `tests/memory/main.rs::another_notions_row::a_delete_or_an_erase_asked_of_memory_for_another_notions_row_is_refused_and_the_row_stands`. Break: in `src/shapes.rs`, `is_taken_by_key`, `!is_side_table(table) && core_rows::store::core_only_table(table).is_none()` becomes `!is_side_table(table)`.

## Trial points audited for Wave 0 strict marks gate

- **TRIAL[cw-c-layout-1]** `core/core-memory/src/shapes.rs:67`: Memory bodies are positional, so edits written before an added field end where the field begins and read as `None`.
- **TRIAL[join-addressed-sources]** `core/core-memory/src/lineage.rs:415`: a source mark of Memory carries no address yet, so every proved source is handed back.
- **TRIAL[join-space]** `core/core-memory/src/index/mod.rs:489`: default vector space kept so embedders written before spaces were named still compile; a host embedder names its own.
