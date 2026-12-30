# core-machine: notes of the builder (notion 11, Machine)

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `next_home_unchanged`, `key_record_by_reference`, `named_for`, `takes_write_of`, `this_one_machine`, `check_pairing_give`, `restored_copy_draft`, `home_pick_value`. A line below that names one tells how it was; the code stands in the history at 461504815.

Three numbers now (the second core wave, the key records' second run; `RUNS=1 JOBS=5 tools/crate_seconds.sh core-machine` on the builders' host, other builders on the machine): `cargo check -p core-machine` after a warm one-line edit **0.36 s** (the workspace's 2.21 s) | `cargo test -p core-machine` **1.86 s** (87 tests; they run in 0.9 s) | **6,877** lines of Rust (6,386 before). Where these and the numbers below differ, these hold.

## The core wave of Sat 5 Dec 2026: the join's second run (builder c-switch-join-2; where this section and the sections below differ, this one holds)

- SJ2-M1 | ORDER | heavy | THE INVENTORY'S ANSWER IS A VALUE OF THE LOG: two kinds of signed act, `machine.key_records_named` (a capsule names these records) and `machine.key_records_released` (the capsule ended), signed by a machine of the vault that stands or by an Owner. `MachinePart::live_capsules_seen_by(parents, ancestry)` is what a retirement is judged with: named among the act's ancestors and not released among them, so the answer is the same on every machine and in every order. `live_capsules_now()` is the reader's answer for `KeyRecord::opens`. SJ-M2's "judged at the door" is replaced by this.
- SJ2-M2 | SILENT | medium | A naming is trusted as far as its signer: a machine of the vault can name a record no capsule of its holds and so hold a retirement back until an Owner signs the release. It cannot retire, activate or bind a key. Nothing checks a naming against a capsule's bytes (Machine holds none).
- SJ2-M3 | CROSS-NOTION | heavy | `MachinePart::active_receiving_key`: the key a sender seals to now: the stated key while it is the active generation 1 of both parts, after a rotation the key made of the active record of each part. `receiving_key` and `receiving_key_or_refusal` still answer the stated key alone.
- SJ2-M4 | CROSS-NOTION | heavy | A MACHINE'S PINNED SIGNING KEY (`signing_pin.rs`): `machine.signing_key_pinned`, signed by the machine's own key, carrying its dual signature (Ed25519 + ML-DSA-87) over the vault, the machine and the key. `MachinePart::signing_keys_of` gives the trusted keys a reader judges that machine's receipts by; none while it pinned none, and none when two pins made apart differ. The hash-based key is not pinned: the rule of receipts does not use it. A pin has no successor yet (a machine that must change its key is removed and paired again).

## The core wave of Fri 4 Dec 2026: the key records joined with the Gate (builder c-switch-join-1; where this section and the sections below differ, this one holds)
Three numbers now (`RUNS=1 JOBS=5 tools/crate_seconds.sh core-machine`, on the builders' host, other builders on the machine): `cargo check -p core-machine` after a warm one-line edit **0.45 s** (the workspace's 3.43 s) | `cargo test -p core-machine` **6.25 s** (88 tests) | **6,958** lines of Rust.
- SJ-M1 | CROSS-NOTION | heavy | `MachinePart` implements Secret's `ActiveKeyRecords` (`key_records.rs`): the active record of each algorithm of a recipient's purpose, with its id and public bytes; nothing for a machine that is not in and nothing for a key that travels as a digest. Two kinds of recipient that share an id are answered together, which Secret's seal refuses as no one set. Test `tests_active_set.rs`, with Secret's real seal.
- SJ-M2 | ORDER | heavy | KEYREC2-2 and KEYREC-5 are joined: the Gate's fold hands `Handed::signer_acts_as_owner` for every act, and for a retirement an inventory answer at the act's parents that names no record. The guard "no live capsule names the record" is the door's (`machine.retire_key_record` in `core-gate-bodies`), on the machine that writes the act; this fold's own check of `live_capsules.records` therefore never refuses in a vault. It stays for the day the answer is a value of the log.

## Second core wave: the key records after their two readings, and the join with Secret (the encryption switch, piece 6, second run; Tue 1 Dec 2026; where this section and the sections below differ, this one holds)
Builder: Claude Fable 5.2. Nine lines of the lead, one commit each. Before: 6,386 lines, 75 tests. After: 6,877 lines (3,718 in files of code, 3,159 in test files), 87 tests. New test files `tests_key_records_second_run.rs` and `tests_key_record_forms.rs`. KEYREC-6 (the stand-ins) and KEYREC-10 (the arm for an act with no vault) of the section below are closed; KEYREC-7 is restated in KEYREC2-7.
- KEYREC2-1 | TYPE-GAP | medium | The three stand-ins are gone: Machine names `core_secret::AlgorithmId`, its constants and `ReceivingKey::parts`. `core_secret::algorithm_id_form` is on `KeyStated::algorithm` (the signed payload) and on the slot's map key. `tests_key_record_forms` holds the signed payload, the record's id and the stored slot equal to bytes made with the stand-in.
- KEYREC2-2 | CROSS-NOTION | heavy | "An Owner" of a key record's act is `Handed::signer_acts_as_owner`: the Gate's verdict for the act's signer, owner-grade proof and an Owner's Grant at the act's parents (card T24). Machine reads neither Grant nor membership for it. With none handed (`Handed::new`), every Owner-only act of a key record counts for nothing: an Owner's publication for an escrow holder or an outside key, an Owner making a record active, an Owner's retirement. A machine's own acts (publication, generation 1 made active, `machine.receiving_key`) need no verdict.
- KEYREC2-3 | ORDER | heavy | Whether a machine may take a record is judged where the act was written (`in_at_parents`: its start seen, no end of its standing seen), not by its standing of now: an Owner's activation and the removal of that machine, signed apart, give one part in both orders. The sender's reader gives nothing for a removed machine.
- KEYREC2-4 | ORDER | medium | Still judged by `MachinePart::stood_for`, the rule of every machine-signed act (card T2): a machine's OWN act of a key record made apart from that machine's removal counts when it is folded before the end is held and not after. The Gate holds every proved end before it judges the other acts, so one fold gives one answer; an end that arrives after the act was folded leaves the record in the part until the log is folded again. No sender takes a removed machine's record either way.
- KEYREC2-5 | FAULT | heavy | A machine's own key makes generation 1 active and no later one, by the generation's value and not by what the act saw. It no longer leans on Vault's rule that an act builds on its signer's last act (`TRIAL[vault-8]`): without that rule a machine's own key can at most publish a second, different generation 1, which leaves its slot with no active record (senders queue), never an active successor.
- KEYREC2-6 | TABLE-GAP | heavy | A retired record still opens while a live capsule names it: `KeyRecord::opens(&LiveCapsules)` takes the inventory's answer at the reader's own head, and no reader answers from the state alone. A retirement is judged at its own parents, so a capsule sealed apart, to the record its sender still saw as active, arrives under a retired record. The other choice (the retirement does not count while such a capsule is live) would move a record back from retired to active. Machine does not say when the private half may be erased: that needs the inventory in force and the fence of piece 9.
- KEYREC2-7 | SILENT | medium | `MachinePart::receiving_key` matches the generation-1 RECORD of each part, not the bytes, and `receiving_key_or_refusal` says which reason holds: `machine.no_receiving_key` or `machine.receiving_key_replaced`. `next_home` passes that refusal on: until the hand-over seals to the records, a machine whose key was replaced does not become the home.
- KEYREC2-8 | TABLE-GAP | medium | A new record's generation is one above the highest its act saw, the first is 1 (`machine.key_generation_not_next`). A higher record retired while still staged never was active and does not stand in the way of a lower activation. A retirement with no inventory answer for its own parents is refused with `machine.key_record_inventory_not_handed`; until the Gate hands the answer NO retirement counts.
- KEYREC2-9 | CONTRACT-GAP | light | A `machine.receiving_key` in an act that names no vault binds nothing (`machine.key_record_other_vault`), and the parallel arm that held a bare key is gone. `Facts::receives` still holds the stated key beside its two records; it goes when the hand-over seals to the records.
- KEYREC2-10 | DOCS-DIFFER | light | The 16 bytes a capsule's part carries are of the digest of what the record STATES, not of one signed act: two acts that state the same record give one record and one reference; the authorisation is checked apart, in the fold. `MachinePart::key_record_by_reference` gives nothing when two records of a recipient share the 16 bytes.
- KEYREC2-11 | SILENT | light | Three new words (`machine.key_generation_not_next`, `machine.key_record_inventory_not_handed`, `machine.receiving_key_replaced`) join the words the first run added: the bytes of the core's compiled declaration and its pin change with them, as with every new word. No signed act's form changed.
- KEYREC2-12 | ORDER | light | Of the order proofs, three sign one signer's acts apart (two receiving keys stated apart, the drawn logs, the two retirements of one key): they prove the fold alone, and their doc lines say that no stored log holds such an order. The seven-act proof and every proof of the second run keep each act on its signer's chain.

## Second core wave: a recipient's key is a signed record, one per algorithm (the encryption switch, piece 6; Tue 1 Dec 2026; where this section and the sections below differ, this one holds)
Builder: Claude Fable 5.2. Before: 5,304 lines (2,983 in files of code, 2,321 in test files), 68 tests. After: 6,386 (3,618 and 2,768), 75 tests. New file `key_records.rs`; three new kinds of signed act; `Handed::live_capsules`.
- KEYREC-1 | ORDER | heavy | A key record's state is derived from the acts taken in (`SlotFacts::states`), and each act is judged against the facts made by its own ancestors, never against what the folding machine happens to hold. So one act gets one verdict on every machine and the records are the same in every order (KR-5). Proved over a scenario of seven acts in its 75 orders and over 100 drawn logs of six acts (`tests_key_records`). It leans on the Gate folding an act after its parents.
- KEYREC-2 | TABLE-GAP | medium | `KEY_RECORD_LIFE` has two rows the brief's sentence does not name that are made by acts written apart: staged to opening only (made active by an act that had not seen its successor's activation, or the other record of its generation) and active to opening only by a conflict of generations. Without them an act would count in one order and be refused by the table in another. `change` is the table's one caller; the drawn logs prove no act is ever refused by the table.
- KEYREC-3 | CONTRADICTION | medium | "A machine joins once: its receiving key is not replaced" is kept for `machine.receiving_key` (an act that saw another key stated is refused, `machine.known_key`) and becomes generations for the records: the stated key is generation 1 for X25519 and for ML-KEM-1024, and a successor becomes active only on an Owner's act. The payload of `machine.receiving_key` is unchanged; a part is stored nowhere (the Gate folds it at open).
- KEYREC-4 | ORDER | medium | Two different receiving keys stated apart by one machine were taken in by arrival before this piece (the first folded won). Now both are records of generation 1, neither is active, `receiving_key` gives nothing, and the part keeps the least key by value: one part in either order.
- KEYREC-5 | CROSS-NOTION | heavy | For the join with the Gate and Secret: a retirement needs `Handed::live_capsules`, the inventory's answer at the act's parents, the same on every machine and when the log is folded again (as Replica's `full_copies`); with none handed every retirement is refused. Secret checks an algorithm id and the length of the key bytes against the catalogue before it signs or uses a record: the fold checks neither, so that every build gives one verdict.
- KEYREC-6 | TYPE-GAP | medium | Three stand-ins marked `TRIAL[cw2-c6-keyrec-1]`: `AlgorithmId` with the two ids of today's parts (the catalogue's numbers, 0x0301 and 0x0302, so the join is a rename), and `parts_of_receiving_key`, which knows the layout of today's receiving key. They go when Secret gives the catalogue's ids and the split. No signed byte carries the two ids (generation 1 is derived in the fold).
- KEYREC-7 | SILENT | medium | `MachinePart::receiving_key` gives nothing once either part of the stated key is no longer its slot's active record. A sender that still takes the one key (the hand-over body) then refuses with "no receiving key" until it seals to the records.
- KEYREC-8 | DOCS-DIFFER | light | The trust path of each kind of recipient and how a part's private half is made from the recipient's seed are doc text on `RecipientRole`. On a vault our host roots there is no recovery-root recipient: the root is the host's key and its records are host-key records.
- KEYREC-9 | TABLE-GAP | medium | A record is retired from any state, and the only condition is that no live capsule names it: the drill's step 7b retires the active records of a withdrawn algorithm with no successor ("an earlier retirement is refused"), and a staging can be taken back. A retired record's generation still counts as made active, so an older one does not return. No Setting lets a retirement through over a live capsule: the brief names none. The invariant ids KR-1 to KR-5 are this piece's own.
- KEYREC-10 | CONTRACT-GAP | light | An act of `machine.receiving_key` that names no vault binds no record; the rule then holds on the stated key alone. If the Gate always writes the vault into the act, that arm of `first_generation` can go.

## Core wave, sixth run (a loser stays lost while the end it lost to stands; Tue 1 Dec 2026; where this section and the sections below differ, this one holds)
Builder: Claude Opus 5.5. Brief 12, sixth run. Before: 5,090 lines (2,961 in files of code, 2,129 in test files), 66 tests. After: 5,304 (2,983 and 2,321), 68 tests.
- B12-6-1 | ORDER | heavy | G7-M3 is mended. Run first as the fold's builder traced it (`tests_lost_while_its_winner_stands`): E1 (machine one gives itself up) and E2 (the Owner removes the home, proof {one}) at one moment, Vault's order E1, E2, then X (machine two gives itself up) written after E1 only. Before the mend, in the two arrival orders where X came last, the home, machine one and machine two were all out (no full copy left) and E2 no longer counted for nothing; in the order E1, X, E2 the home stayed in. The rule now (`removal::ends_that_count_for_nothing`): an end held as counting for nothing that a walk would let count keeps its verdict and the end because of which while that end counts; it is judged again only when the end it lost to itself counts for nothing. Where the walk loses it anyway, the walk's own `because` is written, so the parts of the fourth and fifth runs stay equal in every order.
- B12-6-2 | ORDER | medium | Property over chains of three and four removals across two moments (the second written after one end of the first), every order of arrival the parents allow, Vault's order handed, Replica's proof the full copies still in at each end's parents (`tests_full_copy_survives_two_moments`, 240 fixed configurations): a machine that was a full copy before stays in, unless `machine.remove_last_full_copy` allowed a removal. Control: with the mend taken out it fails (a case of four ends, no full copy left).
- B12-6-3 | DOCS-DIFFER | light | The lead's reading G7-HOME-IS-FULL is in the doc of `ends_that_count_for_nothing`: the home is among the full machines of a moment whether or not a proof of the moment names it.
- B12-6-4 | CROSS-NOTION | medium | `MachinePart::ends_lost` is public: after each fold of Machine's the Gate compares it with the verdicts it recorded, since a fold can turn an end other than the one that arrives (G7-LATER-FOLD-TURNS-AN-END).
- B12-6-5 | SILENT | light | Second reader's LOWs taken: positions in Vault's order read once per walk (`in_vaults_order`); two test comments tell what they pin now. Still open: `take_again` does not bring back `job_ended` (B12-5-5); the stored `because` can differ by arrival where an end that lost keeps its old winner.

## The Gate's seventh round (Tue 1 Dec 2026; where this section and the sections below differ, this one holds)
- G7-M1 | FAULT | medium | the guard of the last full copy is asked whenever the machine is in with the moment undone, not only when it is in in the part folded so far: of two ends of the home at one moment, the one with no proof is refused in both orders of meeting (`tests_moment_order.rs`, the last test).
- G7-M2 | FAULT | medium | the home counts among the full machines of a moment whether or not a proof of the moment names it: the home's removal and the giving up of the one machine proved full, at one moment, no longer both count.
- G7-M3 | ORDER | heavy | open: a loser of a moment is taken again when a later end that saw the winner but not the loser arrives (the moment is "the ends the arriving act did not see"), traced by hand, not run.
- G7-M4 | DOCS-DIFFER | light | `TRIAL[machine-33]`: the Gate's fold hands Vault's order since this round; the order by ancestry and id serves this crate's tests and the seam's form of the fold.

`cargo check -p core-machine` after a warm one-line edit: **0.39 s**. `cargo test -p core-machine`: **1.49 s** (65 tests).
Lines of Rust: **5,057** (2,958 in the crate's files of code, 2,099 in its test files). From `tools/crate_seconds.sh
core-machine`, 4 jobs, on a build machine that other builders shared, Tue 1 Dec 2026 (the workspace's check after the
same edit: 2.70 s).

## Core wave, fifth run (a refusal leaves the part as it was; Vault's order for a moment; two ends of one machine)

Tue 1 Dec 2026. Builder: Claude Opus 5.5. Brief 12, fifth run. Before this run: 4,835 lines (2,887 in files of code,
1,948 in test files), 61 tests. Where this section and the sections below differ, this one holds.

B12-5-1 | CONTRACT-GAP | heavy | The seam's sentence holds again: "A refusal leaves the part as it was" (`core_rows::act::FoldRule::fold_act`). An end that counts for nothing at its moment no longer refuses: it folds `Ok` into `MachinePart::ends_lost` (the end, and the end of the same moment because of which), ends nothing and is not held. An end taken in before that now counts for nothing is turned into the same state on the `Ok` fold of the end that beats it. Both orders reach one part. `MachinePart::end_counts_for_nothing_because` is the value the Gate acts on. Test: `tests_moment_order::a_refusal_leaves_the_part_as_it_was_byte_for_byte`.
B12-5-2 | ORDER | medium | A moment's ends are walked in Vault's order: every end after an end of the moment it saw, then by its position in Vault's fold order handed in (`Handed::order`, the `acts` of `core_vault::Ancestry::order`), the id only as the tie-break (`removal::in_vaults_order`). `TRIAL[machine-33]` now marks only the fallback when no order is handed. Tests: `the_end_later_in_the_order_vault_hands_counts_for_nothing_whatever_the_ids`, `the_ends_of_a_moment_are_walked_parents_first_and_in_the_order_vault_hands`.
B12-5-3 | SILENT | medium | Two ends of one machine at one moment: every end is kept (`take_least_end` is gone) and judged in Vault's order. An end of a machine already removed at the moment counts and ends nothing more; a machine's removal stands when one of its ends counts and falls when every one counts for nothing. `undo_end` keeps the machine removed while another end of it stands. Test: `two_ends_of_one_machine_and_an_end_of_another_at_one_moment_leave_one_part_in_every_order`.
B12-5-4 | CROSS-NOTION | medium | Still unjoined in the Gate's fold: `Handed::full_copies`, `last_copy_allowed`, `home_pick_allowed` and now `order`; and the Gate does not yet read `end_counts_for_nothing_because` to drop a lost end from its other parts. Until then the moment rule holds in Machine's own tests only.
B12-5-5 | SILENT | medium | B12-4-LIMIT is mended: an end that counts for nothing keeps its place in its moment (`ends_lost` holds it as taken), every end of the moment is judged again at each arrival, also an end of a machine already removed, and a lost end whose verdict changes is taken in again (`MachinePart::take_again`). So the last end met judges the whole moment and the part is one in every order. Left: an end of a temporary machine's job taken in again does not bring back `job_ended` (its fact is read from the act at a refold).
- **Where a stopwatch or a counter will hang:** `removal::in_vaults_order` (one position lookup per end of a moment, an ancestry walk per pair); `acts::judge_the_moment` and `removal::ends_that_count_for_nothing` as before.

## Core wave, fourth run (the ends of one moment and the last full copy; the home of card T13)

Tue 1 Dec 2026. Builder: Claude Opus 5.5. Brief 12, fourth run. Before this run: 4,562 lines (2,772 in files of code,
1,790 in test files), 57 tests. Where this section and the sections below differ, this one holds.

- **The ends of one moment are judged together before the last full copy** (the second reader's HIGH on the third run;
  the lead's rule, the same as Grant's for two Owners). Each end that removes a machine that is in is kept in the part
  (`EndTaken`: the machine, Replica's proof judged at the end's parents, Setting's switch there). When an end arrives,
  the ends taken in that it did not see are of its moment. Its own guard is judged with them undone; then
  `removal::ends_that_count_for_nothing` walks the moment in Vault's order (`TRIAL[machine-33]`: the acts' ids, as
  Grant's `grant-20`). An end of a machine that keeps everything counts for nothing with `machine.last_full_copy` when
  the moment's proofs name another machine that is in and every one of them is removed by an earlier end of the moment;
  its risky switch lets it through. Held or not: a held end that counts for nothing is let go
  (`MachinePart::release_end`), and an end taken in before that now counts for nothing is undone
  (`MachinePart::undo_end`: its machine is in again). So two removals that each prove the OTHER full copy leave the one
  first in Vault's order, in both orders; over three machines the last of three counts for nothing in all six orders.
  Two ends of ONE machine keep the record of the least id (`take_least_end`), so they too give one part in both orders.
- **A proof judged at other parents counts for nothing either way**: it no longer makes the removed machine a full copy
  whose removal is refused (the second reader's MED on `removal.rs`).
- **The home (card T13).** `MachinePart::effective_home` is Machine's one answer: the pick that is in, else the machine
  that made the vault while it is in, else the one machine of a vault with no root. A machine that is put out stops
  being the home in the same fold (test `the_machine_that_made_the_vault_is_the_home_until_the_home_moves_...`). The
  tick asks it. `MachinePart::home()` is still the Owner's pick that is in (or the one machine): it is for the value of
  the Setting `machine.home_pick` and for readers of the pick itself; it is not the answer to "is this machine the
  home". Other crates still ask `home()` for that answer: lines for the lead in the hand-in of this run.
- **Where a stopwatch or a counter will hang:** `removal::ends_that_count_for_nothing` (the ends of a moment walked, one
  clone of the part per end that removes a machine that is in).

## Core wave, third run (the second reader's findings on the second run; the old fixes named in the tests)

Tue 1 Dec 2026. Builder: Claude Opus 5.5. Brief 12, third run. Before this run: 4,360 lines (2,712 in files of code,
1,648 in test files), 53 tests. Where this section and the sections below differ, this one holds.

- **The guard before the removal of the last full copy takes Replica's proof as a value.** A level is not fullness
  (Replica's `export_fullness` tells them apart). `ProvedFullCopies` (the machines Replica proved full, and the parents
  it judged at) is handed in; with nothing handed no machine counts as a surviving full copy, and a proof judged at
  other parents counts for nothing. The machine that keeps everything is the home (`MachinePart::effective_home`: the
  pick that is in, else the machine that made the vault, card T26) or a machine Replica proved full. ONE guard,
  `removal_leaves_a_full_copy(part, copies, parents, allowed, machine)`, for the local removal (the Gate asks it with
  the heads it signs on and Setting's `allows_removing_last_full_copy`) and for a signed end that arrives
  (`machine.removed` and `machine.job_ended` ask it in the fold, with `Handed::full_copies` and
  `Handed::last_copy_allowed`). An end the Gate already proved and held is not judged again (card T2).
- **The level guard reads the effective home** (finding F32; `TRIAL[machine-32]` is closed): with no pick, the machine
  that made the vault keeps everything, so its level is not lowered before a pick either. The walk's item 8 sets that
  slot to a full copy, the level the home accepts. The removal guard reads the effective home too.
- **The device class is inside the joining machine's proof of possession.** `pairing_message` signs the class too;
  `answer_pin_as` gives the answer of a host that declares a class (`answer_pin` stays, a computer). A class changed
  after the joining machine signed is refused by the redeem and by the fold of `machine.paired`.
- **The home pick follows the risky mark of `machine.home_pick`.** `machine.home_picked` counts for an Owner, or for a
  person when Setting's verdict for that key is handed in (`Handed::home_pick_allowed`: a Grant of the Owner's that
  names it, or the mark moved to normal). A machine's key never picks.
- **The old fixes named in the tests.** Each property of brief 12's table that still holds is named in the doc comment
  of the test that holds it (`Old-fix property MA<n>`): MA1, MA2, MA3, MA4 (its half), MA5, MA6, MA7, MA8, MA10, MA12,
  MA16, MA17. The ones that fell away are in the table below, unchanged.
- **Where a stopwatch or a counter will hang:** `removal::removal_leaves_a_full_copy` (machines of the proof scanned,
  one set built from the parents per call).

## Core wave, second run (the second reader's findings; cards T26, T2, T23; the risky marks; property MA3)

Tue 1 Dec 2026. Builder: Claude Fable 5.2. Brief 12 of the move plan, second run. Before this run: 3,811 lines (2,348 of
code), 43 tests. The first run's notes are below, unchanged; where the two differ, this section holds.

### What this run built

- **The fold in the seam's form** (card T1, card T2). `MachineFold` implements `core_rows::act::FoldRule`: `kinds`,
  `fold_act` over an act's plain parts, and `ends`: the kinds `machine.removed` and `machine.job_ended` end the standing
  `machine.standing` (`STANDING_MACHINE`). WHICH machine an act ends is still read from the act by `acts::ends`. Both doors
  (`fold_act(&SignedAct)` and the seam's) read the act through one private view, so there is one rule. The seam's parts
  carry the signer by key id; Machine's rules need the key, so `Handed::signer_key` hands it in for that door only.
- **Secret's receiving key.** The stand-in type is gone: `machine.receiving_key` carries `core_secret::ReceivingKey` (a
  payload whose bytes are not a whole key of the suite does not read). `MachinePart::receiving_key(&machine)` is the reader
  of the profile's key for `core_secret::seal_for_machine`. The fixed `MachineRecord` did not gain a field: its literal is
  written in other crates.
- **The hand-over's judgement of the next home** (card T26: "B must still be in, with its profile unchanged, at the send and
  at the adopt"; `hand_over.rs`). `MachinePart::next_home(&b)` gives the value a hand-over is sealed for (`NextHome`: the
  name, the signing key, the receiving key, whose it is and what for, and the answer in force); it refuses a machine that is
  out, has a proved end held, has no answer of an Owner's, or has stated no receiving key. `next_home_unchanged(&sealed_for)`
  is the verdict at the send and at the adopt, each against its own part: `machine.removed`, or `machine.profile_changed`
  (the way through: seal again for the profile as it is now).
- **The risky marks.** `machine.home_pick` is declared risky. A third key, `machine.remove_last_full_copy` (off, at the
  vault), is declared risky, with its guard `removal::removal_leaves_a_full_copy`: a machine that keeps everything (the
  picked home; with no pick the machine that made the vault, `MachinePart::first_machine`; or a level in force of full
  copy) is not removed while no other machine that is in keeps everything, unless the Setting is on. `machine.residence`
  stays normal. `settings::home_keeps_everything` is the picked-home guard as a verdict of its own, for every path that
  changes a level.
- **A machine's word on the confirmation path** (card T23, PE-13; the second reader). The key of the machine a carried
  answer is about does not confirm it, whoever People says that key's sign-in proves (`machine.carried_over_answer`).
- **The device class** (property MA3). `DeviceClass` (computer, phone) rides `machine.first_machine` and `machine.paired`;
  the root's or the Owner's signature on that act approves it; none given is a computer; `DeviceClass::of_label` refuses
  any other label, and a signed payload with any other value does not read. The machine row shows it.
- **RP-14 as values.** `takes_write_of(machine, ends_that_saw)` takes the set of ends that saw the write, not a callback.
- **The rows' readers check their kind**: `MachineRow::from_row` and `PairingLink::from_row` refuse a row of another kind.

### The second reader's findings on this crate's files

| where | taken | what |
|---|---|---|
| `acts.rs`, the confirmation path (medium) | yes | the guard above, with its test |
| `settings.rs`, the home pick's mark (medium) | yes | declared risky; the Gate's test of the mark takes this key as a normal one and fails until it takes another |
| `lib.rs`, the callback of RP-14 (medium) | yes | a set of ends as a value |
| `pairing.rs`, links written before the stored form (medium) | no | no vault holds a row of the new format yet |
| `rows.rs`, machine rows written before the stored form (medium) | no | the same |
| `acts.rs`, the end's extractor and the seam (low) | yes | `MachineFold::ends`; the mark `seam-ends` is gone |
| `tests.rs`, the positive case of `stood_at` (low) | yes | one assertion added |
| `tests_one_name_and_ends.rs`, "until the home is moved" (low) | yes | the test moves the home and lowers the old home's level |
| `rows.rs`, readers that add no check (low) | yes | they check the row's kind |
| `signature.rs`, the check Replica writes again (low) | no change here | `check_statement` is the one check; the call is Replica's |
| `tests_one_name_and_ends.rs`, the link's id written again (low) | yes | the test reads `link.id` |

### Points of this run, in the fixed form

seam-ends | CONTRACT-GAP | medium | CLOSED: `MachineFold` gives the seam's `ends` per kind; `acts::ends` reads which machine.
join-seal-key | TYPE-GAP | medium | CLOSED: the receiving key is Secret's type.
join-risky-home-pick | CROSS-NOTION | medium | CLOSED in this crate: the key is declared risky; the Gate's test of the mark must take another key.
machine-26 | CROSS-NOTION | medium | the mark of `machine.home_pick` is read where a Setting is set; the act that moves the home (`machine.home_picked`) stays Owner-only whatever the mark, so a Grant of the Owner's that names the key, or a mark moved to normal, does not reach the act.
machine-27 | CROSS-NOTION | medium | "keeps everything" in the guard before a removal is Machine's reading (the home, the level in force); a copy proved full is Replica's and would come in as a value.
machine-28 | TABLE-GAP | light | a machine's device class is fixed at its first act; the old engine's class-only revision of a standing profile is not built.
machine-29 | CONTRACT-GAP | medium | `MachinePart::home()` still gives only the pick; card T26's "at first the machine that made the vault" is `first_machine()`, read by the removal guard alone.
machine-30 | TYPE-GAP | light | the seam's act parts carry the signer by key id; Machine's rules need the key, handed in as `Handed::signer_key`.
machine-31 | CONTRADICTION | medium | `home()` passes over a pick that is out, not one that is held or in conflict: a picked home whose answers later conflict stays the home, against MA-3 ("no role until settled") and the old election; passing over it needs a fallback (machine-29), and card T26 says the home moves only by a hand-over.
machine-32 | DOCS-DIFFER | light | the old engine recorded a pick of a machine that was not eligible and its election passed over it until it was; here such a pick is refused at the fold and the Owner picks again.
machine-21 | CONTRADICTION | medium | UNCHANGED: the receiving key rides an act of its own; a paired machine states it after it adopts its pairing.
join-people-answer | CROSS-NOTION | medium | UNCHANGED: People's one answer is not in this tree; the stand-in stays under its mark.
join-one-name, join-ends | CROSS-NOTION | heavy | UNCHANGED: the Gate's calls (below).

### What the Gate must call (its builder reads this)

1. `MachinePart::one_machine_of_key(&PublicKey) -> MachinePart` where the fold's context makes the part of a vault with no
   root, and `MachineId::of_key(&PublicKey) -> MachineId` wherever this machine's id falls back to the storage id; the
   rooting reuses the key the copy already holds. Then `one_machine(storage id)` goes.
2. For each act with `core_machine::ends(&SignedAct) -> Option<MachineId>` (kinds: `MachineFold.ends(&kind)`), proved on
   its own branch on a part that holds no end: `MachinePart::hold_end(&mut self, MachineId, ActId)` before the pass in
   Vault's order.
3. `MachinePart::stood_for(&self, &MachineId, &ActId, &[ActId], &Ancestry) -> bool` with the act's id, at both places
   that ask `stood_at`. Then `stood_at` goes.
4. `settings::home_keeps_everything(&MachinePart, &MachineId, ResidenceLevel) -> Result<(), Refusal>` before the verb that
   sets a level (or `residence_draft`, which holds it), before a generic set or clear of `machine.residence` at a
   machine's place, and where the fold takes a signed Setting act on that slot.
5. `Handed::signer_proves` from People's one answer at the act's parents.
6. `pairing::receiving_key_draft(MachineId, ReceivingKey) -> ActDraft`, signed with the machine's own signing key: in the
   rooting commit, and as a joined machine's first act. `MachinePart::receiving_key(&MachineId)` for the seal.
7. `MachinePart::next_home(&MachineId) -> Result<NextHome, Refusal>` where the old home seals;
   `MachinePart::next_home_unchanged(&NextHome) -> Result<(), Refusal>` at the send and at the adopt.
8. `removal::removal_leaves_a_full_copy(&MachinePart, &GrantPart, &SettingPart, &MachineId, Moment) -> Result<(), Refusal>`
   before the drafts of a removal are signed.
9. `MachinePart::ends_held(&MachineId)` and `takes_write_of(&MachineId, &BTreeSet<ActId>) -> bool` where a removed
   machine's writes are received (the end the part names is the least id of the ends held, not a cut in time).
10. A phone's host sets `PairingAnswer::device`; the rooting uses `pairing::first_machine_draft_on(.., DeviceClass)`.

### The old engine's fixes, as properties (brief 12): one table

| id | held by, or why it fell away |
|---|---|
| MA1 | `tests::ma_1_a_machine_joins_only_on_the_owners_yes`; `tests_one_name_and_ends::a_machines_statement_is_signed_and_checked_through_one_key_path` (each proof is checked with the machine's key in the part as it is now). "A conflicting connection identity" fell away: the connection is the host's transport. |
| MA2 | `tests::the_joining_machine_checks_the_pairing_act_against_what_it_answered`; `tests::ma_4_pairing_alone_never_makes_a_machine_run_work` (the pin gives no power). |
| MA3 | `tests_second_run::ma3_the_profile_records_the_device_class_a_computer_unless_the_host_says_phone_and_no_other_label_reads`; `tests_third_run::the_device_class_a_joining_host_declares_is_inside_its_proof_of_possession` (third run). |
| MA4 | Fell away: the core holds no link credential, and a key pairs once (`machine.known_key`). Its half "fresh proof over this redemption": `tests_one_name_and_ends::a_pairing_proof_holds_for_one_redemption_only`. |
| MA5 | `merge::tests::answers_made_apart_that_say_otherwise_leave_no_role_until_one_saw_both_whatever_their_revisions`; `tests::ma_3_two_profiles_at_one_revision_leave_no_class_until_a_later_act_saw_both`. |
| MA6 | `tests::a_carried_answer_is_held_until_an_owner_confirms_it_and_a_machine_cannot_answer_over_an_owner`; `tests_second_pass::a_machine_paired_with_no_answer_is_answered_later_by_the_owner`; `tests_second_run::a_machine_whose_sign_in_proves_the_owner_cannot_confirm_what_it_said_of_itself`. |
| MA7 | `tests_one_name_and_ends::a_vault_used_before_its_rooting_keeps_one_machine_name` (a machine is its own only by its key). |
| MA8 | IN PART. Held at the pick: `tests_second_run::ma8_the_home_is_picked_by_an_owner_among_machines_in_and_answered_and_our_hosts_key_picks_none`; `tests::the_home_pick_needs_a_class_and_the_later_of_two_picks_stands`. NOT held after the pick: a picked home whose answers later conflict stays the home (machine-31). The fallback order when no pick stands is not Machine's (card T26: started at tick, judged by Replica). |
| MA9 | Fell away: what an enrolment displays is the host's, and pairing issues no credential (it gives a Grant). |
| MA10 | By construction, no test of its own: an answer acknowledges the answers among its act's ancestors (`saw`, read from the frame; exercised by the merge test of MA5). "An unanswered root request" has no counterpart here. |
| MA11 | Fell away: the core holds no credential to renew; a link's renewal is the host's. |
| MA12 | `tests::the_first_machine_is_signed_by_the_root_and_our_hosts_key_answers_only_for_a_hosted_machine`; `tests_one_name_and_ends::our_hosts_key_cannot_demote_or_remove_a_machine_the_owner_answered_for`. |
| MA13 | Fell away: a machine's addresses are the host's; no binding of addresses is in the core. |
| MA14 | Fell away: endpoint lookups and dial receipts are the host's. |
| MA15 | Fell away: the enrolment's network call is the host's (nothing below the host has a network). |
| MA16 | `tests::ma_1_a_machine_joins_only_on_the_owners_yes` (a machine's own key admits no machine). |
| MA17 | `tests_one_name_and_ends::a_machines_statement_is_signed_and_checked_through_one_key_path` (standing is read from the part afresh at each call; a removed machine states nothing). "The exact stored birth bytes" is Vault's: an act's id is the fingerprint of its bytes. |
| one key path; a versioned domain | the same test; the domain of the signed bytes is Secret's framing of the purpose. |
| a display rename changes no id, route, holder or standing | Fell away with the display names (a DROP): the crate holds no display name, and a machine's id is made from its key alone. |

The old pairing's numbered fixes in `authority/slip_pairing/redeem.rs`, `issue.rs` and `mod.rs`, read in this run: the
re-pairing that replaces a credential only, the endpoint bound with the pairing, the slip a device's selector names and
the reach of a slip's messages are the host's or fell away with the credential; the invitation a pairing code binds is
People's (card T23); "a logged enrolment proof is no fresh evidence" is the test of MA4's half above; "the first serving
start pairs its first device as a never-profiled install does" is the rooting's first machine.

### Where a stopwatch or a counter will hang (added in this run)

`MachineFold::fold_act` (parents copied per act); `hand_over::next_home_unchanged` (one read of the answers per send and
per adopt); `removal::removal_leaves_a_full_copy` (machines scanned, one Grant judgement each).

### Size of this run

Lines of Rust 3,811 to 4,360: code 2,348 to 2,599 (251 added: the seam's form 55, the hand-over's judgement 60, the two
guards and the third key 50, the device class 45, the rest readers and words); tests 1,463 to 1,761 (9 tests added, 43
to 52). No outside crate, no `cfg`, feature or environment variable added. No file of the old engine was brought.

## Core wave, first run (cards T26, T2, T23; the stored form)

Tue 1 Dec 2026. Builder: Claude Fable 5.2. Brief 12 of the move plan. What the crate was before this run: the trial's
code as wave 0 cut it (3,174 lines, 31 tests). The two passes of the trial are below, unchanged.

### What this run built

- **One name for a machine** (card T26, new MA-6; design chapter 1, Machine). `MachinePart::one_machine_of_key(&key)`: the
  one machine of a vault with no root is named by its signing key, the name its profile carries after the rooting, and
  `machine_of_key` answers for it. The rooting's `machine.first_machine` must carry that key (`machine.not_the_one_machine`).
  `one_machine(storage id)` stays for the Gate's one caller (`TRIAL[join-one-name]`). machine-17 is closed.
- **A removal is an end** (card T2; VA-11, RP-14). `acts::ends(act)` says which machine's standing an act ends
  (`machine.removed`, `machine.job_ended`; `END_KINDS`). `MachinePart::hold_end` holds an end the Gate proved on its own
  branch; `stood_for(machine, act, parents, ancestry)` is the rule: the start is among the act's ancestors and no held end
  reaches the act (`Ancestry::reaches`). The fold takes a held end without judging its signer again, a later end written
  after a held one changes nothing, and two ends of the same moment give one part in either order (the part names the
  least id). `takes_write_of` is Machine's half of RP-14. machine-8 is closed in this crate; the Gate's two passes are its join.
- **People's one answer** (card T23). `Handed::signer_proves` (`SignerProves`): with it filled, Machine keeps no rule of whom
  a key speaks for; our host's pairing arm (machine-3) is read only while it is `NotAsked`. A profile signed by the key of
  the machine it is about is carried, whoever that key's sign-in proves (PE-13: a machine's word is never possession).
- **The merge of a machine's answers, ported** (`merge.rs`; old `authority/machine_profile/merge.rs`, 145 lines). The trial
  let the higher revision win between two answers made apart; the old engine's fix says "the higher number never wins
  them". Now: two answers made apart that say otherwise are a conflict until an answer that saw both, whatever their
  revisions. The state stays derived from the set of answers, so no merge of two states exists.
- **A machine's own signature, ported** (`signature.rs`; old `machine_signature.rs`, 97 lines): `sign_statement` and
  `check_statement`, one key path through Secret; the signer's name is derived from the key that signed.
- **The receiving key** (card T26: two keys from the first commit). `machine.receiving_key` (the eleventh kind): the machine
  states the key it receives sealed things with, signed by its own signing key; never replaced; `MachinePart::receiving_key`
  is what a hand-over seals for. `ReceivingKey` stands in for Secret's type (`TRIAL[join-seal-key]`).
- **The stored form**: the machine row and the link row are written with `Draft::in_form` and read by `MachineRow::from_row`
  and `PairingLink::from_row`. No signed bytes changed: the payloads of the eleven kinds and the three possession statements
  are as they were.
- **The two Settings**: `machine.home_pick` is the one that guards a loss that cannot be undone (the home keeps everything);
  `machine.residence` is normal. `residence_draft` refuses a lower level for the home, picked or not (`machine.home_keeps_everything`;
  the way through is to move the home).

### Points of this run, in the fixed form

machine-17 | CONTRACT-GAP | heavy | CLOSED in this crate: the one machine is named by its signing key before and after the rooting; the Gate still hands the storage id (join-one-name).
machine-8 | CONTRACT-GAP | heavy | CLOSED in this crate: `stood_for` sees every proved end held, in either fold order; the Gate must prove ends first and hand them to `hold_end` (join-ends).
join-ends | CROSS-NOTION | heavy | `stood_at` without the act's id is kept for the Gate's two callers; it cannot spare an act that a held end had seen.
join-one-name | CROSS-NOTION | heavy | `one_machine(storage id)` is kept for the Gate's one caller; a part made with it has the trial's two names.
seam-ends | CONTRACT-GAP | medium | the Register field "the standing a kind ends" is not in `core-rows`; `acts::ends` is Machine's answer to it.
join-people-answer | CROSS-NOTION | medium | `SignerProves::NotAsked` reads People's part by the signer's key until the Gate hands People's one answer.
join-seal-key | TYPE-GAP | medium | `ReceivingKey` is opaque bytes until Secret has the key-agreement suite.
machine-21 | CONTRADICTION | medium | card T26 writes both keys in the profile's first act; built as an act of the machine's own so that no signed payload changes its bytes; one more signed act per machine.
join-risky-home-pick | CROSS-NOTION | medium | the risky mark is not set on `machine.home_pick`: the Gate's test of the mark takes this key as one that starts normal.
machine-22 | TABLE-GAP | medium | property MA3 of the old fixes (the profile records the device class, computer or phone, default computer) has no field in any payload of Machine's.
machine-23 | TABLE-GAP | light | property MA10 (a profile revision acknowledges every act the machine observed): an answer's parents are the acknowledgement and `saw` is derived from them, so no list is carried; "an unanswered root request" has no counterpart in this crate.
machine-24 | CROSS-NOTION | medium | RP-14: no payload carries the point of a machine's rows that its remover held; `takes_write_of` takes Replica's fact as a value.
machine-25 | ORDER | light | two receiving keys stated apart by one machine: the first in the fold's order stands and the other is refused; the same on every machine.
machine-3 | CROSS-NOTION | medium | CHANGED: the arm is read only under `SignerProves::NotAsked`; it goes with that variant.

### The old engine's fixes, as properties (brief 12)

- MA5: `merge::tests::answers_made_apart_that_say_otherwise_leave_no_role_until_one_saw_both_whatever_their_revisions`
  (every history of four answers) and `tests::ma_3_two_profiles_at_one_revision_leave_no_class_until_a_later_act_saw_both`.
- MA1, MA17: `tests_one_name_and_ends::a_machines_statement_is_signed_and_checked_through_one_key_path` (each proof is
  checked with the machine's key in the part as it is now; a removed machine states nothing) and
  `tests::ma_1_a_machine_joins_only_on_the_owners_yes`. "A conflicting connection identity" is the host's transport.
- MA2: `tests::the_joining_machine_checks_the_pairing_act_against_what_it_answered`,
  `tests::ma_4_pairing_alone_never_makes_a_machine_run_work` (the pin gives no power).
- MA6: `tests::a_carried_answer_is_held_until_an_owner_confirms_it_and_a_machine_cannot_answer_over_an_owner`,
  `tests_second_pass::a_machine_paired_with_no_answer_is_answered_later_by_the_owner`.
- MA7: `tests_one_name_and_ends::a_vault_used_before_its_rooting_keeps_one_machine_name` (a machine is its own only by its key).
- MA8: `tests::the_home_pick_needs_a_class_and_the_later_of_two_picks_stands` (a held, conflicted or removed machine is not
  picked; the fallback when no pick stands is Replica's).
- MA12: `tests::the_first_machine_is_signed_by_the_root_and_our_hosts_key_answers_only_for_a_hosted_machine` (it starts its
  own machine, and its answer for another is held) and
  `tests_one_name_and_ends::our_hosts_key_cannot_demote_or_remove_a_machine_the_owner_answered_for`.
- MA16: `tests::ma_1_a_machine_joins_only_on_the_owners_yes` (a machine's own key admits no machine).
- Fell away with the code they guarded: MA4 (no link credential in the core: a key pairs once), MA9, MA11, MA13, MA14, MA15
  (the enrolment's network calls, its display, the link's renewal and a machine's addresses are the host's: nothing below the
  host opens a connection).
- Card T2's own test ("every arrival order of small logs: an end whose signer was removed at the same moment"):
  `tests_one_name_and_ends::every_order_of_a_small_log_gives_one_part_once_its_ends_are_held` (24 orders of two ends and two
  acts of the same moment).
- MA10: by construction (machine-23): what an answer acknowledges is its ancestors, read from the frame; held by the two MA5 tests.
- The pairing's own old fix ("a fresh proof over this redemption", so a proof in the log cannot be replayed with another
  link): `tests_one_name_and_ends::a_pairing_proof_holds_for_one_redemption_only`. The old pairing's other fixes are not
  Machine's now: the invitation's code is People's, the reach of messages is Grant's, the mesh endpoint and the link's
  credential are the host's.
- MA3: held since the second run (the table of the second run above; machine-22 is closed).
- The display names (the DROP of brief 12): nothing of them is in this crate; a rename cannot reach a machine's id, which is
  made from its key alone (`MachineId::of_key`).

### Where a stopwatch or a counter will hang

- `acts::fold_act`: time per act; refusals by word.
- `merge::derive`: calls and answers per machine (it compares every pair; `state`, `class_in_force` and `owner_of` call it on each read).
- `MachinePart::stood_for`: ancestry walks per held end.
- `rows::rewrite_rows`: rows put per commit.
- `pairing::redeem`: signatures verified.
- `MachinePart::follow_setting`: records visited per fold step.

### Size of this run

- Before: 3,174 lines (2,079 of code, 1,095 of tests), 31 tests. After: 3,811 (2,348 of code, 1,463 of tests), 43 tests.
- The 269 added lines of code: `merge.rs` 85 (57 of them moved out of `acts.rs`), `signature.rs` 36, the end of a
  machine's standing about 60, the receiving key about 45, the one name about 25, People's answer about 25, the stored
  form's two readers 14, the rest comments. About 30 of them are the two old signatures kept for the Gate
  (`one_machine`, `stood_at`) and go with their joins.
- Old code the ported pieces stand for: `authority/machine_profile/merge.rs` 145 lines; `machine_signature.rs` 97;
  the pairing (`authority/slip_pairing/` 1,897, `authority/machine_enroll.rs` 173, and the two binding crates' `pairing.rs`,
  238 and 181) is `pairing.rs`, 345 lines. `oneiron-server/src/machine.rs` (418) holds no pairing rule (it is the host's
  disk floor and descriptor limit).
- Outside crates added: none. Stored forms read by `postcard` or `rmp_serde` in this crate: none. `postcard` still writes
  four runs of bytes, each one the bytes a signature or a fingerprint is made over (three possession statements, the pin).



## Second pass (wave 6)

Job core-trial-build, wave w6, Sun 29 Nov 2026. Builder: Claude Opus 5.5. Copy: `build/w6/machine-2/core`, crate
`crates/machine/` only. Read for it: the walk (`crates/gate/NOTES-WALK.md` rows 4.1 to 4.8, "the five that matter most"),
J3 (`crates/gate/NOTES-J3.md`, j3-1, j3-2, j3-4, j3-13), `NOTES-G6-OPEN.md`, Replica's second pass item 5, Line's line-8;
DESIGN.md 3.4 and part 5; step 2 3.3, 4.2, 4.4, 4.5; step 3 1.9; CROSS-ARCH-0024 `#my-network`, `#path-e-residence`,
`#predicted-level`; ARCH-0023b `#partial-sync`; ARCH-0086 1.5 and 1.6; the identity hub `#machine-profile-built`.

**What stayed.** No public name, signature or behaviour of the first pass changed or went; no enum got a variant; no struct
others build with a literal got a field (`MachineRecord`, `Removal`, `Paired`, `ProfileAnswer`, `TemporaryUse` unchanged).
Behaviour differs only where new values reach it: `is_in`, `home`, `everyone_in`, `show_link` and `fold_act` differ only
on a part made by `MachinePart::one_machine`; `MachineRecord.residence` changes only when the Gate calls
`MachinePart::follow_setting`. `removal_drafts` gives the same drafts (its loop moved to `removal::take_backs`).
Added beside: 1 kind of signed act (`machine.job_ended`, 10 now), 3 words (33 now), 2 modules (`answers`, `removal`).

### What was added, by item, and for whom

1. **The residence levels, right** (for Replica, the Gate and every reader of the record).
   - `settings::RESIDENCE_LEVELS: &[ResidenceLevelRow]` (number, level, the page's name, what a machine at that level holds,
     whether it may become the home), in the page's order: 1 thin, 2 shallow (the default), 3 follow worlds, 4 recent N
     months, 5 predicted, 6 full copy; only the full copy may become home. Anchors quoted in the code: CROSS-ARCH-0024
     `#my-network` items 02 and 04, `#path-e-residence`, ARCH-0023b `#partial-sync`, `#predicted-level`. The words are
     Replica's `RESIDENCE_LEVELS` word for word (the page says nothing of what thin holds; that line is Replica's reading).
     The brief's `RESIDENCE: &[ResidenceLevel]` would clash with the enum `ResidenceLevel` the Gate and Replica already use,
     so the row type and the constant carry Replica's two names: one name per concept. `ResidenceLevel::row()`.
   - The fixed `Residence` comment now says 5 predicted, 6 full copy, and that the numbers name levels (the old
     TRIAL[machine-9] mark on it is gone; its other half stays on `ResidenceLevel`). DESIGN.md 3.13's "The sixth residence
     level predicts" needs the same correction (Replica's notes).
   - The record's level: `MachinePart::follow_setting(&SettingPart) -> Vec<MachineId>` writes each record's `residence` from
     the Setting `machine.residence` at the machine's slot (`settings::residence_from_setting`: no act, shallow; a value that
     does not read, thin; otherwise what Setting's own slot read gives). It is a function of Setting's part, so the same in
     every order (SG-1). `MachinePart::level_in_force(machine, grants, now)` caps it by the Grant.
   - Which carrier: DESIGN.md 3.4 and step 2, 4.2 make the level a Setting on a machine, and machine-13's reason for an act of
     Machine's (a rule across slots: one machine only is the home) does not hold for the level. So the level stays Setting's
     signed act and Machine reads Setting's part (Setting sits below Machine). No Machine act kind carries it.
   - `settings::residence_draft(part, setting, grants, machine, level, now) -> ActDraft`: the `setting.set` act at the
     machine's slot, naming the slot's heads as seen, after `residence_within_grant` and "the machine is in". This is the
     verb gate-j3-4 lacked: a paired machine's level as a signed act.
   - Tests: `the_six_residence_levels_are_the_pages_in_its_order_and_only_a_full_copy_may_become_home`,
     `the_record_follows_the_level_the_machines_setting_says`.

2. **machine-14 again: a machine's level as the owner's choice.** The answer, in one paragraph for the owner:
   Setting as built can say it, so the design's sentence ("The home pick and the residence level are Settings on a Machine,
   capped by its Grant") stands on the design's own Setting. A key with no order (ARCH-0086 1.5, `none`) is read by "the
   narrowest row decides, else the vault's row, else the default", so a key declared at the machine only and with no order
   gives each machine its own row as it is: "full copy" reads as full copy, a machine with no row reads the accepted
   default "shallow", and nothing at the vault narrows it (tested on both reads, the fold's slot and the rows'
   `value_in_force`). It is also the form the page itself gives such a key: an order is lawful only where a stricter value
   gives the consumer a bound that is no looser, and the dial has none across its middle levels (machine-9), so by
   ARCH-0086's own test the key is `none`; "Sync-all stays a per-machine choice beside the shallow default" (CROSS-ARCH-0024
   `#my-network`). The cap by the Grant cannot be Setting's (Setting sits below Grant); it is Machine's check, which "capped
   by its Grant" allows. What machine-14 called a cost is the page's rule for such a key ("A key with no order has no safe
   moves. Only its holders move it"): only the owner or a holder changes a level, a machine cannot lower its own level by
   itself (its own act counts for what it replaced, tested), and two levels set apart conflict until a later act settles
   them (tested). Setting lacks a rule only if the owner wants the key to have an order, so that a machine could lower its
   own level freely: then a machine's wider choice needs the pin of ARCH-0086 1.5 ("A pin is the owner's explicit word at a
   named scope. It releases the value rows wider than itself ... A pin is not capped at the vault's value"), which Setting
   lists under "Left to build"; with an order and no pin, "full copy" meets the default and reads "shallow" (tested).
   machine-14 is closed by this reading; its code mark is gone, the keys are as the first pass declared them. Test:
   `machine_14_a_machines_level_is_the_owners_choice_and_full_copy_reads_as_full_copy`.

3. **The owner's yes given later** (for the Gate's verbs; walk 4.3). Table 1.9 has the row ("paired | say whose it is and
   what it is for | an Owner | a signed profile | answered; or held"), and its act kind exists (`machine.profile`); what was
   missing was the move. Built in `answers.rs`: `answer_later(part, machine, owner, class)` (a paired or held machine; the
   revision one above every answer the part holds; an answered machine is refused `machine.already_answered`, since a new
   answer there is "change its role" or "settle"), and the held row's two moves, `confirm_held` and `let_drop`, which had
   payloads and no move. Each passes `MACHINE_LIFE.go` and gives the draft for an Owner's key. Tests:
   `a_machine_paired_with_no_answer_is_answered_later_by_the_owner`,
   `a_held_answer_is_confirmed_answered_over_or_let_drop_by_the_moves`.

4. **A removed machine's Grants** (for the Gate's fold and judgement). `removal_drafts` (first pass) already gives, for an
   Owner's removal, the removal then one take-back per standing Grant read from Grant's part. Added in `removal.rs`:
   `removal_plan(part, grants, machine, reason)` (checks the machine is in and the table's row, then `ByOwner`: those
   drafts; `GaveUp`: the removal alone, for the machine's own key) and `grants_ended_by_removal(part, grants)`, the standing
   Grants of removed machines. Which rule is the design's: the fold's. Step 2, 4.4 ("the revocation of a key, the removal of
   a machine: standing ends from that act on"), DESIGN.md 3.4 ("Pairing gives the machine a Grant, so a machine's standing
   is not a second system") and MA-2 (the removal "holds whichever branch of the log wins", so it cannot wait on a second
   act) say the removal alone ends them. The take-backs in an Owner's removal are what the split of the log costs (Grant
   cannot see Machine, grant-1): they make Grant's part agree with the standing, and only a person can sign them. A machine
   that gives itself up is supported as designed: its own removal counts, its Grants end by the fold's rule (the Gate's
   `removed_machine_grants` is the same list; `holder_stands` is its check), and Grant's part keeps listing them until an
   Owner signs the take-backs (machine-15, restated). Test:
   `a_removal_ends_the_machines_grants_and_a_machine_that_gives_itself_up_signs_its_removal_alone`.

5. **One machine with no root** (for Line and Run; line-8; step 2, 4.5 start C). `MachinePart::one_machine(storage_id)`: the
   one machine is in, is the home and is everyone in; it has no record, no class and no state of table 1.9 ("it has no
   profile"); `show_link` refuses on it (`machine.no_root`); the first act Machine folds in a rooted vault ends it (VA-12).
   `the_one_machine()` and `this_one_machine(part, machine) -> bool` ("is this machine the vault's one machine"). What Line
   must call: nothing new. The Gate hands `ThisMachine { machine: <storage id>, machines: &MachinePart::one_machine(<storage
   id>) }` on a vault with no root; `issuer_is` then passes for the one machine and `open_line` takes it as the default
   issuer (the home), so TRIAL[line-8] can go. Line may ask `this_one_machine` where it wants to say so. Run's empty-part
   rules (`executor::machine_in`, `due::is_home`: "everyone_in is empty") are no longer needed with that part: `is_in` and
   `home` answer them. Test: `the_one_machine_of_a_vault_with_no_root_is_in_is_the_home_and_pairs_nothing`.

6. **A temporary machine ends with its job** (for `tick`; machine-7). New kind `machine.job_ended` (`JobEnded { machine,
   job, closed_try }`, the try's id a plain value), signed by the machine itself or an Owner; the fold refuses a machine
   not paired for a job (`machine.not_temporary`) or another job (`machine.not_its_job`), removes the machine for good
   (table 1.9 "remove") and keeps the act as the end (`MachinePart::job_ended`, `standing_acts`). `removal::job_end_drafts(
   part, grants, machine, job, closed_try, reason)`: the end alone when the machine signs (`GaveUp`), the end and the
   take-backs when an Owner does (`ByOwner`). So "ends with its job" is a fact of the log; the compute permit's cutoff stays
   the latest bound. Test (MA-2 in both fold orders against a concurrent change of class):
   `a_temporary_machine_ends_with_its_job_as_a_fact_of_the_log`.

7. **What a pairing costs, and why** (for the owner). Table 1.9's "pair" row writes "the machine's signed identity for this
   vault; pairing gives the machine its Grant; the link's waiting row is removed in the same commit": one move and one
   commit; "say whose it is" is a second move from a second state, signed by an Owner. The table demands no number of acts.
   The number comes from the frame and seam 3: an act has one kind and one payload (`core_vault::ActBody`), and "each
   notion keeps the rule of its own kinds of signed act, and its own part of the folded state" (step 2, 3.3), so a commit
   that changes the parts of n notions holds at least n acts. A pairing changes three parts: Machine's (the identity),
   Grant's (the give of `machine.hold`) and Setting's (the level, without which a machine at "shallow" is sent no content,
   gate-g7r-11): **3 acts is the floor**, as J3 counted. The owner's answer is Machine's own kind and could ride the
   identity act (the rooting's `machine.first_machine` already carries owner and class in one act), so the link that
   carries it costs 4 as built and 3 at best. The profile, the Grant and the answer cannot be ONE act with three parts:
   Machine's rule would have to fold Grant's part, which seam 3 forbids, and the frame has no act of several kinds. The
   rooting changes five parts (Vault, People, Grant, Machine, Setting): its floor is 5, built 7 because People writes three
   kinds there. Each act costs an Owner's signature, a fold step and two rows of the log (the act and its verdict): a pairing
   writes 6 log rows, the rooting 14. Test: `a_pairing_costs_three_signed_acts_one_per_notion_whose_part_it_changes`.

### What the Gate must call (its builders read this at the merge)

- `fold.rs`, at the end of `fold_setting` and of `fold_machine`: `f.machine.follow_setting(&f.setting);` (then
  `rewrite_rows` carries the level into the machine rows).
- `fold.rs`, `removed_machine_grants`: `core_machine::grants_ended_by_removal(&f.machine, &f.grant)`.
- `Folded` from rows on a vault with no root (`Folded::at_open`, start C): `machine: MachinePart::one_machine(<storage id>)`;
  mind machine-17 at `Gate::root`.
- Part B, `machine.set_residence`, in a rooted vault: answer `core_machine::residence_draft(&folded.machine,
  &folded.setting, &folded.grant, m, level, at)` as an act (gate-j3-4); with no root, `core_setting::set` as now.
- New verbs: the owner's later answer (`answer_later`; the walk's 4.3 test calls it `machine.answer` with a machine only:
  its input needs the owner and the class), confirm and let drop (`confirm_held`, `let_drop`).
- `machine.remove` may call `removal_plan(.., ByOwner)` (same drafts, with the checks). A machine giving itself up:
  `removal_plan(.., GaveUp)` signed with this machine's own key, never the Owner's (verbs-b-10: a signer per draft).
- `tick`: when Run closes the try that ends a temporary machine's job: `job_end_drafts(.., GaveUp)` signed by that machine,
  or `ByOwner` on an Owner's machine.
- A Gate test that `core_machine::RESIDENCE_LEVELS` and `core_replica::residence::RESIDENCE_LEVELS` agree row by row (number,
  name, holds, may become home): only the Gate sees both.
- Readers of a machine's Grants from Grant's part (the Gate's `receive/handed.rs` `carriage_of`) leave out
  `grants_ended_by_removal`, or ask `is_in` as Replica does.

### Not built as designed: new TRIAL points, and the ones this pass changed

- **TRIAL[machine-17]** The one machine's name changes at the rooting. Step 2, 4.5 start C: "its storage id names it for a
  Run's claim"; after the rooting the first machine is named by its key (`MachineId::of_key`, the profile). Rows written
  before (a line's issuer, a try's machine, a stamp's machine) then name a machine that is not in: a line opened on a
  rootless vault stops until an Owner moves its issuer (Line's `IssuerRemoved` basis allows it). The design gives no link
  between the two names. Built: nothing maps them. A mend: the rooting's `machine.first_machine` names the storage id it
  replaces, and the part reads that id as the same machine.
- **TRIAL[machine-18]** "A Machine whose Grant ends with its job" (DESIGN.md 3.4). No kind of Grant ends by an event (Grant's
  kinds end by time). Built: the machine's own end at the job's end (`machine.job_ended`), and its Grant ends because a
  removed machine's standing ends (step 2, 4.4), not by a rule of Grant's. The permit's cutoff stays the latest bound.
- **TRIAL[machine-19]** The cap by the Grant on a dial that is no one order. `residence_ceiling` (first pass) gives
  "predicted" (5) as the highest level for a machine whose Grant reaches less than the vault, so a full copy of one world
  reads as predicted. The page caps worlds, not levels ("A machine holds only the worlds its grant admits"): a full copy
  under a world Grant is every row of that world, and only its becoming the home is barred. Kept, since it sends less, never
  more; the faithful cap is "the level chosen, over the worlds the Grant admits".
- **TRIAL[machine-20]** The pairing's count (item 7): at least three signed acts, one per notion whose part it changes.
- Changed: **machine-7** (the job's end before its cutoff is now Machine's act, machine-18; the C65 point stays);
  **machine-9** (the `Residence` comment is fixed; the levels are still not one order); **machine-10** (the residence half
  is closed: the record follows the Setting; the class half stays); **machine-14** (closed, item 2); **machine-15** (the
  design's rule named: the fold's, `grants_ended_by_removal`; the take-backs are the split's cost).

### The trial points, plainly

- **Item 2.** The paragraph in item 2: Setting as built says it (`none`, at the machine only); the design's sentence stands;
  the pin is what Setting would lack only for an ordered key.
- **Are the six levels one order?** No. Thin, then shallow, hold less than each middle level and the full copy holds most,
  but follow worlds, recent N months and predicted cut along three axes (worlds, time, the home machine's walk) and two of
  them carry a parameter (which worlds, which N). It is a partial order with a bottom chain, a top and three incomparable
  middle levels. Hence: the key has no order (item 2), the Grant's cap as a minimum of numbers is a stand-in (machine-19),
  and the numbers 1 to 6 are names in the page's list.
- **What a second machine costs in signed acts.** 10 before it holds a first row (J3): 7 at the rooting (first act,
  admission, first Grants with the first machine's line, owner key, recovery root, the first machine's profile, the Setting
  batch with its level) and 3 at the pairing (`machine.paired`, the give of `machine.hold`, its level), 11 when the link
  carries the owner's answer. Why, as a number the owner can weigh: one kind per act and one notion per kind put a floor of
  one act per notion whose part changes, 5 at the rooting and 3 at the pairing, 8 in all; the 2 above it are People's three
  kinds at the rooting. This is the price of the log's split (seam 3), paid in signatures and in 2 log rows per act.

### Invariants not tested here (second pass)

- That the record follows the Setting on a real vault: the Gate must call `follow_setting` after each Setting and Machine
  fold step. Tested here with Setting's own `fold_act` and `projection`.
- MA-2 for `machine.job_ended` across two real machines: tested with two fold orders in one process.
- The one machine with Line and Run: tested here (`is_in`, `home`, `everyone_in`, `show_link`, the end at the rooting);
  Line's and Run's own tests are unchanged.
- That Machine's and Replica's residence tables agree: Replica sits above Machine; the Gate can compare them.

### Size (second pass)

- Code: 2,076 lines (`lib.rs` 535, `acts.rs` 661, `pairing.rs` 320, `settings.rs` 295, `rows.rs` 89, `removal.rs` 88,
  `answers.rs` 56, `naming.rs` 32), 410 more than the first pass. Tests: 1,092 lines (`tests.rs` 716, harness made visible
  to the new file; `tests_second_pass.rs` 376), 31 tests (21 + 10), all passing.
- Last `nice -n 10 cargo check -p core-machine` after a touch of `lib.rs`: 4.9 s (cargo's count; 11 s wall). Last
  `nice -n 10 cargo test -p core-machine` after a touch: 4.7 s wall, the 31 tests in 0.22 s. No warning.
- Outside crates added: none. Lifted: nothing.

# The first pass (wave 2)

Unchanged below, except where the second pass says a point changed (machine-7, 9, 10, 14, 15).

Job core-trial-build, wave w2, Sun 29 Nov 2026. Builder: Claude Opus 5.5. Copy: `build/w2/machine/core`, crate `crates/machine/`.

### Built

- **The fixed surface is kept** (`MachineId`, `MachineClass`, `Residence`, `MachineStanding`, `MachineRecord`, `MachinePart` with
  `record`, `is_in`, `home`, `admit`, `remove`, `set_home`, `everyone_in`). `MachinePart` gained private fields: the acts behind
  each record (the act that started and the act that ended its standing, as vault's NOTES ask, vault-10), every answer about
  the machine, the pairing links used, the act of the home pick, the namings for agents. A machine's id is made from its key
  (`MachineId::of_key`): one key names one machine for good, so a removed key never pairs again.
- **Table 1.9 as `MACHINE_LIFE`** (states new, paired, held, answered, conflict = "two different profiles at one revision",
  removed; 19 rows, 8 of the table and 11 it lacks, TRIAL[machine-1]). Every change of state passes `go`. The state is DERIVED
  from the set of answers and what each act saw (`MachinePart::state`), so it is the same in every order of folding.
  `INVARIANTS`: MA-1 to MA-5, and GR-8 as far as Machine carries it.
- **Pairing** (`pairing.rs`). `show_link` writes the waiting link row on the machine that is in (the owner's yes through
  `call`; the challenge handed in). `ChallengeBoundPin` is what the joining machine receives: `core_vault::checkpoint::PairingPin`
  (vault id, checkpoint, eligible roots, quorum) with the link's challenge. `answer_pin` is the joining machine's side: its key
  and its signature over the link, the challenge, the pin's fingerprint and the key. `redeem` (on the showing machine only)
  checks it, removes the link row in the same batch expecting it exactly as read (MA-5), and gives the drafts the Gate signs with
  the Owner's key and folds in that commit: `machine.paired`, **Grant's give with `HolderKind::Machine`** (`pairing_give`, powers
  `PAIRING_GIVES` = `machine.hold` only, no role, no line maximum), and the owner's answer when the link carried one.
  `check_pairing_give` is MA-4 as a check. `PAIRING_DOES_NOT_GIVE` says in data what pairing never gives: running work, a
  class, the home machine, a naming for an agent, spending on a line, any other power. `check_own_pairing` is the joining
  machine's check of the `machine.paired` act that arrives.
- **Machine's kinds of signed act** (`acts.rs`, `ACT_KINDS`, 9): `machine.first_machine` (the rooting commit's machine, signed by
  the root key; on our host only class hosted), `machine.paired`, `machine.profile` (answer, change of class, settle; signed by an
  Owner, or carried by the machine itself or our host and then held), `machine.answer_confirmed`, `machine.answer_dropped`,
  `machine.removed`, `machine.home_picked`, `machine.restored_copy_joined`, `machine.agent_named`. `fold_act(part, act, &Handed)`;
  a refused act leaves the part unchanged. `Handed` follows People's form: Vault's rooting, People's and Grant's parts at the
  act's parents (Machine sits above both, so it asks them who signed and whether that person is an Owner), the whole log's
  `Ancestry`, Grant's judgement of the named power as `core_people::Power`, Replica's "the signer's copy has joined".
- **Profile rows as a view** (`rows.rs`): `rewrite_rows(view, part, vault_place)` puts one `machine.machine` row per machine where
  it differs, expecting each as seen; `machine_row`, `read_machine_row`. No `part_from_rows`: with no root there is no profile.
- **The two Settings on a machine** (`settings.rs`): `machine.residence` and `machine.home_pick`, declared with
  `core_setting::KeyDecl` at `PlaceKind::Machine` (`setting_keys()`). `ResidenceLevel` (thin 1 to full copy 6, shallow the
  default). The pure checks: `residence_within_grant` (a full copy needs a Grant on the whole vault; any other level a Grant to
  hold anything; none with no Grant), `residence_ceiling`, `residence_in_force` (the Setting's value capped by the Grant;
  unreadable reads as thin). The home pick: Machine checks the machine is in, answered, and its Grant reaches the whole vault;
  `home_candidate` is the value Replica needs at the hand-over; `home_pick_value` is the Setting's value from the part.
- **A temporary machine**: a link with `TemporaryUse { job, cutoff }`; its Grant is `GrantKind::ComputePermit { ends: cutoff }`
  (TRIAL[machine-7]); it may give itself up (`machine.removed`, reason `GaveUp`).
- **GR-8** (`naming.rs`): `machine.agent_named` (by an Owner or a holder of `machine.name_agent`; a move act ends the naming it
  moves from) and `agent_reach(part, people, rooting, default, actor, machine) -> Acts | Proposes`, the value the Gate hands to
  the judgement (ARCH-0093 1.6: where the answer is no, "the agent's reach on that machine is 'propose'"). A human needs no naming;
  with no root every agent is named by definition; a removed machine names nobody. Since 29 Dec 2026 (the owner's ask: work that
  moves between his machines, a backup that takes over) `default` is the vault's risky Setting `machine.agent_reach_default`
  (`settings::agent_reach_default`): `any_admitted_machine`, the default, lets an agent act on every machine that is in;
  `named_only` keeps the naming, and a rooted vault whose only machine in is the one asked about counts it as named for every
  agent. Any other word is refused (`machine.agent_reach_default_unknown`); what does not read reads as `named_only`.
- **The removal**: `removal_drafts` gives the removal and a take-back of every standing Grant of the machine, for one commit;
  `holder_stands` says a machine holder counts only while it is in. `MachinePart::stood_at` is the standing of a machine at an
  act (VA-11), for People's `signer_is_machine`.
- `kinds()` (both stay on one machine, `over_live: NotImaged`), `words()` (30), `purposes()`, `powers`.
- Tests: 21, all passing, named after MA-1 to MA-5 and GR-8, plus the held answer, the first machine on our host, no root, the
  removal's take-backs, the temporary machine, the full copy's cap, the two Settings, the home pick, a restored copy, standing at
  an act, the joining machine's check, the rows, the declarations.

### Not built as designed

- **TRIAL[machine-1]** Table 1.9 (step 3) lacks rows the fold needs: the rooting commit's machine (start A or B item 3, step 2
  4.5) has no pairing; a restored copy's join is named in 1.9's head but has no row; an Owner's answer over a held one; dropping
  one of two held answers; the moves INTO "two profiles at one revision" (the state exists, nothing leads to it); removing a
  machine that has no class (paired, held, or in conflict). All added as rows.
- **TRIAL[machine-2]** "let it drop ... nothing, and the machine stays paired": a folded state changes only by a signed act, so
  writing nothing leaves the held answer confirmable for ever. Built as the act `machine.answer_dropped`, by an Owner.
- **TRIAL[machine-3]** On a hosted vault before the owner holds a key, our host signs the owner's yes to a pairing ("owning rides
  sign-in"). The frame does not say for whom our host signed (people-11). Built: our host's pairing counts only while People
  says no owner key was ever bound; our host's answers about a machine are carried, so held.
- **TRIAL[machine-4]** Table 1.9: "remove: an Owner". A temporary machine must be able to leave at the end of its job without
  an Owner at hand. Built: the machine may also sign its own removal (reason `GaveUp`), a restriction only.
- **TRIAL[machine-5]** Two picks of the home machine made apart: step 3 (RP-9) says two can act until they meet, not which pick
  stands after. Built: the later in the fold's order, the same on every machine.
- **TRIAL[machine-6]** ARCH-0093 1.6 names a machine for an agent "by the spawn that started it there". No notion declares a spawn
  as a signed act. Built: the spawn's commit carries `machine.agent_named`, signed by the spawner.
- **TRIAL[machine-7]** DESIGN.md 3.4: "a Machine whose Grant ends with its job". Grant's kinds end only by time, none by an event.
  Built: the compute permit ending at the job's cutoff; an earlier end needs a take-back by a person. C65 puts that permit in
  the compute pack (grant-6), so if C65 stands no kind of the core fits.
- **TRIAL[machine-8]** VA-11 needs every end of a standing in the whole log. `stood_at` sees only the ends folded before the act;
  a removal that is concurrent with a machine's act but later in the fold's order is not seen. `Ancestry` holds each act's kind
  and signer, not which machine a removal ends. The Gate must refold, or Vault's ancestry must carry that.
- **TRIAL[machine-9]** The fixed `Residence` comment says 6 is the predicted level; CROSS-ARCH-0024 `#my-network` lists full copy
  last. Built: 6 is the full copy. Also the six levels are not one order of "how much": follow worlds and recent N months cut
  along two axes, recent N months carries its N, and predicted is chosen by the home machine.
- **TRIAL[machine-10]** The fixed `MachineRecord` has `class` with no "no class" (a paired, held or conflicting machine has none,
  MA-3), and `residence`, which the design makes a Setting. Built: the record's class follows the answer in force and is
  `Rented` before any; `class_in_force` is the reader; the record's residence stays the default.
- **TRIAL[machine-11]** The challenge-bound pin. Vault's `PairingPin` has no challenge and nobody signs it; a joining machine has
  no anchor to check a pin by, so the pin's trust rests on the channel the link was shown on. Built: the joining machine signs
  the pin's fingerprint with the challenge and its key; every machine checks that signature in the fold; the joining machine
  checks the arriving act with `check_own_pairing`. What the frame lacks: one act carries one signature, so the machine's proof
  rides in the payload (vault-13); `core_vault::log::pin` stores only the vault id, so the joining machine has no row to keep
  the checkpoint and quorum until the log arrives; the machine's encryption key of the profile (OF-570) has no format in Secret.
- **TRIAL[machine-12]** A row of the whole vault has no `Place` (grant-2, vault-7); the Gate hands in `vault_place`.
- **TRIAL[machine-13]** Step 2 says the home pick is a Setting on a machine; step 3 1.13 says "the pick, a signed act of
  Machine's kind". A Setting has no rule that one machine only is true (a rule across slots, setting's first trial point). Built:
  `machine.home_picked` carries the pick; the key `machine.home_pick` is its read side, written on each machine from its own fold
  (`sync: install`).
- **TRIAL[machine-14]** The main finding on Settings at a machine. For a key with an order, `value_in_force` starts at the vault's
  accepted default and meets every row below, so a value at a machine can only be STRICTER than the default: "full copy" on one
  machine reads as shallow, and the pick "true" reads as false (tested). Built: both keys with no order (the machine's row
  decides), and the cap is Machine's check against the Grant. The cost: with no order no change is a safe move, so every change
  of a residence needs a holder, and two different values made apart conflict.
- **TRIAL[machine-15]** Machine sits above Grant, Grant's holder may be a machine, and Grant cannot see Machine (grant-1). So a
  removal does not end the machine's Grants: the Owner who removes signs the take-backs in the same commit (`removal_drafts`).
  A machine that gives itself up cannot sign them (its key is no person's), so until an Owner does, the Gate must ask
  `holder_stands` before every judgement of a machine actor.
- **TRIAL[machine-16]** A restored copy that joins through a machine is admitted by a machine's key, which cannot sign Grant's give.
  The copy holds nothing until an Owner gives it a Grant.
- **Not marked, smaller.** "Its owner keys, if any, are retired apart" (table 1.9 remove) is not built: Machine does not know
  which owner keys sat on a machine (People's). The identity hub's other poisons (a key two machines share, a second install key
  for one machine) are refused at pairing; a revision's list of seen world edits and the stale-roster window are not built.
  Our host's key answers only for the first hosted machine; the docs' "a custodial key provisions a bootstrap node" is otherwise
  held, not answered.

### Open questions and choices marked

`CHOICE[C7]` (step 2, 16: each notion rules its own kinds; the Gate folds), `CHOICE[C38]` (step 1, 15: pairing and trust in Machine,
copies in Replica), `CHOICE[C41]` (step 1, 18: a temporary machine), `CHOICE[C49]` (step 2, 35: the first machine in the rooting
commit), `CHOICE[C53]` (step 3, 6: a pairing link names its only machine). No OPEN mark: none of S1-Q1 to S3-Q2 or step 0's points
changes this crate; B2-01 (whether a compute permit must always end) touches TRIAL[machine-7].

### Invariants not tested here

- MA-2 across two real machines: tested here with two fold orders in one process. A removal concurrent with the machine's own act
  and later in the fold's order (machine-8) is the Gate's refold.
- MA-5 between machines: that the link row never travels is its kind's travel class (Store, Replica); tested here: another
  machine's id is refused, two redeems from one view leave one stale, a used link is refused in the log.
- MA-1 "in one commit" with the give and the link's removal: the Gate signs and folds `redeem`'s drafts with its batch.
- MA-4 in full: that Run claims no work for a machine pairing alone admitted is Run's and the compute pack's; tested here: the
  pairing Grant gives `machine.hold` and nothing else.
- GR-8 in the judgement: the Gate must call `agent_reach` and treat `Proposes`; tested here: the value.

### Lifted

Nothing. Read as the specification: the identity hub `#machine-profile-built` (what an entry binds, who may sign, the merge,
"poison is derived, never stored"), ARCH-0085 2.4 and 2.6, ARCH-0093 1.6, CROSS-ARCH-0024 `#my-network`.

### For the lead

- The Gate folds Machine's acts with `Handed`: the rooting, People's and Grant's parts at the act's parents, the whole log's
  `Ancestry`, `power` (Grant's judgement of `machine.name_agent` for `machine.agent_named`), `signer_joined` (Replica's). It fills
  People's `signer_is_machine` with `MachinePart::stood_at`.
- Pairing: `show_link` through `call` by an Owner, with a challenge the Gate makes; `redeem` on the showing machine; sign the
  drafts with an Owner's key held there and fold them in the same commit; then `rewrite_rows`. Grant's give needs a PERSON's
  signer, so the owner's key must be on the showing machine (or our host on a hosted vault with no owner key).
- The joining machine must keep the whole `ChallengeBoundPin` until the log arrives (no row holds it), then run
  `core_vault::checkpoint::check_first_act`, `check_checkpoint` and `check_own_pairing`.
- Removal: `removal_drafts` signed by the removing Owner in one commit; `holder_stands` before judging a machine actor; People's
  key removals for owner keys on that machine.
- Settings: put `settings::setting_keys()` in the key table. Write `machine.home_pick` from `home_pick_value` on each machine
  after a pick and refuse a `set` of it by any other path (Setting has no `set_by` yet). Check `residence_within_grant` before a
  `set` of `machine.residence`; Replica reads `residence_in_force`.
- Replica: `MachinePart::home()` is the owner's PICK; the machine that serves as the home now (after "adopted") is Replica's.
  `home_candidate` is its input.
- Fixed surface: `MachineRecord.class` and `.residence` (machine-10); the `Residence` comment (machine-9); `admit`, `remove` and
  `set_home` skip every rule (harmless while only the Gate's fold makes the part).
- Outside crates added: none.

### Left to build

- The machine's encryption key in the profile (needs Secret's hybrid format, OF-570).
- The retirement of owner keys held on a removed machine (with People).
- A naming's end other than a move or the machine's removal (no design text for it).

### Size

- Code: 1,666 lines (`lib.rs` 434, `acts.rs` 621, `pairing.rs` 320, `rows.rs` 89, `settings.rs` 170, `naming.rs` 32). Tests: 716
  lines (`tests.rs`), 21 tests.
- Last `nice -n 10 cargo check -p core-machine`: 0.42 s (after a touch; the first check of the copy took about 15 s). Last
  `nice -n 10 cargo test -p core-machine`: 1.05 s, 21 tests in 0.11 s.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A pairing link admits only one machine in the log. Guard: `tests::a_pairing_link_admits_no_second_machine_in_the_log`. Break: in `src/acts.rs`, `paired`, `if p.used_links.contains(&x.link) {` becomes `if false && p.used_links.contains(&x.link) {`.
- **read/write beyond grant**: Only an Owner, or a person the home-pick Setting lets, picks the home machine; machine and host keys never do. Guard: `tests_second_run::a_machine_key_and_our_hosts_key_never_pick_the_home`. Break: in `src/acts.rs`, `home_picked`, `Signer::Person(_) if h.home_pick_allowed => {}` becomes `Signer::Person(_) if h.home_pick_allowed => {} Signer::Machine(_) => {} Signer::OurHost => {}`.
- **read/write beyond grant**: a removed machine's key never pairs again; removal is final. Guard: `tests::ma_2_removal_is_final_whichever_branch_wins`. Break: in `src/acts.rs`, `require_new_key`, `return if r.standing == MachineStanding::Removed { refuse(words::REMOVED, "this machine was removed, for good") } else { refuse(words::KNOWN_KEY, "a machine joins once: this key is already a machine of the vault") };` becomes `if r.standing == MachineStanding::Removed { return Ok(id); } return refuse(words::KNOWN_KEY, "a machine joins once: this key is already a machine of the vault");`.
- **read/write beyond grant**: A machine's own key makes generation 1 active and no later generation without the Owner's yes. Guard: `tests_key_records_second_run::a_machines_own_key_makes_no_later_generation_active`. Break: in `src/key_records.rs`, `activated`, `if stated.recipient.role == RecipientRole::Machine && stated.generation != 1 && !h.signer_acts_as_owner {` becomes `if false && stated.recipient.role == RecipientRole::Machine && stated.generation != 1 && !h.signer_acts_as_owner {`.
- **read/write beyond grant**: A proved removal end reaches every act it had not seen, whichever branch wins. Guard: `tests::a_proved_removal_end_reaches_a_concurrent_act_of_the_removed_machine`. Break: in `src/lib.rs`, `stood_for`, `if self.ends_held(machine).any(|end| ancestry.reaches(end, act)) {` becomes `if false && self.ends_held(machine).any(|end| ancestry.reaches(end, act)) {`.
- **read/write beyond grant**: a conflict is settled only by an act that saw both answers. Guard: `merge::tests::answers_made_apart_that_say_otherwise_leave_no_role_until_one_saw_both_whatever_their_revisions`. Break: in `src/merge.rs`, `derive`, `let settled = |a: &Answer, b: &Answer| live.iter().any(|c| c.saw.contains(&a.act) && c.saw.contains(&b.act));` becomes `let settled = |a: &Answer, b: &Answer| live.iter().any(|c| c.saw.contains(&a.act) || c.saw.contains(&b.act));`.
- **read/write beyond grant**: two different profiles at one revision leave the machine with no role until a later act that saw both. Guard: `merge::tests::answers_made_apart_that_say_otherwise_leave_no_role_until_one_saw_both_whatever_their_revisions`. Break: in `src/merge.rs`, `derive`, `.any(|(i, a)| live[i + 1..].iter().any(|b| a.apart_from(b) && a.says() != b.says() && !settled(a, b)));` becomes `.any(|(i, a)| live[i + 1..].iter().any(|b| a.apart_from(b) && false && a.says() != b.says() && !settled(a, b)));`.
- **read/write beyond grant**: A pairing link is admitted only on the machine that showed it. Guard: `tests::a_pairing_link_is_admitted_only_on_the_machine_that_showed_it`. Break: in `src/pairing.rs`, `redeem_at`, `if link.shown_on != this_machine {` becomes `if false && link.shown_on != this_machine {`.
- **read/write beyond grant**: Pairing alone gives a machine only machine.hold, never work power such as memory.write. Guard: `tests::pairing_alone_gives_a_machine_only_the_power_to_hold`. Break: in `src/pairing.rs`, `pub const PAIRING_GIVES: &[Name] = &[powers::HOLD];` becomes `pub const PAIRING_GIVES: &[Name] = &[powers::HOLD, Name::new("memory.write")];`.
- **read/write beyond grant**: pairing alone gives no role and no work powers. Guard: `tests::ma_4_pairing_alone_never_makes_a_machine_run_work`. Break: in `src/pairing.rs`, `pairing_give`, `role: None,` becomes `role: Some(Name::new("member")),`.
- **sole-copy data lost**: A capsule release proves it opens the capsule only by key records the release itself saw stated. Guard: `tests_capsule_names::a_release_proves_it_opens_a_capsule_only_by_the_key_records_it_saw_stated`. Break: in `src/key_records.rs`, `released_by_capsule`, `let stated_seen = |r: &KeyRecordId| p.key_records.slot_of(r).filter(|(_, facts)| facts.published.get(r).is_some_and(|(_, by)| by.iter().any(seen)));` becomes `let stated_seen = |r: &KeyRecordId| p.key_records.slot_of(r).filter(|(_, facts)| facts.published.contains_key(r));`.
- **sole-copy data lost**: A retired record still opens what a live capsule sealed apart still names, until it is wrapped again. Guard: `tests_key_records_second_run::a_retired_record_opens_what_a_live_capsule_still_names`. Break: in `src/key_records.rs`, `opens`, `KeyRecordState::Retired => live.records.contains(&self.id),` becomes `KeyRecordState::Retired => false,`.
- **owner locked out**: A machine's stated receiving key is generation 1 and is never replaced by another statement. Guard: `tests_one_name_and_ends::a_machine_never_replaces_its_stated_receiving_key`. Break: in `src/key_records.rs`, `first_generation`, `if p.key_records.slots.get(&slot).is_some_and(saw_another) {` becomes `if false && p.key_records.slots.get(&slot).is_some_and(saw_another) {`.

## Trial points audited for Wave 0 strict marks gate

- **TRIAL[join-ends]** `core/core-machine/src/lib.rs:747`: helper kept for `core-gate-read`'s two machine-signer callers until they pass `ActId` to `stood_for`.
- **TRIAL[join-people-answer]** `core/core-machine/src/acts.rs:328`: until Gate supplies People's answer, `NotAsked` reads People's part directly for host pairing (`machine-3`).
- **TRIAL[machine-21]** `core/core-machine/src/acts.rs:241`: receiving key rides a separate act so existing signed payload bytes stay unchanged until named-field payloads land.
