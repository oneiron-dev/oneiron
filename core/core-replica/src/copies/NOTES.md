# core-replica, the copies part: notes of the builder (notion 15, Replica)

This is the record of the first pass. What the second pass (wave 4) changed here (marks by strength and RP-3 on every way
back in, first stamps kept, the one residence table in the judge, `Pending` shared) is in `crates/replica/NOTES.md`, part
"Second pass".

Builder: Claude Opus 5.5, Sun 29 Nov 2026. Copy: `build/w2/replica-copies/core`, folder `crates/replica/src/copies/`.
`lib.rs` and its fixed `CopyState` are untouched.

## Built

Every function is pure over a view and answers with values and batches; the caller writes and reads the files.

- **The kinds of copy kept apart** (`mod.rs`): `KindOfCopy` (live peer, saved image, vault archive, sealed copy for a legal
  order) with `way_back_in()` (sync, restore, import, none), and one type each: `SavedImage`, `VaultArchive`,
  `SealedCopyForLegalOrder` (the live peer is the other part's). `WholeView` (every row of a view; see replica-copies-1).
- **The vault archive out** (`archive.rs`, `take_out`): one JSON-lines file per kind (`kinds/<kind>.jsonl`: table, key, kind,
  place, stamp, the body in its open form where an `OpenForms` reader is handed in, else `null` with a note, and always the
  stored bytes as hex); `authority-log.jsonl` (the signed acts in the frame's fold order, each whole as hex); `catalogue.jsonl`
  (every `KindDecl` handed in, the declarations kept for removed packs included); `secrets.jsonl` (the owner's secrets, handed
  in as values by the Gate; custody is never read); `files/<hash>` (attached files handed in); `manifest.json` (every file with
  its plain BLAKE3 hash and size, the kinds with counts and whether declared, the vault id, the storage id, the commit, who,
  `full_copy`, and the list of anything missing: undeclared kinds, attached files not here, secrets not opened, acts held
  aside with what they wait for, "not proved full"), signed by the key handed in. Never held back: what is lacking goes in
  the missing list and the export goes out; it is refused only when there is nothing to sign with (no key handed in) or no
  store (no first commit). The batch writes `replica.archive_taken` (step 3: "Replica's record that an
  archive was taken").
- **The vault archive in** (`bring_in`): verify the whole archive first (`verify_archive`: the manifest's signature; every
  listed file present with its hash and size; no unlisted file; every line reads; every act verifies and matches its id; the
  log's first act fingerprints to the manifest's vault id); a failure lands nothing. Then, for the owner's own archive (its
  signer among the owner keys handed in, and of this copy's vault if it has one), into an empty place only, the steps in the
  order of step 2, 3.2 item 4, each computed over the rows the steps before it put (`pending.rs`): (1) the log through
  `core_vault::log::append_many` (never as raw rows) and the standing Grants (`grant.grant` rows whose state is Standing);
  (2) the rows; (3) plain links (`memory.lineage`); (4) links that need both ends (`memory.edge`: both entities must have
  landed, else retained); (5) a marker `replica.index_owed` per row of an indexed kind; (6) `core_schedule::rebase`; (7) the
  record `replica.brought_back` and the copy's state "restored, not joined". Per kind: `FromOwnArchive::LiveAgain` lands,
  `RetainedNotLive` goes to `replica.retained` (the row whole with its first stamp); a kind declared only in the archive's
  catalogue (a removed pack) uses that declaration; a kind no one declares lands untouched (ST-7 shows it to nobody); derived
  kinds are made again, not landed; custody rows never land (the secrets come back as values for Secret's `put`); an erased
  row never comes back (`core_memory::admit_way_in`, ME-9). An archive from someone else is retained whole (its acts too, as
  rows); `approve_retained` brings the rows into force (a live row stands, an erased row stays out, an act never comes into
  force as a row), `drop_retained` removes them. `BroughtIn` gives the report (what came back, retained, made again, not
  landed, by kind; acts framed and held; the archive's missing list; same install or not), the steps in order, the secrets
  and the attached files.
- **The saved image** (`image.rs`): `seal_image` seals every row of the view except kinds that declare `not_imaged` (unknown
  kinds included) in Secret's envelope format (`FileKey::seal`), with Vault's `CheckpointHeader` for what it covers when the
  vault is rooted and a quorum policy is given. No key can be in an image: no row of a view holds one. `restore_over_live`:
  per kind `content` (the image's row is taken), `live` (the live row stands), `not_imaged` (made again), `refuse` (a row that
  differs, or is in only one of the two, refuses before anything is written; an undeclared kind counts as refuse); acts the
  live log lacks come in through the frame (VA-8); an erased row never comes back; a kind that stays on one machine is taken
  only from an image of this same install (RP-16); a custody row is taken only when the key store holds its keys, stays out
  when they are retired, and the restore fails closed when they are neither (`KeyCustody { held, retired }` handed in).
  `land_into_empty`: the image's rows without the kinds that stay on one machine (the old storage id included) and without
  derived kinds, the log through the frame, markers, rebase, and "restored, not joined". Both give a `RestoreReport` and the
  steps in order.
- **The join** (`join.rs`): the row `replica.copy_state` (`CopyStateRow`: this copy's storage id, joined, the source storage
  id, the record, its own enrolment, how it joined); `copy_state(view) -> CopyState` (no row: joined; no storage id: not
  joined). `may_run(view, WorkOnCopy)` (RP-12, choice 18: reads, receive, pairing, the owner's join act, own drains run;
  claims, sends and holds wait); `may_vouch` (RP-15, second half); `record_own_enrolment`; `join_through_joined_machine`
  (the act verifies, is in the ancestry, has this install's own enrolment among its ancestors, is not signed by a key this
  copy holds, and is signed by a key the Gate holds as a joined machine's); `join_on_owners_word` (an act of the kind
  `replica.no_other_machine_left`, signed by an owner key handed in, naming this copy's storage id). Both write joined and a
  marker `replica.made_current`. `ACT_KINDS`, `CopiesPart`, `fold_act` for the owner's act.
- **The home machine** (`home.rs`): `what_the_vault_holds` (per table of a kind that travels: count and fingerprint of keys,
  kinds, places, bodies), `mark_full_copy` (signed by the machine's key), `judge_full_copy` (the machine is in by
  `MachinePart`, the mark is signed by its recorded key, and it holds every table the judge holds with the same rows),
  `hand_over` (only the home machine, no open hand-over, the judgement, then the record "sealed, not yet adopted" with A's
  signature over the record and the sealed image, which is returned as a value for the Gate to send after the batch lands),
  `adopt` (B checks A's seal, restores the image over its own vault, signs "adopted"; the record becomes "home is B"),
  `cancel_handover`, `pick_another` (home away), `home_work_allowed` (RP-9: the latest hand-over that names the machine
  decides). Nothing here touches a key, the log or the root. Core wave, run 3: a cancel is decided by the next home
  (`offer_leaves`, `take_cancel`, `cancel_taken`; `cancel_handover` alone only while the offer never left); the crate's
  `NOTES.md`, "Core wave, run 3", has the steps.
- **The sealed copy for a legal order** (`legal.rs`): `LegalOrder { order, rows, places }`, `make_sealed_copy` seals exactly
  the rows by key and the rows inside the ordered places, under the hold store's key; the batch writes only
  `replica.legal_copy` (order, count, fingerprint). The type has private fields and no reader: no way back in.
- **Tables of step 3, 1.13** (`life.rs`): `COPY_BACK_LIFE` (a copy brought back, 10 rows), `ARCHIVE_OUT_LIFE` (1 row),
  `HOME_LIFE` (4 rows), and `INVARIANTS` RP-8, RP-9, RP-12, RP-15, RP-16. Every move calls `go` first.
- `kinds()` (six `replica.*` kinds), `words()` (24), `work()` (2), `purposes()` (11), `ACT_KINDS` (1).
- **Tests** (16, all pass): the tables have no faults and the names are declared once; an archive taken out and brought into
  an empty store gives the same rows (the log, the notes, a removed pack's kind, a kind no machine declares, entities, an
  edge; the money kind and the edge without an end retained; the due row counted on from now; index markers owed; restored,
  not joined); a changed byte in any file, a missing file or an extra file lands nothing; an archive from someone else is
  retained until the owner approves (and dropped); the owner's export names what is missing and is never held back; a
  restore over a live vault with a refuse kind that differs writes nothing; content taken, live stands, an erased row never
  comes back, a changed image or a wrong key refused; a restore fails closed when custody is missing (retired: stays out;
  held: comes back); rp_16, rp_12, rp_15, the owner's word, rp_8, rp_9 (with cancel and a pick while the home is away), the
  legal copy, the checkpoint header of a rooted vault's image.

## Not built as designed

- **replica-copies-1** The fixed `core_store::View` reads by key or by table prefix and cannot list its tables. The image, the
  archive, the full-copy mark and the legal copy need every row. Built: `WholeView: View` with `every_row()`, implemented for
  the Store's raw `Snapshot`. A narrowed view (an export by someone else, under that person's Grant) needs its own impl.
- **replica-copies-2** Every row carries a `Place`; Scope has no place for "the whole vault" or "this copy" (as vault-7).
  Built: this part's rows sit at `core_vault::log::log_place()`, so the fix is made in one place.
- **replica-copies-3** DESIGN.md 4.2: each kind has "its open form for export"; `KindDecl.open_form` is only a name. A body is
  postcard bytes of its notion's own type, which is not self-describing (store-14), so Replica cannot write any body in an open
  form. Built: an `OpenForms` reader handed down (a pure function per kind, from the notions and packs), and every line also
  carries the stored bytes as hex, which is what comes back. Without readers the archive is open in its frame and hex in its
  bodies. The design should say who renders a kind's open form and whether the way back in may read the open form (today it
  takes the bytes).
- **replica-copies-4** Step 2, 3.2 item 4: "the markers for what the indexes owe". Memory's fixed index interface owes only the
  vector by marker (`WORK_VECTOR`) and makes other entries from an `IndexDoc` whose text only the kind's notion can read. Built:
  a marker `replica.index_owed` per row of an indexed kind; Memory (or the Gate with the kind's reader) must drain it.
- **replica-copies-5** Trial point "verify who made it". The frame has nothing to verify an archive against: the manifest is no
  signed act, and on an empty store the only fold is the archive's own log, which proves the archive is consistent, not that
  it is the owner's. Built: the manifest is signed by the exporting key; "own" means that key is among the owner keys the Gate
  hands in (the key the acting owner proves now, which the fold calls an owner's), and the vault matches when this copy has one.
  On a hosted vault whose owner holds no key (start B) an archive can never be proved his own: it is retained until he approves.
- **replica-copies-6** "Plain links; links that need both ends" has no declared form: a `KindDecl` cannot say that a kind is a
  link or which ends it needs. Built for Memory's own: `memory.lineage` as plain links, `memory.edge` needing both entities. A
  pack's link kind lands with the rows.
- **replica-copies-7** "Seal with `core_secret` envelopes": Secret's only public seal is `FileKey::seal(piece, ..)` under the
  purpose of a store file. Built: images and legal copies sealed with a `FileKey` handed in, piece 0. Secret should give an image
  its own purpose (and a key kept for images), so an image can never be confused with a piece of a store file.
- **replica-copies-8** RP-15, "signed by a machine which is itself joined": whether another machine is joined is a row of that
  machine's copy, not a fact of the fold, so nothing here can check it. Built: the Gate hands in the keys it holds as joined
  machines', and this copy's own keys (a signer among them is this copy or a copy of its image, and never joins it); an unjoined
  copy may not vouch (`may_vouch`). The design must say what records that a machine is joined where other machines can read it.
- **replica-copies-9** The table's state "restored, not joined, and no other machine is left" has no move into it: it is the
  owner's word. Built: derived from the copy's row together with the owner's act.
- **replica-copies-10** Trial point "what a full copy can be proved from". The residence level says only what a machine is set
  to hold, and its numbering disagrees: `core_machine::Residence` says 6 is the level that predicts with the graph (DESIGN.md
  3.13 too), CROSS-ARCH-0024 `#my-network` lists "predicted, full copy" as the fifth and sixth. No accepted page says what
  proves a copy full. Built: the machine's signed mark of what it holds (per table of a kind that travels: count and one
  fingerprint), judged by the home against its own rows; the mark may hold more. It proves "held the same rows at that commit",
  which is what a hand-over needs after A freezes; RP-6 (its Grant admits every world) is not checked separately.
- **replica-copies-11** Step 2, 3.2 item 3 against RP-16 and #10250. `Travel::StaysOnOneMachine` says one thing (does not sync)
  for rows that do three different things on a way back in: a choice of one install (must not come into force on another), a
  row made again on each machine, and a row that does not sync but must come back (Schedule's due rows: his ruling brings his
  schedules back live). Built: from the owner's own archive each kind follows its `FromOwnArchive` (so due rows come back and
  are rebased, and a `sync: install` Setting value would come back too; the report says `same_install`); into an empty place
  from an image, every kind that stays on one machine stays out (custody rows included), except the due rows: a one-time
  deadline is written once and no open arms it again, so an image that dropped them lost it for good. They land, are rebased
  and wait for the join. The declaration needs a class of its own for "a choice of one install".
- **replica-copies-12** "home machine is A, and A cannot be reached | pick another": with the home away nothing can prove the
  pick full against the home. Built: judged against the copy that writes the pick.
- **replica-copies-13** A `Batch` carries no stamp, so a row brought back is stamped by the act that brings it; the first stamp
  is kept only in the archive's file (and in a retained row). "The same rows" holds for key, kind, place and body.
- **replica-copies-14** Step 2, 3.2 item 3: "a compute period whose seed is still sealed stays home" has no declared form; not
  carried (as step 2 says).
- **replica-copies-15** His ruling retains "money rows bound to the old host account" and "pending legal-hold erases": conditions
  on a row, not on a kind. A kind can only declare `RetainedNotLive` for all its rows. Built per kind; a per-row test has no form.
- **replica-copies-16** The archive has no class for derived rows. Built: a kind that stays on one machine and is `not_imaged` is
  "made again" (indexes, the log's heads, the storage id, the copy's state): it goes out (nothing is held back) and does not land.
- **replica-copies-17** "content (the image's rows are taken)": silent on a live row the image lacks. Built: it stands (a delete
  outside Memory's moves would skip its marks and lineage).
- **replica-copies-18** A kind no declaration names: the archive and the image into an empty place land it untouched (4.5 item 4,
  shown to nobody); over a live vault it counts as `refuse`, the strictest, since it declares no class.

## Open questions and choices marked

`OPEN[B2-02]` (a kind stays on one machine only where a reason is written; it keeps the row out of a restore from another
install). `CHOICE[C44]` (step 2 choice 13), `CHOICE[C69]` (14), `CHOICE[C45]` (15), `CHOICE[C46]` (32), `CHOICE[C74]` (36),
`CHOICE[C56]` (step 3 choice 16), `CHOICE[C58]` (step 3 choice 18).

## Invariants not tested here

- **RP-12** at `tick` and `call`, and "writes no hold": the Gate must call `may_run`; tested as the judgement only.
- **RP-16**, second half ("each stored row of its image is a bound and nothing more"): the Gate and Run must treat the rows of
  an unjoined copy as bounds; here only `CopyState` and `may_run` say it.
- **RP-15** across two real machines: tested with two stores in one process, with the joined signers handed in.
- **RP-9**, "before anything is sent": sending is the Gate's; tested that home work stops when the record lands and the image is
  a value given only with that batch.
- **RP-8**, "moves no key": nothing here can touch a key (no keystore change, no Secret move); tested that a hand-over writes
  only its record.

## Lifted

No code was lifted. The engine clone was not read for this part; the rules come from the design files named in the brief and
the accepted page ARCH-0038 (`#key-store`, the custody-head row: "A checkpoint carries only sealed bytes and identifiers, never a
usable key"; "fails closed on a gap").

## For the lead

- Outside crate added: `serde_json = "1.0"` (locked 1.0.154, from the local cache): the archive's open form is JSON lines and its
  manifest JSON. No other.
- Merge with the other Replica builder: join `copies::kinds()`, `words()`, `work()`, `purposes()`, `ACT_KINDS`, `INVARIANTS` with
  the other part's. Names used: tables and kinds `replica.copy_state`, `replica.archive_taken`, `replica.brought_back`,
  `replica.retained` (kind `replica.retained_row`), `replica.home_handover`, `replica.legal_copy`; work `replica.index_owed`,
  `replica.made_current`; act kind `replica.no_other_machine_left`; words `replica.archive_*`, `replica.image_unreadable`,
  `replica.restore_refused`, `replica.custody_missing`, `replica.waits_for_join`, and the others in `copies::words`.
- The Gate: joins each way back in's steps, in order, into one commit (`BroughtIn::batch`, `Restored::batch`); hands Replica a
  raw snapshot (`WholeView`); stages `BroughtIn::attached` and puts `BroughtIn::secrets` through Secret's door; drains
  `replica.index_owed` and `replica.made_current`; asks `may_run` at `tick` and `call` and `may_vouch` before signing; hands in
  the owner keys (Grant with People), the joined machines' keys, this copy's own keys, `KeyCustody` (Secret), `MachinePart`.
- A store a copy comes back into must have its first commit only as far as its storage id (as "a machine that joins later"),
  else `replica.not_an_empty_place`.
- Memory: a way to make a stored row's index entries from its key (replica-copies-4). Secret: a purpose and a key for images
  (replica-copies-7). Store/Pack: a declared class for "a choice of one install" (replica-copies-11) and for links
  (replica-copies-6). Machine: which residence level is "full copy" (replica-copies-10). Scope: the whole-vault place.

## Left to build

The restore "beside a live vault" (step 2's table has it, step 3's table does not); the checkpoint policy as Replica's signed act
(step 2, 3.3, as the Vault builder notes); the quorum check of a checkpoint on restore (`core_vault::checkpoint::check_checkpoint`
with a pin is the joining machine's; here only the image's integrity is checked); the docs' order for a home when the owner picks
none (cloud when attached, an always-on local machine, the primary one: `MachineRecord` has no "always-on" or "primary"); each
use of a Grant at the restore with a receipt of its own (#9707), which is the Gate's fold.

## Size

Code 2,594 lines (`archive.rs` 731, `image.rs` 386, `home.rs` 297, `mod.rs` 266, `rows.rs` 256, `open_form.rs` 184, `join.rs`
168, `life.rs` 153, `legal.rs` 86, `pending.rs` 69), tests 672 lines (`tests.rs`, 16 tests). Last `cargo check -p core-replica`
after a touch: 0.6 s; last `cargo test -p core-replica`: 2.1 s (the tests themselves 0.6 s); the first test build with
dependencies 15.6 s.
