# core-gate, final join, part B: `open`, `receive`, the tables, Machine's and Replica's verbs, walk items 3, 4, 8, 9

Builder: Claude Opus 5.5, wave 6, Sun 29 Nov 2026. Copy: `build/w6/join-b/core`. Files changed: `open.rs`, `open/tests.rs`,
new `open/bring_in.rs`, `receive.rs`, `tables.rs`, `core_body/machine.rs`, `core_body/replica.rs`, `walk/item_04_machines.rs`,
`walk/item_08_settings_and_schedule.rs`, `walk/item_09_export_import.rs`, new `walk/bench_b.rs` (declared from item 4 with
`#[path = "bench_b.rs"] pub(super) mod bench_b;`). `walk/item_03_projects.rs`, `verbs.rs`, `fold.rs`, `folded.rs`: read, unchanged.
Nothing else in the copy was changed.

## The walk's table for items 3, 4, 8 and 9, as it stands now

Every test goes through `Gate::open`, `call`, `tick`, `receive` (`exchange_until_quiet` over `MemoryPort`), and the joining
copy's own steps `Gate::answer_pairing` (J3), `Gate::mark_full_copy` and `Gate::bring_in_archive` (join B). No row by hand.

| # | Sentence | Result | Kind | Blocking place | Reason, in one line |
|---|---|---|---|---|---|
| 3.1 to 3.6 | Start a project in a project; its lead (nobody, either kind); its board; people in it; a goal or none | PASSES | | | re-walked, unchanged (start C and the rooted vault) |
| 4.1 | Pair a machine on the owner's yes (a link that carries it) | PASSES | | | B's own Gate answers the pin, keeps it, and names itself by the key A paired |
| 4.2 | (the pairing) the machine's Grant and the owner's answer in its one commit | PASSES | | | the redeem's receipt lists 3 acts, all in the log, all counted (J3's door) |
| 4.3 | Pair on the owner's yes given later | PASSES | | | new verb `machine.answer` (Machine's `machine.profile`); also a change of role; B folds the same |
| 4.4 | set how much it holds | PASSES | | | `machine.set_residence` is Setting's signed act in a rooted vault; shallow B gets no content, full B gets A's |
| 4.5 | pick the home machine | PASSES | | | B, paired and full, picked; B knows it after the exchange; nothing by hand |
| 4.6 | pick the home machine as `open` made the vault | PASSES | | | the first machine (J3's rooting gives it the Grant and the level) |
| 4.7 | keep the copies in step through the base host's one driver | PASSES | | | B joined, holds the whole log, its fold is A's part by part; a later change on A arrives |
| 4.8 | hand the home over | IGNORED | JOIN, GAP | `call/hands.rs` `Step::HandOverHome`; `kinds.rs` receipts x `judge_full_copy`; `core_secret` | the route still refuses; behind it B's mark is judged not full (receipts of arrivals, jb-5) and B has no key to open the image (jb-3) |
| 8.1 to 8.5 | Read, list, change every Setting; keep what is due; fire it once | PASSES | | | re-walked, unchanged |
| 8.6 | fire it once on one machine (of two) | PASSES | | | two machines holding the vault: an ask's rung wait (A's row) fires once on A; a home-only pack job fires on A once per occurrence, never on B |
| 9.1 | Take the whole vault out in an open form, from a full copy, with the rows of packs not installed and a list of anything missing | PASSES | | | the removed pack's row in `kinds/walknote.note.jsonl`; the manifest's `missing` names the kept secret; it verifies; the Owner's export needs no ask |
| 9.2 | take one in | PASSES | | | into an empty `Start::Joining` store, by `Gate::bring_in_archive`: the owner proved against the archive's own log; restored, not joined |

Rows walked first by join B (each a test; not in the counts below):

| # | Sentence | Result | Kind | Blocking place | Reason, in one line |
|---|---|---|---|---|---|
| 4.1-B | Pair a machine on the owner's yes in a hosted vault (start B) | IGNORED | JOIN, DESIGN | `call/sign.rs` `signer_for` | the Gate signs no act for the signed-in Owner (`gate.no_key_here`): no pairing, no owner key (jb-9) |
| 8.6-b | (fire once on one machine) after the home machine changes | IGNORED | JOIN | `commit/receipt.rs` `receipt_id` x `tick.rs` `land` x `kinds.rs` | arming on the new home mended (jb-7); B's answer to the Schedule then collides with A's travelled receipt, `gate.stale` (jb-8) |
| 9.1-b | the Owner's own export is held back by no policy row | IGNORED | DESIGN, JOIN | `judge.rs` (`owner_own: None`) x `core_checkin::decide` | an "always ask" row of his own holds his export (jb-6) |

Not sentences, ignored with their diagnosis: 9.2 through `call` (`people.key_not_bound` on an empty store, jb-11); the home
machine's half of the hand-over through `hand_over_step` (`replica.not_a_full_copy` on `gate.receipt`, jb-5); the open timing
(a measurement, run by hand).

## The counts

- Before (NOTES-WALK, items 3, 4, 8, 9): **14 of 22 pass, 8 ignored** (3: 6/6; 4: 3/8; 8: 5/6; 9: 0/2), with 4.4, 4.5 and
  item 9's setup walked only by hand.
- After: **21 of 22 pass, 1 ignored** (3: 6/6; 4: 7/8; 8: 6/6; 9: 2/2). Nothing is walked by hand any more: the by-hand Grants
  to hold and residences are gone (`hold_by_hand` removed). 9.2 passes through a step beside `call` (jb-11).
- The crate: before **287 pass, 32 ignored**; after **301 pass, 0 fail, 31 ignored** (three runs, keys random each time). In my
  files: 8 ignored walk tests before; 6 now plus the timing test. 13 new tests.

## Mends, one line each

1. `machine.answer` (core_body/machine.rs): the owner's answer given later, a change of role, a settling; Machine's signed
   `machine.profile` at a revision above every answer folded (4.3).
2. `machine.set_residence` in a rooted vault answers Setting's own signed act `setting.set` for the machine's slot, seeing the
   slot's heads, so the level travels (J3's j3-4; 4.4); with no root it is Setting's row as before.
3. The walk pairs B through `Gate::answer_pairing` (`bench_b::pair_through_the_entries`); the walk's first way is kept for items
   6 and GA (B as a caller only) and its fault is a finding test (jb-2); 4.2, 4.6 un-ignored (J3 had mended them).
4. The hand-over's input form `HandOverArgs { to, mark }`, the mark's source `Gate::mark_full_copy` (Replica's mark signed with
   this machine's own key), and the route's step `hand_over_step` (this machine's key from Machine's record; the image under
   this copy's file key) (j1-11, Gate's side).
5. `fullness_here`: proved full when no other machine is in, or when this machine serves as the home (`home_work_allowed`)
   (j1-7, Gate's side; jb-4).
6. `Gate::bring_in_archive` (`open/bring_in.rs`): the owner's archive into an empty store, the owner proved against the
   archive's own log (laid over the store and folded), one commit through the door, rows with their first stamps (9.2).
7. `receive` arms the jobs in force when an arriving pick makes this machine the home (`open::arm_jobs_here`, receipt verb
   `gate.home_jobs_armed`) (jb-7).
8. `tables.rs`: the core's three deadline jobs declared "may be taken again", the way back waking a stopped vault, as `tick`
   runs them (NOTES-J2's list).
9. 9.1 reads the open form as it is (the key in hex in the kind's file, the `missing` list in the manifest).

## What remains (`rg 'TRIAL\[gate-jb'`)

- **TRIAL[gate-jb-1]** (Setting, part A). `machine.set_residence` writes Setting's act for ANOTHER machine's slot. Setting's
  fold (`core_setting::slot::fold_act`) has no rule on whose slot; the one place that refuses it is part A's `setting.set`,
  `core_body/setting.rs` `slot_fits`, line 126: `SettingPlace::Machine(id) => *id == facts.machine` (`gate.outside_the_place`).
  So Machine's verb is the one door to a machine's level. Design: say who may set a machine's slot.
- **TRIAL[gate-jb-2]** (Machine, `open`). The walk's first pairing still shows a fault: B's host answers with Machine's public
  `core_machine::pairing::answer_pin`, A redeems it and counts B in, B's Gate never learns it was paired (storage id, no pin),
  and every unit A sends it is refused (`vault.not_rooted`, `replica.sender_removed`). And `Gate::answer_pairing` always makes
  a new key: a key the host made for the machine before `open` is never used. Mend: the joining copy's Gate as the one door
  (`answer_pin` for the Gate only), or `answer_pairing` taking a key the keystore holds.
- **TRIAL[gate-jb-3]** (Secret). The new home cannot adopt: the image is sealed under a `FileKey` of the old home's keystore,
  whose bytes never leave it, and Secret has no function that wraps a file key for another machine's public key or agrees one
  with it (wanted: `Keystore::wrap_file_key_for(&FileKey, &PublicKey) -> Envelope`, `Keystore::unwrap_file_key(&Envelope)`;
  the keys are signing keys). Replica's `copies::adopt` takes the `FileKey` that sealed the image.
- **TRIAL[gate-jb-4]** (Replica). A copy that is not the home cannot prove itself full: Replica proves fullness only by the
  home's `judge_full_copy` of that copy's mark. Its export says "not proved" and still goes out.
- **TRIAL[gate-jb-5]** (the lead's `kinds.rs`, G5's `commit/receipt.rs`). Two copies in step differ in what the vault holds only
  by their receipts of arrivals (tested: without receipts whose end is `Received` both hold the same receipts), so
  `judge_full_copy` refuses every copy that has taken anything in. The lines: in `kinds.rs`
  `pub const TABLE_RECEIPT_OF_ARRIVAL: Name = Name::new("gate.receipt_of_arrival");`, the same for `KIND_RECEIPT_OF_ARRIVAL`, and
  in `kinds()` `KindDecl::new(KIND_RECEIPT_OF_ARRIVAL, TABLE_RECEIPT_OF_ARRIVAL, Shape::Table).stays_on_one_machine("a machine's own
  record of what it took in from a peer (g7r-13)")`; in `commit/receipt.rs` `receipt_key` the receipt of a plan whose end is
  `ReceiptEnd::Received` under that table. In `types.rs` `Origin`: `/// Units that arrived from a peer through receive (g7r-2).
  Arrival { from: core_machine::MachineId },`; then `receive.rs` `header()` sets `origin: Origin::Arrival { from: cx.from }`
  (one line of mine, at the merge).
- **TRIAL[gate-jb-6]** (design; `judge.rs` x Check-in). The Owner's "always ask" row for his reversible work holds his own export:
  `replica.export` is of that class and reaches no guarded effect; Check-in's `OwnerOwnAct::OwnExport` skips only the guarded
  ask (`decide.rs`, `SecretsOutInBulk`), and `judge.rs` (line 569) builds every `core_checkin::Act` with `owner_own: None`, so
  even that is never handed. Step 3, 1.13: "never held back from him".
- **TRIAL[gate-jb-7]** (mended, with a departure). The arming of a job wanted once in the vault on the machine an arriving pick
  makes the home is the commit after the acts' commit of the same `receive`, not that commit; the old home's row is never
  disarmed (Run refuses its claim). The same pick made by `call` on the new home itself arms nothing (`call.rs`, not mine).
- **TRIAL[gate-jb-8]** (G5's `commit/receipt.rs`, `tick.rs`, `kinds.rs`). A receipt's id is (call, end, this machine's commit
  number) and names no machine; a core commit's call (`tick.rs` `land`) is (verb, subject, commit number), and the answer to the
  Schedule's subject is the due row's key, which every machine shares; receipts travel. So B's commit collides with A's
  travelled receipt, `gate.stale`, the due row stays started and the job never fires on B again. Mend: the machine in
  `receipt_id` (and in `land`'s call).
- **TRIAL[gate-jb-9]** (`call/sign.rs`; Machine, Grant, People; design). Start B: `call` signs an act only with a key that
  speaks for the actor (`signer_for`), our host's key speaks for no person, so the redeem and the Owner's first key's
  enrolment are refused `gate.no_key_here` before any fold. Behind it Grant refuses our host as a give's signer
  (`grant.signer_unknown`), while Machine lets our host sign a pairing (machine-3). J3's j3-13 is so: a hosted vault pairs no
  machine, and nothing gives its Owner a key.
- **TRIAL[gate-jb-10]** (Project; design). Start B's root project cannot be sealed by the rooting with our host's key: tried
  (`open/tests.rs`), Project's `seal` refuses `project.key_not_signers` (`core_project::fold::signer_of`: the key must speak for
  the person the seal names). Not changed in `open/rooting.rs`. Mend: a seal our host may make for a hosted vault, or a root
  born signed (project-2).
- **TRIAL[gate-jb-11]** (`judge.rs`). On an empty store `call` proves nobody (`people.key_not_bound`), so `replica.import` through
  `call` cannot run; the proof against the archive's own log is built beside `call` (`Gate::bring_in_archive`). An archive with
  secrets or files is refused there as in the route (gate-j1-9); none can be taken out with secrets (gate-j1-8: Secret has no
  door that opens the owner's values for an archive, wanted beside `custody::reveal`).
- Carried over, not mended: gate-j3-14 (rows this machine's own reach writes on arrival are stamped as the sender's);
  gate-g7r-4, g7r-6, g7r-7, g7r-9 to g7r-11; gate-j1-10 (which file key seals an image: `call/hands.rs`'s choice stands).

## The two numbers of step 5

- **Start B pairing**: refused. `machine.redeem` on a hosted vault is `gate.no_key_here` (with a receipt), and so is the Owner's
  first `people.enrol_key`: no signed act can be made for the signed-in Owner of start B through `call` (jb-9).
- **What `open` costs with no checkpoint** (it folds the log from the first act at every open; a folder store, three opens each,
  the least): release: **207 acts 30 ms** (0.145 ms an act), **807 acts 186 ms** (0.230 ms an act: four times the acts, six
  times the time); debug: 207 acts 3.39 s, 807 acts 13.4 s (16.5 ms an act). Test
  `open::tests::open_folds_the_whole_log_at_every_open_and_this_is_what_it_costs` (ignored; run with `--release --ignored`).

## Open questions and choices marked

No new OPEN or CHOICE mark. Kept: `CHOICE[C49]`, `C25`, `OPEN[C-06]` (J3's); C74 (the archive and image not kept).

## Invariants not tested here

- RP-9's second half (the new home does no home work before it adopted): no adopt can run (jb-3, jb-5).
- RP-8 in full through `call` (the route refuses); Replica's judgement is reached directly and refuses (jb-5).
- RP-12 after a bring-in (a restored copy starts nothing that came with the archive): the copy is "restored, not joined"; its
  `tick` is not walked here.
- MA-3 with two different answers at one revision: `machine.answer` makes a higher revision each time on one machine.

## Lifted

Nothing.

## For the lead

- `call/hands.rs` `run`: `Step::HandOverHome => { let (answer, handed) = replica::hand_over_step(gate, read, &cx, input)?; let
  mut body = plain(answer.output, answer.batch, view.shown()); body.after = After::ForHost(handed.image.to_bytes()); Ok(body) }`
  and the route's `after` text; `Step::Export`: `fullness: replica::fullness_here(read)` in place of its inline rule.
- `kinds.rs`, `types.rs`, `commit/receipt.rs`: the lines under jb-5; `commit/receipt.rs` `receipt_id`: the machine (jb-8).
- `judge.rs`: `owner_own: Some(OwnerOwnAct::OwnExport)` for the Owner's own `replica.export` and `export_with_secrets`, and the
  design's answer to jb-6; a proof against an archive's log for `replica.import` on an empty store, or keep `bring_in_archive`.
- `tick.rs`: `pub(crate) mod erase; pub(crate) mod people_jobs;` and `tables.rs` calls `erase_sweep_decl` etc., or tick drops
  them (the crate's three dead-code warnings are these; `tables.rs` now declares the same values).
- `call.rs`: arm the jobs in force when an act made here moves the home to this machine (`open::arm_jobs_here`, jb-7).
- Secret (jb-3), Replica (jb-4), Project (jb-10), Machine (jb-2), Setting (jb-1): as above. Outside crates added: none.

## Size

`wc -l`: `open.rs` 712, `open/bring_in.rs` 116, `receive.rs` 635, `core_body/machine.rs` 312, `core_body/replica.rs` 316; walk:
`bench_b.rs` 226, `item_04_machines.rs` 400, `item_08_settings_and_schedule.rs` 217, `item_09_export_import.rs` 191
(item 3: 138, unchanged). Last `nice -n 10 cargo test -p core-gate` after a touch: about 7 s to build, 15.5 s to run 332 tests.
The release build for the timing: 2 min 05 s (in its own target folder in the copy, removed after).
