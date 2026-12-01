# core-setting: notes of the builder (notion 9, Setting)

Check after a warm one-line edit: 1.16 s (0.50 s in an earlier measurement of this run; other builds ran both times). Tests (`cargo test -p core-setting`): 2.12 s. Lines of Rust: 6,454 (code 3,355; tests 3,099 in `tests.rs`, `tests/` and the test modules of `key.rs` and `compare.rs`). From `tools/crate_seconds.sh core-setting` on the builders' host, 5 jobs, at a load of 40 to 60 on 30 threads; the same edit across the workspace 7.21 s.

## The fan-out: three findings of the read of the whole core, mended (H3 with M31, H10, H18; fixed form `id | kind | weight | one line`)

FOS-1 | FAULT | heavy | Mended (finding H3). A read of a `Value` used stack for every level: one signed `setting.set` whose value nested 7,252 lists ended the process on a thread of the default size (880 on a stack of 256 KiB; the builders' host), and again at every open. `Value`'s reader (`core-decls`) counts the levels and refuses bytes past `VALUE_DEPTH_LIMIT` (64) before the next level is read, in every format and inside every holder (a signed act's bytes, `DefaultRow`, `ValueRow`, `ProposedDefault`, `FitRow`, a `KeyDecl`); the slot or the row then reads unreadable (SG-2). Tests: `tests/deep_value.rs`, in a thread with a small stack.
FOS-2 | FAULT | medium | Mended (finding M31). The read of a slot (`Reading::contribution`), the step back from a conflict (`Reading::combine`) and the judgement of a key with a supplied check (`Judging::judge`) each called themselves once for every act of a chain; each is a loop over a list of acts now. Before, 400 safe moves on one slot ended the process on a stack of 64 KiB, and 150 acts on a key with a supplied check did. The first form of the rewrite gave unreadable for an act that gives nothing of its own (a proposal) and saw two acts in conflict that count in full; it was found on a second reading of the change and mended (an act asked for from inside a read is worked out there with everything it was written after, so the reads are never more than two deep), and `an_act_that_saw_two_acts_in_conflict_gives_the_last_value_both_descend_from_at_every_step_of_a_ladder` holds it. The read as it stood and the rewritten read gave the same 28,358 reads over 3,600 random slots of acts, compared outside the suite.
FOS-3 | CONTRACT-GAP | medium | OPEN: time, and no abort (the lead's ruling: no cap). The fold of one more act reads the whole slot, and for a key with a supplied check it judges every act of the slot again, each against the acts before it. Acts on one slot against seconds of folding them all, on the builders' host: with a supplied check 100 acts 0.25 s, 200 acts 2.3 s, 300 acts 7.5 s (about the cube; the same before FOS-2); with none, 400 acts 0.2 s (about the square). Conflicts cost more: the step back from a conflict works out, for every act all heads descend from, the ancestors of every other, and a ladder of 60 conflicts, each seen by a proposal (180 acts), took 29 s to fold. Every open folds the log again. The mend when it is wanted: keep each act's verdict in the part and judge only the arriving act and the acts that named it.
FOS-4 | CONTRACT-GAP | light | OPEN by the lead's ruling (no cap the brief does not name): how many bytes may a Setting value have? Setting bounds the depth of a value and not its size. No read of a value aborts on its size (a decode allocates in proportion to its bytes). A bound would not sit in Setting: it sits in the Gate's `admit`, read from a Setting, before anything is held (the same read's M30), and at the frame of an act that arrives from another machine. ARCH-0086's value over 4 KiB that travels beside its act is not built.
FOS-5 | FAULT | heavy | Mended (finding H10). The keys whose default the vault accepted were one row holding a set, merged whole by the later stamp: two machines that opened under different builds apart ended with the shorter set, and the next open was refused `store.stale` every time. A key accepted after the first commit has a row of its own now (`accepted_key_row_key`), the keys accepted are those of every row of `setting.accepted` together, and `keys_new_in_build` takes a default row that stands. A VAULT WRITTEN BEFORE THIS: its one row (`accepted_row_key`) is read as it is, with every key an older build added to it, and is never written again; nothing is moved or rewritten at its first open; a key missing from that row whose default row stands is accepted again by a row of its own. The list is lost, as before, when that first row is gone or does not read. A machine on a build from before this change does not read the rows of single keys and meets the fault as before. Tests: `tests/accepted_keys.rs`.
FOS-6 | CROSS-NOTION | heavy | HALF BUILT (finding H18). `projection_at_open` is here and tested at Setting's edge (`tests/projection_at_open.rs`); THE GATE DOES NOT CALL IT YET. The call: in the Gate's `upkeep` of an open, for a rooted vault, after the batch of `keys_new_in_build`: `batch.and(core_setting::projection_at_open(&view, &gate.folded.setting, keys))`. Until it stands, a machine that learns a key in a later build reads the key's default, not the Owner's signed value, until some Setting act is folded there.
FOS-7 | SILENT | medium | `projection_at_open` deletes a stored value or mark of a key that travels when the part holds no slot or move for it. That includes a value set before the root under a build that did not know its key (the same read's M6): it is dropped at the open under the build that learns the key, on the one machine that held it; it is not signed late. Kept: a `sync: install` row, a value at a row of a pack's kind that no slot holds, every row of a key the build does not know.
FOS-8 | TYPE-GAP | light | A `Value` built in memory past 64 levels is not refused by `set`: it is written, and its row reads unreadable (the key's strictest). No caller's bytes can make one.

## The second core wave: a value at a row of a pack's own kind, after the third reading (need G80; fixed form `id | kind | weight | one line`)

WHAT A PACK'S BUILDER GETS (the one path this wave joins): a value of the pack's key at a row of the pack's own kind, set by whoever may write that row and change that key, read by the body, kept on the machine where it was set, gone with the row. Such a row has no making (`made: None`): it travels by the replica's merge, never as a signed act.

CW2C-1 | FAULT | heavy | Mends the third reading's heavy line and CW2B-5. No signed act touches a value stored at a row with no making, and the rule is in the fold itself (`fold_act_per_key`): a write at a row is held only from an act of `setting.set_at_row`, and only for the row the Gate proved for that act (`CountsBy::NotHeld` from `SettingFold`). Every other write at a row makes no slot and keeps no act, whoever signed it and whatever the act's kind. No payload of `setting.set_at_row` answers a place with no making, so no slot of the fold is ever at one, and `projection`, which writes the fold's slots alone, never deletes or rewrites a stored row there. Before, such a write was kept as a proposal and the projection took the stored row. Test `no_signed_act_touches_a_value_stored_at_a_row_with_no_making` (seen failing first: the stored cap 4 read as the default 10).
CW2C-2 | ORDER | medium | The third reading's second line. A row with no making that is removed and made again under the same key is the SAME place, so the read of the row made again leans on `end_values_at_row` having landed in the commit by which the old row left the machine's view: a removal or an erase made there, and a removal that arrives from another machine through the replica's merge. The function is asked by kind and row key and answers the same after the row is gone, with a folded part at hand or none; the Gate must call it on every such path. Test `a_value_at_a_row_that_left_through_a_merge_is_not_read_when_the_row_is_made_again`.
CW2C-3 | SILENT | medium | Changed with CW2C-1 for the signed path too: a write of `setting.set_at_row` at a row the Gate did not prove for that act (out of the signer's reach, a kind its key did not declare) is no longer kept and shown as a proposal; it is not held, and `recount` of an act the fold holds nowhere answers `setting.act_not_held`. A write the key's mark refuses the signer, at a proved row, is still kept as a proposal.
CW2C-4 | FAULT | medium | OPEN BEFORE THE SIGNED PATH IS JOINED (the third reading's third line; CW2B-4). After an erase of a row with a making, and after a removal whose clear counts for nothing, the fold still holds the slot's acts with the value's bytes, and the next `projection` puts the value's row again at the dead place. THE MEND IT NEEDS: `projection` is handed the places at rows that stand (or those that ended) and writes no row at another; or a ruling that a Setting's value at an erased row is not content an erase ends. Not mended here: no row has a making in this wave.
CW2C-5 | CROSS-NOTION | medium | OPEN BEFORE THE SIGNED PATH IS JOINED (the third reading's fourth line). The rooting and the making do not meet: with no root there is no signed act, so a value at a row is stored at the place with no making; `rooting_row_writes` signs only a write whose place binds a making, so it signs nothing for that value, and after the root the read asks the place with the making. THE MEND IT NEEDS: the join says what making a row has before the root; or `rooting_row_writes` reads the value at the place with no making, signs it at the place with the making, and the rooting deletes the old stored row; with a test that stores at `made: None` before the root. Not mended here.
CW2C-6 | CROSS-NOTION | light | `SettingPart::from_rows` (a vault with no root) makes a slot for every stored value, the ones at a row with no making included. Projected from the same view it changes nothing. A part made so and kept while the rows move on, or with signed acts folded onto it, would hold a stale value at such a place for `projection` to write: the Gate folds a rooted vault from the log, never onto a part made from rows (not checked here).
CW2C-7 | SILENT | light | Left of the third reading's light lines, not in this run's list: the bytes of one `setting.set_at_row` payload are pinned by no test; `row_place` and `slot_at_row` take `made` on trust; two test helpers repeat (`at_account`, `proved_at`).

## The second core wave: a value at a row belongs to the row as it was made (need G80; fixed form `id | kind | weight | one line`)

CW2B-1 | ORDER | heavy | Mends CW2A-7 and the second reading's heavy line. A stored row carries no mark of its making: `core_rows::store::Row` holds the stamp of its last write, which every put replaces and which differs from machine to machine. So the making is handed: for a row of a kind whose rows travel as signed acts the Gate hands the id of the signed act that made the row, `row_place_id(kind, row, made)` binds it and `RowWrite` names it. A row removed and made again under the same key is another place: no value of the old row is read for it, whoever removed the old row and whatever a clear counted for. A write signed where the removal was not seen names the old making and stays at the old place.
CW2B-2 | CONTRACT-GAP | heavy | A row of a kind whose rows do not travel as signed acts has no making (`made: None`). No signed value exists at it: no `RowWrite` answers such a place, and the fold counts a write at a row only in an act of `setting.set_at_row`. Its values are stored rows written unsigned (`set_as` / `clear_as` with `folded: None`) and leave by hand in the commit that removes or erases the row. A key names only kinds of its own pack and a pack's rows travel by the replica's merge, so today every value at a row is of this sort and stays on the machine it was written on.
CW2B-3 | SILENT | medium | `end_values_at_row` is tidying; no read leans on it. It gives no act to sign for an erase, for a row with no making and with no root. For a removal of a row with a making in a rooted vault it gives one clear per slot whose counted read is a value of a key that travels; a slot that reads no row gets none. The batch takes every stored value that no clear takes, with no supplied check and no entry in the list of changes (as CW2A-3).
CW2B-4 | FAULT | medium | Open, the Gate's: after an erase of a row with a making in a rooted vault the fold still holds the slot's acts, so the next `projection` writes the value's row again at a place no read asks. The same row stays after a removal whose clear counts for nothing. The mend needs the places of ended rows handed to `projection`, or a ruling that a Setting's value at an erased row is not content an erase ends.
CW2B-5 | CONTRACT-GAP | medium | MENDED in the fold by CW2C-1; the check of the pack table is still wanted. Was open, the pack table's: nothing refuses a `sync: vault` key that names a kind with no making. Its value is written unsigned, and `projection` writes every slot of a `sync: vault` key the fold holds, so a signed act of a kind of before that names the slot (it counts for nothing) makes the projection take the unsigned row. The check belongs beside the own-pack check of a key's `row_kinds`.
CW2B-6 | TYPE-GAP | light | `RowWrite` gained the required field `made` with no new version of its form: the act kind entered one run earlier and no act of it was signed outside a test. The id of a place with no making keeps its three parts of before; a making is a fourth part, and the framing counts the parts.

## The second core wave: a signed write at a row names the row in clear (need G80; fixed form `id | kind | weight | one line`)

CW2A-1 | CONTRACT-GAP | heavy | A place at a row is a one-way id (`row_place_id`), so the Gate could prove no row for a signed write and the write counted for nothing in a rooted vault. The act kind `setting.set_at_row` (`ACT_SET_AT_ROW`) carries `RowWrite { write, kind, table, row }` in the stored form; the fold refuses it (`setting.act_unreadable`) when the row named does not answer the place of its write, a set and a clear alike; `row_named` gives the Gate the row to prove. The acts of the kinds of before keep their bytes (one test over fixed bytes).
CW2A-2 | CROSS-NOTION | heavy | The rooting's batch act (`rooting_payload`, kind `setting.batch`) carried the values at rows by their one-way id: no machine could prove a row for them, so after a rooting they counted for nothing and the projection took their rows. Now the batch leaves them out and `rooting_row_writes` gives one act of the new kind per value at a row that stands; the Gate hands the standing rows of the kinds the keys name and signs each. Such an act is no part of the rooting's batch: it is put to its key's supplied check as a first act (no key at a row names a supplied rule today). Until the Gate signs them, a value at a row stays a row of the rooting machine alone.
CW2A-3 | SILENT | medium | `end_values_at_row` ends a value by hand (no root; a `sync: install` key; a key this build does not know) with no supplied check and no entry in the list of changes: the row is gone and the value is in force nowhere. In a rooted vault the clear it gives is a signed act and is checked as every change is: a clear its key's supplied check refuses leaves the value in the fold, and a row made again under the same key reads it.
CW2A-4 | CONTRACT-GAP | medium | `slot_fits` holds the whole rule of "the slot is the act's own" (it was the Gate's, by hand): a row's slot fits an act that names that row and is made at the row's own place (`RowPlace::place`, taken from the row the Gate fetched). The place must be the same, not a place that holds it.
CW2A-5 | SILENT | light | `slot_at_row` refuses in one word, `setting.no_row_there`, a row that is not there, a row of another kind at that key and a row out of the caller's reach, so the refusal tells nothing of a row the caller may not see.
CW2A-7 | ORDER | medium | A place at a row binds the row's kind, table and key, not the making of the row. A write signed on a machine that had not yet seen the row's removal stood at a row that stood at its own parents, so it counts beside the clears of the removal; when a row is made again under the same key, that value is read at it. Not built: binding the row's making into the id of its place, so that a row made again is another place. MENDED by CW2B-1.
CW2A-6 | DOCS-DIFFER | light | The read at a row walks a person's own value at the row first, then the row's, then the wider places (`CHOICE[G80]` in `read.rs`, held by `the_chain_with_a_row_reads_a_persons_value_at_the_row_then_the_rows_then_the_wider_places`). A text that lists "the row, then the person at the row" reads the other way on a key with no order; on a key with an order both meet and the order does not matter.

Tests added in `tests/row_act.rs` (each proves a promise or a door): `the_stored_bytes_of_a_set_act_and_a_batch_act_are_those_of_before_the_act_at_a_row` (the acts of before keep their bytes and their reading; bytes of one kind are never read as the other's), `a_signed_write_at_a_row_names_the_row_in_clear_and_counts_only_at_a_row_the_signer_reached` (both arrival orders give one value; a forged row is refused; a row outside the signer's reach counts for nothing), `a_slot_at_a_row_takes_a_row_within_reach_and_an_act_made_at_the_rows_own_place` (the reach, the kind, the fit of each place, the source of the read), `the_values_at_a_removed_row_are_ended_with_it_and_nothing_else_is` (by hand and as signed clears; a row made again starts with no value), `the_rooting_signs_a_value_at_a_row_as_an_act_that_names_the_row` (a value held at a row before the root is in force after it; a removed row's value is signed nowhere).

## The second core wave: the rooting's batch act is put to no supplied check (fixed form `id | kind | weight | one line`)

CW2R-1 | CROSS-NOTION | heavy | The ONE batch act of a vault's rooting is put to no supplied check: it signs the rows the vault held before it had a root, each checked against its row when it was written (`check_change`), so each counts at the value it stands at. A write goes unchecked only when all of these hold: the Gate proved the act (`SettingHanded::rootings_batch`), its kind is `setting.batch`, and it is the first act on its place (it names none as seen, and no act of the slot is among its ancestors). `SlotAct::rooting` keeps the verdict; `Slot::counted` reads it. Every other act is put to the check as before. For the owning notion's check: a first act handed `before: []` is never the rooting's, so it may be held to one step from the declared default.
CW2R-2 | CONTRACT-GAP | heavy | The fold cannot prove the rooting's batch act from what it is handed: any signer may write the kind `setting.batch` with `seen: []`, and the fold holds neither the vault's first act nor the key that signed it. So the fact is one value the Gate hands. The Gate's fold hands `false` today (`TRIAL[cw2-s1-setting-4]` at its call), the stricter side: no act goes unchecked, and the rooting's batch act is still put to the check with no value before (CW2S-6 stands until the Gate fills the value). A strict first-act check and the Gate's proof land together, or a vault rooted at a value past the first step reads its declared default.
CW2R-3 | ORDER | medium | The fold keeps no count of rootings: "one rooting per vault" is Vault's and the Gate's proof. Two acts handed as proved, written beside each other at differing values, both go unchecked and read as a conflict (at the vault, the key's strictest). What the Gate must prove is in the doc line of `SettingHanded::rootings_batch`; a batch act that only looks like the rooting's (its bytes) is checked.
CW2R-4 | SILENT | light | `SlotAct::rooting` is kept as the signer is (a key that names a rule, a risky key, a key the folding build does not know) and left out of the bytes when false: a part folded before this change, and every act but the rooting's, keeps its bytes. A part folded while the Gate handed `false` holds the rooting's act unmarked; it reads as checked until the log is folded again.

Tests added (each proves a promise or a door), in `tests/rooting_batch.rs`: `the_rootings_batch_act_counts_at_a_value_the_check_refuses_as_a_first_act` (the promise, and the stricter side when it is not proved), `a_second_act_that_claims_to_be_the_rootings_does_not_go_unchecked` (the door: by its bytes beside the rooting's in both orders; handed as proved after the rooting's; handed as proved as one set), `an_ordinary_first_act_the_check_refuses_does_not_count_in_both_orders_of_arrival` (the promise the owning notion's check leans on), `two_acts_handed_as_the_rootings_beside_each_other_read_in_conflict_at_the_strictest` (the door behind the Gate's proof, CW2R-3).

## The second core wave: the last mend, after the second reading of the mend (fixed form `id | kind | weight | one line`)

CW2L-1 | ORDER | medium | THE LIMIT of CW2M-2, kept as built: an Owner's act that the key's check refuses still overrules a differing act under a Grant written beside it. Neither counts, and the value in force falls back to the last value both descend from, which was in force before (7 by the Owner; 9 under a Grant; the Owner's refused clear beside it: the read is 7, settled, in every order). It needs the Owner's own signature. A rule that first asked whether the Owner's act counts is circular: with G under a Grant then O2 by the Owner, A under a Grant then O by the Owner, G beside O and A beside O2, the verdict of G waits for O's, O's for A's, A's for O2's, O2's for G's. Test `an_owners_act_the_check_refuses_still_overrules_an_act_under_a_grant_beside_it`.
CW2L-2 | FAULT | medium | `recount` skipped a write at a row whole, so a write the fold counted in full kept counting after its proof ended. For a place at a row a recount now never raises and always lowers: a proposal stays one, else the lower of the fold's count and what the proofs now give (`CountsFor::lower`). `recount` still does not ask the key's mark for the other places (before this wave; no caller outside the crate's tests).
CW2L-3 | SILENT | light | The ancestry the Gate proved beside the acts an act named (`also_saw`) is kept for a key that names a supplied rule, and for a key the folding build does not know (it may name one: a build that learns the key later holds the bytes of a build that knew it), and read only by the judgement of a key that names a rule. A read walks the acts each act named alone, so a key with no rule reads on every build as before this wave, whatever its part keeps.
CW2L-4 | SILENT | light | `values_at_row(view, kind, row key)` is one scan of the stored values by the id of the row's place and takes no table of keys: a value under a key that left the table is named too. It scans every stored value of Setting; the Gate calls it in the commit that removes a row.
CW2L-5 | SILENT | light | `fold_act`, the older entry, and `SettingAct` left the crate's public face: `SettingFold` is the one entry of the fold. The tests of the slot's life inside the crate keep the fold with nothing handed but the proofs as a helper of their own (`tests.rs`, `fold`). Where earlier sections of these notes name `fold_act`, read `SettingFold`.
CW2L-6 | ORDER | light | THE ORDER THE READ LEANS ON: an act that named every act of its slot it was written after reads the same in every order of arrival. An act written after one it did NOT name reads the same in every order that folds it after that act, which the Gate guarantees (parents first); folded before it, the act keeps no link to it and reads as written beside it. Test `a_checked_slot_reads_the_same_in_every_order_that_folds_an_act_after_the_acts_it_did_not_name` holds both sides.

## The second core wave: the mend after the second reading (fixed form `id | kind | weight | one line`)

CW2M-1 | FAULT | heavy | A write under a Grant that named an older head forked the Owner's later act, and the last common, looser value came back in force past the supplied check. For a key that names a rule, what an act replaces is now worked out from the acts of its slot among its ancestors (`SettingHanded::ancestors`), beside the heads it names: `SlotAct::also_saw` keeps the latest of them it did not name (left out of the bytes when none), and the check is handed what the act was truly written after.
CW2M-2 | ORDER | heavy | On a key with no meet an act under a Grant never forks an Owner's act (`Slot::overruled`): where the two wrote different values and neither was written after the other, the Owner's act counts and the other is held and read as if it were not there. The verdict takes who signed, which was written after which and whether the values differ, nothing else, so it is the same in every order of arrival; it does not ask whether the Owner's act itself passes the check (that question is circular). Two acts of the Owner's, or two under Grants, on one head stay a conflict (the encryption switch's design, part 8, condition 1). A key with a meet has no fork: nothing is overruled, its heads meet.
CW2M-3 | ORDER | light | An arriving act that changes whether an act already held counts is a `SlotMove::Recount`; the life table has the row from the empty slot (a slot whose every act is refused reads as empty). A slot none of whose acts counts after an arrival is at its start, which is no state of step 3's table: no move is checked.
CW2M-4 | CROSS-NOTION | heavy | The fold reads no row of a pack: `SettingHanded::rows` hands, for each place at a row an act writes, the kind of the row the Gate proved to stand within the signer's reach at the act's parents. A write at a row not named there, or of a kind its key did not declare, is a proposal; so is every write at a row through `fold_act`, and `recount` leaves a write at a row as the fold counted it. The Gate hands none yet: no write at a row counts in a rooted vault until the join.
CW2M-5 | TYPE-GAP | medium | The place at a row is a one-way id (`row_place_id`: kind, table, row key). A signed write names the id alone, so the fold cannot find the row from the act; the join needs an act that names the row in clear (a new act kind: `SlotWrite` is positional and cannot grow).
CW2M-6 | TABLE-GAP | medium | A key ordered and never merged is declared at the vault alone (`KeyDeclRules::check`): below the vault the narrowest value would decide and could be looser than the vault's by the supplied order, with the taint line reading the vault alone. Open in the design: how such a key combines along the chain.
CW2M-7 | CONTRACT-GAP | medium | A supplied rule is found by its owner and its name: `KeyTable::build_with` takes `(owner, name, rule)` and refuses a key whose owner did not supply the rule it names, so a pack's key cannot name a notion's rule.
CW2M-8 | SILENT | light | `fold_act`, the older entry (`TRIAL[setting-1]`), is handed no ancestry, no signer and no row: it trusts the named `seen`, tells a check "under a Grant" and counts no write at a row. `recount` counts by the proofs alone and does not ask the key's mark (before this wave). The fold's ancestry leans on parents being folded first, as the mark's fold does: folded alone in another order, an act that arrives before an ancestor it did not name keeps no link to it, and one that arrives before the acts it named may keep one more link to an older act (the same read, other bytes; test `a_checked_slot_reads_the_same_in_every_order_of_arrival`).
CW2M-9 | SILENT | light | "A read as a value" (a row that cannot be read as the key's strictest, no row as none) is `SlotRead::as_value`, written once; the direction of a change has one name, `direction_under`.

Tests added in the mend: `an_act_under_a_grant_never_forks_the_owners_act_nor_brings_an_older_value_back`, `an_act_that_arrives_after_the_acts_that_saw_it_is_held_and_they_count_as_in_the_other_order`, `a_key_ordered_and_never_merged_is_declared_at_the_vault_alone`, `a_checked_slot_reads_the_same_in_every_order_of_arrival` (in `tests/supplied_rule.rs`).

## The second core wave: the encryption switch's seams 1 and 2, and need G80 (fixed form `id | kind | weight | one line`)

CW2S-1 | CONTRACT-GAP | heavy | Seam 2 of the encryption switch (its design, part 8): a key may name a rule its owning notion supplies (`KeyDecl::supplied_rule`, `core_decls::setting::SuppliedRule`: two function pointers). The table of keys holds the rule per key (`KeyTable::build_with`, `KeyTable::supplied`); a key that names a rule the table was not handed is refused when the table is put together, so no fold and no write meets a named check it cannot run.
CW2S-2 | ORDER | heavy | The supplied check is run at every READ of a slot (`Slot::counted`), from the acts held and what each counts for, never once when an act arrives: what a seen act gives depends on what it counts for, and that differs between machines until their proofs arrive. A refused act stays held (a replay is a no-op, a later act may name it in `seen`) and is read as if it were not there: an act that saw it saw what it saw, and of the acts seen only the latest are replaced. The check is handed the values with no accepted default in them (the default is a row, not an input every machine shares): a place with no value of its own gives none.
CW2S-3 | CONTRACT-GAP | medium | The check's `before` is a list: none, one, or the differing heads an act saw. With one value the check could not tell the act that ends a conflict from an ordinary change (condition 1 of part 8: "one higher than the higher of them").
CW2S-4 | CONTRACT-GAP | medium | Seam 1: `CompareRule::OrderedNeverMerged` has no meet, so the fold and the read treat it as a key with no order (two differing heads are `SlotStanding::Conflict`, the last value both descend from stays in force). Its order is the supplied `no_wider`: `direction_under` gives a change its direction (`classify_change`, `value_change`: the list of changes says tightens or loosens, never "changed"), and `relaxation` places the key on the taint line by its value. `classify_move`, `classify_default_change` and `relaxation` take the supplied rule as one more argument.
CW2S-5 | CROSS-NOTION | medium | Before a write: `set_as` / `clear_as` take the folded state of a rooted vault. With none (no root, a key of one machine) they run the check against the row (`check_change`), where a row in conflict stands as the key's strictest, as a row that cannot be read does; with it they ask `SettingPart::check_next`, which hands the check exactly what the fold of that act will. `set` / `clear` know neither signer nor fold and take the stricter reading of both: under a Grant, against the row. A row of a vault with no root is put to no check again when the rows are folded (`from_rows`): it was checked when it was written.
CW2S-6 | CROSS-NOTION | medium | The rooting's batch act is the first act on each place, so its check is handed no value before: the owning notion's check must let the Owner's first act count at the value the row stood at, or the rooting drops the key to its default.
CW2S-7 | SILENT | light | `SlotAct` keeps who signed (`ChangeSigner`) for a key that names a supplied rule, for a key declared risky and for a key the folding build did not know; the field is left out of the bytes otherwise, so the folded part of a normal key that names no rule keeps its bytes. An act folded with no signer is put to no check.
CW2S-8 | SILENT | light | The verdicts of a slot are worked out again at each read: for a slot of n acts that is about n readings of n acts. Only a key that names a supplied rule pays it; a key's policy sees tens of acts in a vault's life. Counted here, not built against (the beacons: fast comes after the move).
CW2S-9 | CONTRACT-GAP | heavy | Need G80, a Setting at a row: `PlaceKind::Row` and `PlaceKind::PersonAtRow`, `KeyDecl::row_kinds`, `SettingPlace::Row(id)` and `SettingPlace::PersonAtRow { row, person }`, all added last. `row_place(kind, row key, the row the Gate fetched)` gives the place only while a row of that kind stands; `RowPlace::slot(decl, person)` refuses a kind the key did not declare and a person where the key takes none. `ReadAt::row` carries it into the one walk.
CW2S-10 | ORDER | medium | The walk, narrowest first: a person's value at the row, the row's, an item's, a machine's, a person's, the projects' by distance, the vault's (`places_along`). On a key with an order every value meets, so the order decides only a key with no order. The design gives none between these places (as `TRIAL[setting-3]`).
CW2S-11 | CROSS-NOTION | medium | A value ends with its row by the read: no standing row of the kind, no place, so nothing is read there. The stored value stays until the commit that removes the row clears it (`values_at_row`, asked by the row's kind and key, before the row goes or after, names the slots under every key that takes a row); a row made again under the same key would otherwise take the old value up. In a rooted vault that clear is a signed act per slot.
CW2S-12 | TYPE-GAP | light | A write straight at `SettingPlace::Row(id)` passes `set` when the key admits a row at all: Setting cannot tell an id made by `row_place` from another. Such a value is read by no read unless the id is the place of a standing row of a kind the key declared, and it is named with its row's values (`values_at_row`), so it ends with the row; the Gate's body makes the place through `row_place` and `RowPlace::slot` and judges the reach of the row first.
CW2S-13 | SILENT | light | The taint line reads a risky key at the vault (`relaxed_risky`). On a key with an order a value at a row only tightens, so no row can relax it; a key with no order that takes values below the vault is on the taint line by its mark alone, as before this wave; a key ordered and never merged is declared at the vault alone (CW2M-6).
CW2S-14 | TABLE-GAP | medium | Card T30 lets only a key with a meet declare an absent value. The encryption switch declares its policy with the absent value as the strictest end, on the order with no meet: `KeyDeclRules::check` now lets a key ordered and never merged hold its absent value at the STRICTEST end alone (a narrower "nothing allowed" masks nothing looser above it; the loosest end stays refused, as B10s5-2 found). The absent value is ranked by the end the key declares and is never handed to the supplied order (`no_wider_under`); the table of keys checks such a key's strictest value against its default by the supplied order.

Tests added (each proves a promise or a door), in `tests/supplied_rule.rs` and `tests/row_place.rs`: `a_change_the_supplied_check_refuses_does_not_count_on_two_folds_in_both_orders`, `an_act_under_a_grant_is_handed_under_a_grant_and_the_owners_is_handed_the_owner`, `a_key_ordered_and_never_merged_keeps_two_differing_heads_a_conflict_until_an_act_that_saw_both`, `the_direction_of_a_change_and_the_taint_line_follow_the_supplied_order`, `a_key_that_names_a_supplied_rule_the_table_was_not_handed_is_refused`, `a_key_ordered_and_never_merged_may_hold_its_absent_value_at_the_strictest_end`, `a_late_proof_of_a_seen_act_brings_two_machines_to_the_same_verdict`, `the_folded_part_of_a_key_with_no_supplied_rule_keeps_its_bytes`; `the_chain_with_a_row_reads_a_persons_value_at_the_row_then_the_rows_then_the_wider_places`, `two_rows_of_one_kind_hold_two_values`, `a_value_put_at_a_row_of_a_kind_the_key_did_not_declare_is_read_by_no_read_and_ends_with_the_row`, `a_value_at_a_row_ends_with_its_row`, `a_risky_key_at_a_row_is_changed_only_by_the_owner_or_under_a_grant_that_names_it`, `a_place_at_a_row_reads_back_from_a_rows_key_a_signed_write_and_the_folded_part`.

## The core wave, run 5 (brief 10; fixed form `id | kind | weight | one line`)

B10s5-1 | FAULT | heavy | A row whose value is set and whose standing says it cannot be read was unreadable for the ordered read only: the fold of a vault with no root (`SettingPart::from_rows`) imported its bytes as usable (the Gate's role table could then be a raw table where the empty map belongs), and the rooting's batch act (`rooting_payload`) signed its raw value (a cap that reads zero became a settled loose cap). Every reader of a stored row now goes through one check, `row::stored_value`: the fold imports such a row as unreadable, the rooting signs the key's strictest. Tests `with_no_root_a_row_flagged_unreadable_folds_as_unreadable`, `the_rooting_signs_a_row_flagged_unreadable_as_the_strictest` (both failed before).
B10s5-2 | FAULT | medium | A key with no order could declare an absent value: `direction_under` ranks it but the read of such a key takes no meet, so a lower "no cap" could mask a cap above it. `KeyDeclRules::check` refuses an absent value on a key with no order.
B10s5-3 | FAULT | medium | A key could declare its strictest as the absent value at the loosest end: a lost default or an unreadable row then read as "no cap". `KeyDeclRules::check` refuses it. Test `an_absent_value_needs_an_order_and_is_never_a_loosest_strictest` (beside `key.rs`).
B10s5-4 | SILENT | light | `direction` and `direction_under` share one mapping from the two "no wider" answers (`direction_from`), so the two entry points cannot drift.
B10s5-5 | CROSS-NOTION | heavy | What the Gate hands Setting's fold must be read at the act's parents, not now: whether the signer is an Owner, the Owner's Grants that name a key, whether the power to set is live, and the moment a Grant's lifetime is judged at; the ancestry already is. The table of keys and the view the projection writes against are now. The full list of the Gate's calls is in the section below.

### What the Gate calls in Setting, and which values are "now" or "at the act's parents"
A call that judges a new act (a body, the judge, the tick) reads now: a new act's parents are the heads it sees, so now and its parents agree. The fold judges an act that was signed earlier, so every fact that decides what it counts for is at the act's parents.
- Before `set` and `clear`: `classify_change(view, keys, &Actor, &Kin, key, place, Option<&Value>) -> Result<MoveClass, Refusal>`, then `set(view, keys, key, place, Value)` / `clear(view, keys, key, place) -> Result<Batch, Refusal>`, then `may_change(key, SetBy, &Caller { is_owner, owner_grants }) -> Result<MayChange, Refusal>` with the mark from `mark_in_force(view, keys, key)` (no root) or `SettingPart::mark(key)` (rooted). All now.
- The move of the mark: `move_mark(view, keys, key, SetBy, &Caller) -> Result<Batch, Refusal>` (no root: the row and the entry in the list); rooted, the signed act `ACT_MOVE_MARK` with `MarkMove { key, to }`. Now.
- The fold's one call: `SettingFold.fold_act(&mut SettingPart, &ActParts, &SettingHanded { keys, proofs, signer_is_owner, owner_grants, ancestors, rows })`. `keys` is now (the build's table). At the act's parents: `signer_is_owner` (an Owner among the act's ancestors), `owner_grants` (the Owner's Grants that name the key, as the act knew the Grants, judged at the act's own moment), `proofs.power_live` (the power to set held at the act's parents, at the act's own moment), `ancestors` (the act's ancestry), `rows` (for each place at a row the act writes, the kind of the row that stood there within the signer's reach). Then `projection(view, &SettingPart, keys) -> Batch` against the view now.
- The list of changes: `record_change(view, keys, Batch, key, ChangeOf, under: Option<Id>) -> Result<Batch, Refusal>` with `value_change(view, keys, key, place, Option<&Value>) -> Result<ChangeOf, Refusal>` or `ChangeOf::Mark { from, to }`. Now.
- The taint read: `relaxed_risky(view, keys) -> Vec<RelaxedRisky>`. Now.
- The rooting's moves of the marks and its batch: `rooting_mark_moves(view, keys) -> Vec<MarkMove>`, then `rooting_payload(view, keys) -> SettingActPayload`. Now (the rooting is the vault's first act).
- The accepted default (whether it fits its key): `read_default(view, &KeyDecl) -> DefaultRead`. Now.
- A value fitted from runs: `fitted_value(view, keys, key, place, &ReadAt) -> Result<InForce, Refusal>`; `record_fit(view, keys, SlotId, Value, runs) -> Result<Batch, Refusal>`. Now.
- The undo-send window: `value_in_force(view, keys, &KEY_UNDO_SEND_WINDOW_MS, &ReadAt { person, .. }) -> Result<InForce, Refusal>`; its key `undo_send_window_key() -> KeyDecl`. Now.
- A family's item: `value_in_force(view, keys, key, &ReadAt { item: Some(id), .. })`. Now.
- Keys bound by a rule across keys: `values_under_rules(view, keys, &ReadAt, &[RuleAcrossKeys]) -> Result<(BTreeMap<Name, InForce>, Vec<Name>), Refusal>`. Now.

### The old-fix properties of brief 10 (SG1 to SG18): held by
| id | held by |
|---|---|
| SG1 | Fell away as a test here: Setting has one read, `value_in_force`, and every value it gives comes through it; a consumer's private copy is outside this crate. |
| SG2 | `sg_2_a_missing_row_below_the_vault_is_no_bound_of_its_own`, `a_person_and_a_machine_row_narrow_too`, `a_family_key_holds_one_value_per_item_and_each_items_row_meets_the_vaults` |
| SG3 | `sg3_sg13_the_vaults_row_replaces_the_default_and_rows_below_only_tighten`, `sg_2_a_missing_row_reads_as_the_accepted_default_at_the_vault` |
| SG4 | `sg_2_a_row_that_cannot_be_read_counts_as_the_strictest_never_as_no_limit`, `sg_2_a_lost_default_reads_as_the_strictest`, `a_flagged_row_is_not_hidden_by_a_healthy_row_elsewhere_in_the_chain`, `with_no_root_a_row_flagged_unreadable_folds_as_unreadable`, `the_rooting_signs_a_row_flagged_unreadable_as_the_strictest`, `an_absent_value_needs_an_order_and_is_never_a_loosest_strictest` |
| SG5 | `sg_3_an_act_is_judged_on_the_settings_as_read_at_one_moment` |
| SG6 | `sg_1_two_machines_read_the_same_value_whatever_order_the_acts_arrived`, `a_write_is_judged_against_the_mark_at_its_own_parents_whatever_the_order_of_the_fold` |
| SG7 | `sg_3_an_act_is_judged_on_the_settings_as_read_at_one_moment` (a change judged on one moment is refused when its row moved) |
| SG8 | `a_change_and_a_move_of_a_mark_each_leave_one_entry_in_the_list_of_changes`, `sg_4_no_code_of_a_pack_runs_inside_the_write_the_hook_is_data` |
| SG9 | `a_proposal_changes_nothing_until_its_proof_arrives`, `a_packs_proposed_default_waits_for_the_owner_or_a_pack_trust_grant_for_its_class_and_sets_no_vault_value` |
| SG10 | `a_change_and_a_move_of_a_mark_each_leave_one_entry_in_the_list_of_changes` (the entry names from, to, direction and the Grant), `sg_2_a_row_that_cannot_be_read_counts_as_the_strictest_never_as_no_limit` (the read names its `Source`) |
| SG11 | Fell away as a test here: the refusal is the Gate's (its judge reads every key bound to the act); Setting's part, a crossing that refuses, is `sg14_an_advisory_key_reports_a_crossing_and_refuses_nothing`. |
| SG12 | `sg12_a_set_is_refused_for_a_repeated_entry_never_for_its_length` |
| SG13 | `sg13_sg17_a_meet_only_tightens_and_the_same_input_again_changes_nothing`, `every_meet_is_lawful`, `a_fitted_value_is_kept_per_slot_and_never_widens_the_value_in_force` |
| SG14 | `sg14_an_advisory_key_reports_a_crossing_and_refuses_nothing` |
| SG15 | Fell away as a test here (H4): the read door is the Gate's; Setting reads only its own tables at the place it is handed. |
| SG16 | `a_packs_proposed_default_waits_for_the_owner_or_a_pack_trust_grant_for_its_class_and_sets_no_vault_value`, `an_agent_on_its_own_row_makes_a_safe_move_and_elsewhere_proposes` |
| SG17 | `sg13_sg17_a_meet_only_tightens_and_the_same_input_again_changes_nothing`, `a_replayed_act_changes_nothing`, `the_owner_alone_moves_the_mark_both_ways_and_each_move_is_one_row_in_the_list_of_changes` |
| SG18 | `a_risky_key_is_changed_by_the_owner_or_under_a_standing_grant_of_the_owners_that_names_it`, `a_write_is_judged_against_the_mark_at_its_own_parents_whatever_the_order_of_the_fold`; the typed verb itself is the Gate's. |

## The core wave, run 4 (brief 10; fixed form `id | kind | weight | one line`)

B10s4-1 | FAULT | heavy | Two writes of a key with no order at the vault that both replaced a clear lost their conflict row: the heads' last common value was "nothing", so the read gave no row and fell to the default. `agreed` now reads a common "nothing" as it reads no common value: at the vault the key's strictest, standing `Conflict`. A conflict is kept whatever its heads last agreed on.
B10s4-2 | FAULT | medium | The ordered read (`resolve`) took the standing of the deciding row only, so a row in conflict, or a stored value whose standing says it cannot be read, was hidden by a healthy row elsewhere in the chain. The read's standing is now the worst of the rows that take part (`SlotStanding::worse`): every row for a key with an order, the deciding rank for a key with none; a stored value marked unreadable reads as unreadable (`read_slot`), so the key's strictest is in force.
B10s4-3 | CONTRACT-GAP | medium | Card T30, "absent": `Value::Absent` and `KeyDecl.absent: Option<AbsentEnd>` (core-decls, the seam handed by name; added last, no older byte moves). The absent value stands at the end of the order its key declares (`meet_of`, `no_wider_of`, `direction_of`; every read, fold, rule and change of a key goes through them); a key that declares none refuses it (`value_fits`). Line's "no cap" is a key whose absent end is `Loosest`.
B10s4-4 | CONTRACT-GAP | light | `read_default` is public: the Gate's role table can read the accepted default through it in place of its own `value_fits` check (`TRIAL[join-setting-default]` in core-gate-read).
B10s4-5 | FAULT | medium | A repair across keys that moved nothing more returned as if every rule held; two sources whose strictest is "on" stayed both on. The rules are now checked again at the end, and a rule its keys' strictest values still break refuses the read, naming the rule (`setting.declaration_invalid`).
B10s4-6 | CONTRACT-GAP | light | The Gate hands an act's ancestry to `SettingFold` as a value, `SettingHanded.ancestors: &BTreeSet<Id>` (at least every held move of a mark among the act's ancestors), not a callback; `SettingPart::mark_among` takes the set.
B10s4-7 | OPEN | medium | A slot BELOW the vault (a person's, a machine's) whose heads conflict and share no earlier value, or share only a clear, reads the empty slot: no row of its own, so the read walks on to the value above, the one both heads replaced. The design names no reading for this case (draft.md, chapter "Every notion's states", Setting: "Settled, pending, held, conflict ... Unreadable reads as the strictest"; ARCH-0086 1.6 names the last common value only), so what is built stays; the question for the design: does such a conflict read the key's strictest at its own place, as the vault's does, or the value above?

## The core wave, run 3 (brief 10; fixed form `id | kind | weight | one line`)

B10s3-1 | FAULT | heavy | A conflict in a slot whose heads share no earlier value read as the empty slot, so the projection wrote no row and the read fell to the default (a cap switched on twice read as no cap). `agreed` now gives the key's strictest at the vault's slot: the row stays, its standing reads `Conflict`. Below the vault such a conflict still gives the empty slot, so the read walks on to the value above, which both heads replaced (Machine's test `machine_14_*` holds that).
B10s3-2 | CONTRACT-GAP | medium | A risky key with no order stands relaxed only by its mark: `relaxation` reads no value of such a key as looser. A change of its value is `Direction::Changed` in the list of changes (`value_change`); the Gate judges `Changed` as it judges `CannotCompare` (`is_loose`).
B10s3-3 | CONTRACT-GAP | medium | Card T30: a rule across keys is core-decls' form (`AcrossKeys`, `RuleAcrossKeys`; the keys it reads are data); its repair is a rule here (`AcrossKeysRules`). `values_under_rules` judges the rules again against the repaired values until none moves a value (A <= B <= C with 8, 10, 5 reads 5, 5, 5); past a bound every key of a broken rule reads its strictest.
B10s3-4 | CROSS-NOTION | heavy | Card T2 (a Setting is never an end): a write is judged against each key's mark among the act's own ancestors (`SettingPart::mark_among`), never against a move of the mark made at the same moment elsewhere, so the order of the fold changes nothing. The Gate hands the ancestry as `SettingHanded.ancestor`. A move of a mark saw the held moves of its key among its ancestors; `MarkMove` no longer carries a `seen` list of its own (no act of that kind was ever wired).
B10s3-5 | CONTRACT-GAP | light | Who accepts a pack's default is judged from the mark as a value (`may_accept_default`); the acceptance's batch expects the mark's row it was judged on.
B10s3-6 | CONTRACT-GAP | light | `purposes()` lists the purposes of the ids Setting fingerprints (`setting.change`, `setting.vault_place`), for the Gate's list.
B10s3-7 | TYPE-GAP | medium | Card T30, "absent" (no cap): not built. It needs a value or a declared end that `Value` and `KeyDecl` (core-decls) do not have; the old code declared which end an absent part stands at (`AbsentEnd::{Loosest, Strictest}` in `crates/oneiron-setting-contract/src/order.rs`).

## The core wave, run 2 (brief 10; fixed form `id | kind | weight | one line`)

B10s2-1 | CONTRACT-GAP | medium | Card T28, the family of keys: `PlaceKind::Item` (core-decls), `SettingPlace::Item(Id)` and `ReadAt.item`; an item's row sits at `Location::Vault` and meets the vault's row as a machine's does; on the walk an item is narrowest (TRIAL[setting-3], re-argued).
B10s2-2 | CONTRACT-GAP | heavy | The Owner's move of a mark in a rooted vault is a signed act, `setting.move_mark` with `MarkMove { key, to }` (run 3: the moves it saw are its ancestry, B10s3-4); Setting's one fold rule `SettingFold` implements `core_rows::act::FoldRule` over `ActParts` for every kind of `ACT_KINDS`; two Owners' moves that did not see each other read risky. The mark's row is a view of the fold (stays on one machine). TRIAL[setting-10] retired.
B10s2-3 | CONTRACT-GAP | medium | `relaxed_risky` (the read, in `read.rs`) is a read over `relaxation(decl, mark, value)`, a classification from values alone.
B10s2-4 | CROSS-NOTION | medium | `may_change` names the first Grant by id among those that name the key, whatever order they are handed in (old FIX 8268).
B10s2-5 | CONTRACT-GAP | medium | The list of changes (draft.md chapter 2, item 4): `ChangeRow { key, of: ChangeOf, under }` in `setting.change`; who and when are the commit's stamp; `record_change` adds it to the change's own batch, keyed by what it changes, from which row and to what. `move_mark` writes its own; the Gate adds it to a `set` or `clear`.
B10s2-6 | CONTRACT-GAP | medium | A pack's proposed default (`setting.proposed`) waits until the Owner, or a pack-trust Grant with `setting.default.normal` or `setting.default.risky` for the key's mark in force, accepts it; accepting writes the accepted default alone, never the vault's own row; a default that moved since the proposal refuses it. The old pack door, layer read and loosen-every-default door are not brought (DROP).
B10s2-7 | CONTRACT-GAP | light | A value fitted from runs (`setting.fit`, a cache that stays on one machine) is kept per slot, keyed as the slot's value row, so a project's fit is its own; a fit with no runs is no fit; it never widens the value in force.
B10s2-8 | TYPE-GAP | medium | Card T30: "class" is the mark; "a key's power" is the mark read key by key in Setting's fold (`SettingFold`: a risky key counts in full for the Owner or under his Grant that names it, a proposal for anyone else); "a rule across keys" is built against a local form (`AcrossKeys`, a local stand-in (in core-decls since run 3, B10s3-3)): a broken combination reads as its repair, the strictest; "absent" (no cap) has no form, since `Value` is a seam (asked of the lead).
B10s2-9 | CONTRACT-GAP | light | SG14: `crossing(decl, bound, observed)`: a key whose default refuses no work, or names no carrier, is advisory: its crossing is reported and refuses nothing.
B10s2-10 | SILENT | light | Meter places (named, not built): `value_in_force` (reads per act, rows walked); `relaxed_risky` (keys scanned per taint line); `SettingFold::fold_act` (acts folded per slot and per mark); `record_change` (entries per commit); `fitted_value` (fits used against the value in force).

## The core wave, run 1 (brief 10; fixed form `id | kind | weight | one line`)

B10-1 | CONTRACT-GAP | heavy | The ONE mark of a key, risky or normal, is `KeyDecl.set_by` (`SetBy`, core-decls; the catalogue's `set_by` class): left out of the bytes when normal, so older declarations keep their bytes and pins.
B10-2 | CROSS-NOTION | heavy | Who may change a key: `may_change(key, mark, &Caller)`, values in (is the caller the Owner; the standing Grants of the Owner's that name keys, fetched by the Gate), a verdict out (`Ordinary`, `Owner`, `UnderOwnerGrant`), else `setting.risky_needs_owner` naming the key.
B10-3 | CONTRACT-GAP | heavy | The Owner moves the mark, both ways, with `move_mark`: one row of `setting.mark` (an entry in the list of changes); a move to the mark in force writes nothing (SG17); an unreadable mark row reads risky (SG-2).
B10-4 | CONTRACT-GAP | heavy | `relaxed_risky` lists every key declared risky whose mark is now normal or whose value in force at the vault is looser than its declared default (or cannot be compared with it): the taint line reads it; a normal key's change is only its row.
B10-5 | SILENT | medium | `may_change` does not look at the direction: the ruling says a risky key is "changed only by" the Owner or under his Grant, so a tightening by anyone else is refused too.
B10-6 | TYPE-GAP | medium | `TRIAL[setting-10]`: the mark row travels as a row, like the accepted defaults (`TRIAL[setting-9]`); in a rooted vault the Owner's move should be his signed act, folded as a `sync: vault` key's. Not built.
B10-7 | CONTRACT-GAP | medium | Card T28, one value per line: the family of keys is a place kind, as "one value per machine" already is (`PlaceKind::Machine`); a line needs `PlaceKind::Item` and `SettingPlace::Item(Id)` with `ReadAt.item`, its row meeting the vault's. A seam (core-decls), asked of the lead; not built.
B10-8 | CONTRACT-GAP | medium | Card T5: `SettingPlace::location` gives `Location::Vault` for the vault's, a person's and a machine's row; `store_place` still hands the Store a stand-in world because a `Draft` takes a `Place` (`TRIAL[setting-2]`, asked of the lead).
B10-9 | CONTRACT-GAP | light | Card T30, "a key's class": answered by the mark. "A rule across keys", "absent" and "a key's power" stay open.
B10-10 | CONTRACT-GAP | light | Undo send (draft.md `PQ6`): `undo_send_window_key()`, `gate.undo_send_window_ms`, a longer window is stricter, 0 (off) is both the default and the strictest (`CHOICE[PQ6]`). The Gate's key table adds it.
B10-11 | FAULT | light | SG12: a set value (`SubsetIsStricter`, `SupersetIsStricter`, each entry of `SubsetPerEntryIsStricter`) holding an entry twice did not fit-check; it now reads `setting.wrong_type`, and no length is refused.
B10-12 | DOCS-DIFFER | light | The test `a_declaration_is_data_that_a_pack_holds` round-trips a `KeyDecl` in the stored form v1 (`core_rows::form`), not positional postcard, which cannot leave the mark out.
B10-13 | SILENT | light | COPY of `crates/oneiron-setting-contract/src/order.rs` not brought: `compare.rs` already is the one place of "the stricter of two" (a14), written over `Value`; a second copy would be two places. SG13, SG12 and SG17 are held by property tests in `tests.rs`.
B10-14 | SILENT | light | Meter places (named, not built): `value_in_force` (reads per act, rows walked), `relaxed_risky` (keys scanned per taint line), `fold_act` (acts folded per slot).

## Built

- **The declaration of a key** (`key.rs`, handle D3): `KeyDecl` with name, `ValueType`, default, the declared strictest
  value, the places (`PlaceKind`: vault, project, person, machine), the `CompareRule`, `Restore` (live, content), `Sync`
  (vault, install), the ONE hook as data (`ChangeHook`: the jobs armed again and the kinds of wait cleared, names only), and
  `RefusesWork { bound: cap|count|expiry, carrier }`. It is serde data, so Pack can hold it. `KeyTable::build` puts the
  table together through a `RegisterBuilder` and refuses: a key declared twice (`setting.declared_twice`, both owners
  named); a default that refuses work and names no carrier, or a carrier with empty text (`setting.default_without_carrier`);
  a declaration that does not hold together (`setting.declaration_invalid`: no place, a rule that does not take the type, a
  default or strictest value of another type or shape, a strictest value wider than the default).
- **The compare rules** (`compare.rs`): a closed list of eight: smaller, larger, false, true, subset, superset is stricter,
  subset entry by entry (for a Map of Lists), and not comparable. `meet`, `no_wider`, `direction` (tightens, loosens, same,
  cannot compare; "cannot tell" counts as loose). The meets are tested for the three laws.
- **The rows** (`row.rs`): `setting.value` (a value of a key at a place: `ValueRow`), `setting.default` (the default the
  vault accepted, one row per key) and `setting.accepted` (the one list of keys whose default was accepted, which tells a
  key new in a build from a lost default). Moves that answer with a `Batch`: `set`, `clear`, `accept_default`,
  `first_commit` (one row per declared key with its default, every row expected absent), `keys_new_in_build` (the defaults
  of keys new in this build; a lost default is never written again; a lost list writes nothing). Every write expects its row
  as the view saw it, so a change judged on an old moment is refused (`store.stale`). `slot_of_row_key` reads the slot
  back from a feed entry's key: a change reaches a pack as a feed entry, nothing more is built for it.
- **Kinds** (`kinds()`): two kinds of value row in one table, one per restore class, both staying on one machine (a view of
  the fold in a rooted vault; the one machine with no root; a machine's own choice for `sync: install`); the default and
  the accepted list travel. A kind has one restore class and one travel class, while the design declares them per key: so
  the restore class picks the kind, and the sync class decides whether a key is ever a signed act.
- **The value in force** (`read.rs`, `value_in_force`): one view, one `ReadAt` (the `ParentChain` handed in, the person,
  the machine). A key with a meet: the start is the vault's row else the accepted default, and every row below meets it
  along every parent line (two parents tested, and the order the Gate lists them in changes nothing). A key with no order:
  the narrowest row decides, else the vault's row, else the default. A missing row below the vault is no bound; at the vault
  it reads the accepted default; a lost or unreadable default reads the strictest; an unreadable row counts as the
  strictest (SG-2). The answer names its `Source` and the deciding row's standing.
- **The classification for the Gate** (`change.rs`): `classify_move`/`classify_change` (the row it leaves against the row
  it replaces, ARCH-0086 1.5's table: adding a row below the vault tightens, clearing one loosens even when it did not
  bind, the vault's row compares against the accepted default it stands in for, a key with no order has no safe move),
  `classify_default`/`classify_default_change` (a pack's changed default), and `relation` (own, child, own layer, other)
  from an `Actor` and `Kin` handed in. The Gate judges who may make which.
- **The signed slot** (`slot.rs`): `SLOT_LIFE` (step 3's table 1.7), `ACT_KINDS` (`setting.set`, `setting.batch`),
  `SettingActPayload` of `SlotWrite`s (slot in clear, value as its own bytes, the heads the act saw), `SettingPart` (every
  act on every slot, by id; the heads are the acts no other act saw), `fold_act`, `recount`, `counts_for` (ARCH-0086 1.6's
  table "What the act then counts for", from `ActProofs` handed in), `SettingPart::from_rows` (no root: the rows of this
  one machine are the state), `rooting_payload` (the one batch act the rooting install signs), and `projection` (the rows
  as the fold gives them). The read of a slot follows ARCH-0086 1.6 "The read of one slot": full gives its value, a safe
  move or a held head the stricter of its value and what it replaced, a proposal what it replaced; heads meet on a key with
  an order; on a key with no order differing heads conflict and the last value all of them descend from stays.
- **Invariants**: `INVARIANTS` holds SG-1 to SG-4; tests `sg_1_*` (two, with all six arrival orders), `sg_2_*` (five),
  `sg_3_*`, `sg_4_*`. 40 tests pass.

## Not built as designed

- **TRIAL[setting-1]** `fold_act` takes `SettingAct { id, kind, payload }`, not `&core_vault::SignedAct`. ARCHITECTURE.md
  gives the signature with a `SignedAct`; Setting's manifest (step 2, 4.2: Scope, Store, Register) does not lean on Vault.
  The Gate makes it: `SettingAct { id: act.id().id(), kind: &act.body.kind, payload: &act.body.payload }`.
- **TRIAL[setting-2]** A Setting row's `core_scope::Place` is a stand-in. The Store wants a four-axis Place on every row;
  DESIGN.md 3.8's places are the vault, a project, a person, a machine, and Scope has no axis for three of them. Built: a
  fixed stand-in world for the vault, the project axis for a project, nothing for a person or a machine. Nothing in
  Setting reads it back; the slot is in the row's key.
- **TRIAL[setting-3]** The order of places on the walk. ARCH-0086 1.2 builds "the scope chain ... narrowest first"; nothing
  says whether a person's row is narrower than a project's, or where a machine's sits. It matters only for a key with no
  order (a meet has no order). Built: machine, person, projects by distance, vault.
- **TRIAL[setting-4]** A `ParentChain` holds four-axis Places; Setting reads only the project axis of each ancestor, at its
  smallest distance. An ancestor whose project axis is `Whole` adds nothing.
- **setting-5 (resolved in run 3)** Two parents at the same distance that disagree, on a key with no order, read the
  strictest with `Source::Conflict`, as a conflict in a slot whose heads share no earlier value now reads.
- **TRIAL[setting-6]** A rule for a Map. The brief's closed set (smaller, larger, false, subset, not comparable) has none;
  ARCH-0093 gives `grant.role_scope` the order `each`. Built `SubsetPerEntryIsStricter` for the shape the fixed `Value`
  names (a Map of Lists of powers): entry by entry a subset is stricter, an absent role permits nothing, so a new role is a
  widening. Also added, from ARCH-0086 1.5: true is stricter, superset is stricter. Not built: `chain`, `each` over a
  struct, `custom`.
- **TRIAL[setting-7]** Step 3's table 1.7 names only the moves OUT of each state. The fold also needs the moves INTO them:
  the first act on a slot, an act that did not see every head, and a proof that ends after the act (a revoke or a lapse that
  did not see it lowers what the act counts for, by ARCH-0086 1.6 "Which power"). Added as rows (from Empty by
  `ReplaceSeen`; `ArriveConcurrent` and `Recount` from every state). Three more points of the table: "unreadable" is "not a
  standing of its own" yet has a move out, so it is a state here; a slot whose heads count as safe moves (a subject on its
  own row) fits no state ("settled" needs every head in full), and is read as `Settled`; and when several apply, the
  standing is the first of unreadable, conflict, pending, held, settled. Plainly: the standing is a function of the heads,
  not of a sequence of moves, so the table forbids little (nothing returns to Empty; an act that saw every head never ends
  in Conflict).
- **TRIAL[setting-8]** The rooting batch act signs an unreadable row as the key's strictest value, the value it reads as. The
  design says the rooting "signs one batch act for the rows it holds"; an unreadable row has no value to sign, and leaving
  it out would let the projection delete it, which loosens.
- **TRIAL[setting-9]** The accepted defaults travel as rows. ARCH-0086 1.6 ("Packs across machines") carries the default
  layer as one signed head act per pack, proved by its table's digest. Not built; a joining machine gets the default rows
  by `receive`.

### The four trial points of the brief

- **A rule across several keys has no declared form.** Every key is set, read and folded alone; a batch act is "one act" but
  each row is counted in its own slot. What breaks: (1) a rule such as "one source per calendar system" holds only where the
  pack's body runs its hook before the set. Two machines that each switch on a different source make two acts on two slots;
  each is valid, no slot sees both, and every machine folds both in (C77): the vault holds two sources and only a machine
  with the pack's body notices. (2) A batch over rows of several keys can land in part: in `fold_act` an agent's batch over
  its own row and a vault row lands the first and proposes the second. (3) The projection writes each slot when its own
  heads settle, so a reader can see one key changed and its partner not yet. Nothing in the core can hold the pair back or
  read a broken combination as the strictest. Since runs 2 and 3 it reads one: the rules have a declared form in
  core-decls and `values_under_rules` reads a broken combination as its repair (B10s3-3); the Gate's join reads with it.
- **"Strictest along a chain" with two parents.** Well defined for a key with a meet: the meet is the same in any order and
  grouping, so the value is the meet of every row on every parent line (tested, and the Gate's listing order does not
  matter). Not defined for a key with no order: "the narrowest row decides" has no answer for two parents at one distance
  (built: the strictest, as a slot's conflict with no common value), and at two distances the nearer decides although the farther line is as much a
  parent. ARCH-0086 1.5 itself says "I did not trace how today's chain reads that case".
- **The role table's compare rule.** In the brief's closed set it has none: it would be "not comparable", so every change of
  a role needs a holder and two concurrent acts conflict. The accepted page says `each` (ARCH-0093, the class key table).
  The page's value per role is a scope over six axes; the fixed `Value`'s comment says a list of power names. Built for the
  latter (TRIAL[setting-6]); its strictest is the empty Map: no role holds a power, which is the page's "Bottom: the mint is
  refused".
- **"Unreadable reads as the strictest" on a key with no order.** No rule says which value is strictest, so "the strictest"
  is a value the declaration names by hand, and nothing can check it: for a key with a meet the table checks that it is no
  wider than the default; for a key with no order it checks only its type. A consumer that does not treat that value as a
  refusal fails open. It also binds less: with no meet, an unreadable row counts only when it is the deciding (narrowest)
  row; a wider unreadable row under a readable narrower one changes nothing. A safer form would be an answer "refuse the
  work" instead of a value, which `InForce` cannot carry today.

## Open questions and choices marked

- `CHOICE[C13]` (step 3 #23): a stored choice has no table of states; only a signed slot has a standing.
- `CHOICE[C72]` (step 2 #30): D3 declares only the accepted page's one hook, as data.
- `CHOICE[C77]` (step 3 #12): a signed Setting of a pack's key is counted by the core's rule on every machine.
- No OPEN mark: none of S1-Q1 to S3-Q2 or step 0's points changes what this crate does.

## Invariants not tested here

- **SG-1**, in full: "the same inputs of their own that the page names" (sequence floors, holds, refused Grant rows, the
  build, the clock) reach Setting as `ActProofs` made by the authority fold at the Gate (Grant, People, Machine). Tested
  here: given the same proofs, the part and the read do not depend on the order the acts arrived in. That the same log gives
  the same proofs is the Gate's and Grant's to show.
- **SG-3**, in full: that the Gate judges a whole act on one view. Tested here: a read keeps its view's moment, and a set
  judged on an old moment is refused when its row moved.
- **SG-4**, in full: that the Gate writes the hook's due rows and clears the waits in the commit of the change and runs no
  pack code there. Tested here: the hook is plain data, and `set` answers with Setting's own row only.

## Lifted

- No code was copied. The set meets (intersection and union in sorted, repeat-free form) and the three law tests follow
  `crates/oneiron-setting-contract/src/order.rs` (lines 202-253 and its law tests), written again over `Value`. The walk
  follows ARCH-0086 1.5 "The read" and the slot read 1.6 "The read of one slot"; `decide.rs` was not lifted, because its
  rows are preloaded with pins and fits that this design does not have.

## For the lead

- Setting needs no change in another crate to work. What the Gate must do with it: write `first_commit` on an empty store;
  run `keys_new_in_build` at every later open (on `setting.accepted_list_lost` the vault still opens and nothing is written
  again); apply `KeyDecl::on_change` in the commit of every change of a value in force, including a projection and an
  arriving act; judge every set with `classify_change` before applying `set`/`clear`; in a rooted vault for a `sync: vault`
  key, sign `setting.set` or `setting.batch`, `fold_act`, and apply `projection` in the same commit; with no root, hand
  `SettingPart::from_rows`; at the rooting, sign `rooting_payload` as `setting.batch`. The Gate also checks that each
  write's `seen` names the slot's live acts at the act's parents (the frame's ancestry); Setting trusts the signed `seen`.
- `Value::Absent` (run 4): ARCH-0086 1.5, "An absent optional value is an end of the order, and the key says which" ("no
  cap" is the loosest cap); the key says which with `KeyDecl.absent`.
- Fixed item `Value`, its comment on `grant.role_scope`: the accepted page holds a six-axis scope per role, not a list of
  powers. Grant should declare the key with `CompareRule::SubsetPerEntryIsStricter`, its presets as the default, and
  `Map{}` as the strictest.
- `core_scope::Place` cannot say the vault, a person or a machine (TRIAL[setting-2]); the `ParentChain` is read by its
  project axis only (TRIAL[setting-4]).
- Setting's manifest has no `core-vault` (TRIAL[setting-1]). Vault stands above Setting, so adding it would keep the order;
  step 2's list of leans for Setting leaves it out.
- Schedule: the names in `ChangeHook::jobs_armed_again` are Schedule's job names. Run: `waits_cleared` names Run's kinds of
  wait. Pack: holds `KeyDecl` as data and calls `check_pack_install` at an install while the vault runs.
- No outside crate was added.

## Left to build

From ARCH-0086, not in this task: pins (`mode: Pin`), items (a key that is a family), `born`, `quorum`, `learned`,
`act`/`read_by` (the Grant and Check-in side of a key; `set_by` is built as the mark), a value that travels beside its act (free text, over
4 KiB), the pack's head act with its table digest, the change stream with a direction per change, a move that carries its
settings, the `Seeded` source, the `chain`/`each`/`custom` orders, and the read of a restored copy that has not joined.
A proposal on an empty slot writes no row, so its `Pending` standing is seen in `SettingPart` only, not in a row.

## Size

- Code: 1,909 lines (`src/*.rs` without tests). Tests: 788 lines (`src/tests.rs` and the tests of `compare.rs`).
- Last `nice -n 10 cargo check -p core-setting`: 0.5 s (the first, with every dependency, 9.0 s).
- Last `nice -n 10 cargo test -p core-setting`: 1.1 s (the first 7.2 s); 40 tests.
