# core-secret: notes of the builder (notion 4, Secret)

**The three numbers (second core wave, the sixth mend of Secret, 2 Dec 2026; `RUNS=1 JOBS=5 tools/crate_seconds.sh core-secret`, on the builders' host, beside other builds):**
`cargo check -p core-secret` after a warm one-line edit **0.46 s**; `cargo test -p core-secret` **4.04 s**; lines of Rust **14,312**
(`cargo check --workspace` after such an edit: 3.66 s. Measured after the last code commit of the run. Before this run, the fifth mend: 14,196 lines, 0.70 s and 5.46 s.)
(`cargo check --workspace` after such an edit: 5.55 s. Before that run, the fourth mend: 13,884 lines, 0.62 s and 4.30 s.)
(`cargo check --workspace` after such an edit: 5.05 s. Before this run, the third mend: 13,539 lines, 0.70 s and 4.97 s.)
(`cargo check --workspace` after such an edit: 5.79 s. Measured after the last code commit of the run; a measure seven commits earlier in it gave 1.11 s, 4.50 s and 7.38 s at 13,498 lines, with other builds on the host, so the differences are its load. Before this run: 13,289 lines, 0.75 s and 5.41 s, the second mend.)
(Before the second mend: 12,993 lines, 0.43 s and 3.15 s, the mend after the second reading of the renewal piece. Before that: 12,251 lines, the renewal's client and the mends of the inventory's reading.)
(The tests build `core-setting` too, for the policy's check in Setting's fold.)
Before the renewal's client: 11,298 (the inventory's registration half). Before that: 10,418 (the crypto policy), 8,923 (key handles per record), 8,464 (the rule). Before the second core wave: 7,658. Before the core wave: 4,568.
The second to sixth runs' changes are the parts "Core wave, second run" to "Core wave, sixth run".

Builder: Claude Opus 5.5, wave w1, Sun 29 Nov 2026. Read with `src/lib.rs` (head comment) and step 3, part 1.2.
The second pass (wave w6, same day) is the last part of this file, "Second pass".

## Built

- **The one sealed format** (`src/envelope.rs`). Format 1: `format byte | 24-byte nonce | XChaCha20-Poly1305 ciphertext and tag`.
  The associated data is the id of `(format, purpose, binding)`, so an envelope opens only for the purpose and the thing it was
  sealed for. Neither is stored; the opener names both. Sealing and opening are crate-private. `FileKey::seal`/`open` now use this
  same format, bound to the piece's number (`FILE_SEAL_FORMAT` is the envelope's version byte). The fixed surface is unchanged.
- **The keystore** (`src/keystore.rs`). `Keystore::in_memory()` as before. `Keystore::open(folder)` makes or opens a folder on this
  machine with `machine.key` (32 random bytes, mode 0600), `keystore.sealed` (all contents, sealed under the machine key, replaced
  whole by write-and-rename on every change) and `keystore.lock` (held with `File::try_lock` by the folder's writer, so one process
  opens it to write at a time). `Keystore::read(folder)` reads the two files as they stand into memory and takes no lock: any number
  of processes sign with one folder's keys at once, beside its writer (a seat's own key: its hooks, its MCP server, a read).
  It keeps the signing keys, one file key per store (`file_key(store)`: get or make), one wrapping key per version of every kept
  value, and the index of known values with its own index key. **A real machine would keep the machine key in the operating
  system's keystore** (macOS Keychain, the Secret Service or a TPM on Linux, DPAPI on Windows). A plain file beside the sealed file
  protects only against a copy of the sealed file alone, not against someone who can read the folder.
- **The two lives of step 3, 1.2** (`src/custody.rs`): `KEPT_VALUE_LIFE` (absent, kept, taken back, erased; moves put, use, lend,
  reveal, rotate, take back, erase) and `LEND_LIFE` (absent, open, ended; moves lend, renew, end), each row naming the invariants it
  keeps, in the table's order. Every move calls `go` before it builds a row. `INVARIANTS` holds SE-1 to SE-7.
- **Row bodies**: `CustodyRecord` (table `secret.custody`) and `LendRecord` (table `secret.lend`), and `CustodyReceipt` (the body of
  the Gate's receipt of each move; it never holds a value). `kinds()` gives both kinds, staying on one machine (SE-2).
- **Moves of the kept value**: `put` (version 1; the value sealed under a new wrapping key, its handle `[secret:<short id>]` given
  back), `rotate` (the next version under its own new wrapping key; the owner's act only, nothing rotates by itself), `take_back`
  (custody closed; refused unless it is given every open lend the record lists, which it ends: SE-5), `erase` (every version's
  wrapping key retired, the sealed bytes dropped from the record, the value's entries dropped from the known-value index, open
  lends ended: SE-6). Masking: `Keystore::mask_known_values(text)` replaces every known value (any version, kept or taken back)
  with its handle. The index lives in the keystore, outside the Store and its backups, so masking holds after a restore (SE-4).
- **The write-time scan** (`src/scan.rs`): `find(text)` is pure, with seven declared patterns in `PATTERNS` (AWS access key id,
  GitHub token, Google API key, OpenAI key, Slack token, Stripe live key, a PEM private key block), read at a token's start or
  inside a token. `lift(keystore, text, ask)` puts each found value into custody (or finds it already kept through the index),
  and gives back the text with handles and the records to write. It never refuses for a secret; it fails only if the keystore
  cannot be written.
- **A use without showing** (`src/broker.rs`): `Binding` (account id, `Destination` with or without subdomains, purpose name) that
  the caller's Grant must name; `RequestTable` of `RequestShape { host, method, path pattern, class }` as pack data (D10) with
  `classify`; `admit_use` (refused: no binding `secret.no_binding`, binding not the value's, wrong destination, paid use without a
  hold); `admit_uncovered_paid_read`, the one paid use with no hold (need WEB-N2: a request sorted as `Pay`, asked by the Gate at
  a read outside alone, that no line covers), every other check as `admit_use`'s; `place` consumes the admission and puts the value into one request (`Placement::BearerHeader` or a named header);
  `PlacedRequest::strip_answer` and `strip_value` remove the raw value, its JSON escapes, base64 (standard and URL-safe, with and
  without padding) and percent-encoded forms. The send itself is a port of the host and not here.
- **The lend and SE-7**: `lend` and `renew` give the row bodies, the receipt and a `PendingLend` ticket (not `Clone`, not serde,
  private fields). The bytes come only from `hand_over(keystore, record, pending, proof: &dyn CommitProof)`, and only when
  `proof.holds_body(digest of the committed lend row body)` is true. `reveal` / `hand_reveal` work the same way over the custody
  record with the reveal counted. A paid value is lent only with a hold id (`secret.paid_without_hold`). `end`, `cutoff_passed`,
  `cleanup_owed`, `cleanup_seen_done` and the work name `secret.lend_cleanup` carry the end and its clean-up.
- **Secret's kinds of signed act** (`src/acts.rs`): `ACT_KINDS` = `secret.world_key_wraps`, `secret.custody_work_request`,
  `secret.custody_work_result`; `SecretPart` (wraps by world and signing machine; requests for custody work and their outcomes);
  `fold_act(part, ActParts { kind, payload, signer }, ActFacts { signer standing, machines that may hold a key })`. The part
  changes only when the act counts; otherwise a refusal with `secret.act_stale`, `secret.act_repeated`,
  `secret.act_waits_for_proof`, and the other words of `words`.
- `words()`, `purposes()` (for the Gate's check that no purpose is declared twice), 22 tests.

## Not built as designed

- **TRIAL[secret-1]** `kinds()` cannot give `Vec<KindDecl>` (ARCHITECTURE "Rows"): `KindDecl` is in core-store, above Secret.
  Built: `KindOfRow { name, table, stays_on_one_machine }`; the Gate turns each into a `KindDecl`.
- **TRIAL[secret-2]** "no secret bytes left behind" asks for a wipe the compiler cannot drop. With no `zeroize` crate and no
  `unsafe`, the wipe is `fill(0)` plus `black_box`: a best effort. Copies made inside `ed25519-dalek` and `chacha20poly1305` are
  theirs. Adding `zeroize` (already a dependency of ed25519-dalek) would mend most of it.
- **TRIAL[secret-3]** The fixed `Keystore::generate(&mut self) -> KeyHandle` cannot report a failed write of a keystore on disk.
  Built: it writes at once; on failure `is_saved()` stays false and the next `save` writes it. The Gate must check `is_saved()`
  before it commits a row that names a new key. A fallible `try_generate` beside it would be cleaner.
- **TRIAL[secret-4]** (the cost of sitting below the Store) Custody spans two stores: the keystore (Secret's own, outside the
  Store, written by Secret) and the custody rows (written by the Gate). No one commit holds both. Built order: the keystore is
  saved BEFORE any row names a new wrapping key (a failed commit leaves an orphan key, harmless; collecting orphans is not
  built), and keys are retired BEFORE the row says erased (a failed commit leaves a record that reads kept and opens nothing; the
  Gate runs the erase again, and retiring is idempotent). So `put`, `rotate`, `erase` and `lift` are not pure: they change the
  keystore. Step 2 rule 1 ("a verb's body does not write") holds for the Store only.
- **TRIAL[secret-5]** (SE-7 by the type system) Secret cannot name `core_store::Committed`, and `Committed { pub seq }` can be made
  by anyone and lists nothing it committed. Built: the trait `CommitProof { fn holds_body(&self, digest: &Id) -> bool }` and
  `committed_body_digest(body)`; the bytes are handed over only against it. The order is forced only as far as the implementer is
  the Store's own unforgeable commit answer. The lend row is checked; the receipt is the Gate's row in the same commit, so its
  presence follows from that one commit and is not checked separately.
- **TRIAL[secret-6]** What makes a credential "paid" is left to guessing. DESIGN.md 3.16 says "Money is not a property of a key"
  and, in the same paragraph, "custody refuses to lend a paid credential without that reservation". Built: a `paid` flag the owner
  sets at put, and for a use also the D10 class `pay`; either needs a hold id.
- **TRIAL[secret-7]** Step 3's row "any | erase | ... | erased" leaves "any" open, and says nothing of open lends at an erase.
  Built: erase from kept or taken back (not from absent or erased); it ends every open lend, as a take back does, so their
  clean-up runs.
- **TRIAL[secret-8]** `core_vault::SignedAct` is above Secret. `fold_act` takes `ActParts { kind, payload, signer }` instead of
  `&SignedAct`; the Gate takes these from the act after Vault checked its frame. The ARCHITECTURE form of `fold_act` cannot be
  written in Secret, Scope or any notion below Vault that keeps kinds of signed act.
- **TRIAL[secret-9]** "Exactly one module ever holds secret bytes" can be held by the types only in part. Held: no public type
  that holds a value is `Clone`, serde, or prints its bytes; a kept value reaches plain bytes only through `hand_over`,
  `hand_reveal` or `place`, each against a ticket only this crate makes. Not held: an exposed `&[u8]` can be copied by its
  caller, and a value lifted from a write was in the writer's hands before the scan.
- **TRIAL[secret-10]** Wraps of a world's key are sealed to a machine, which needs a key-agreement key per machine (X25519 or
  today's X25519 + ML-KEM hybrid). The manifest has neither. The rule judges wraps (who signs, who may hold, generation); Secret
  cannot make or open one. The new value of a `CustodyWork::Rotate` is sealed to the executor in the same unbuilt way.
- **TRIAL[secret-11]** SE-6 against SE-4: after an erase the known-value entry is gone (as SE-6 and ARCH-0069 require), so an old
  text that still holds the erased value is no longer masked. SE-4 names only rotated and taken-back values, so this is not a
  breach, but nobody has said it is wanted.

Also guessed, without a mark: the table's row "use, with no binding" changes no state, so it is not a row of `KEPT_VALUE_LIFE`
(two rows `kept --use--> kept` would be a fault of form); it is the refusal `secret.no_binding`. Ids of kept values, lends and
wrapping keys are drawn from random bytes in Secret (rule 3 allows Secret to draw randomness for keys; an id derived from the
value would be a fingerprint, against SE-6). The handle's text `[secret:<12 hex>]` follows his "[REDACTED KEY pk_123] or some kinda
formatting like that" (ARCH-0069 `#handles-in-fields`); the exact text is not decided.

## Open questions and choices marked

`CHOICE[C5]`, `CHOICE[C8]` (lib.rs), `CHOICE[C73]` (broker.rs), `CHOICE[C15]`, `CHOICE[C30]` (custody.rs). No `OPEN[...]` point of
the list touches Secret.

## Invariants not tested here

- SE-2, second half ("a custody row is not closed by another machine's delete mark alone"): that is `receive` at the Gate and
  Replica. Tested here: both kinds stay on one machine.
- SE-3 "the Grant live": the Grant is judged by the Gate. Tested here: the binding, the destination, the hold and the record's
  state are checked at every admission, against the record as it stands.
- SE-7 under a crash: step 3 names a fuzzer with crash points (step 4). Tested here: no bytes without the committed lend row.

## Lifted

- The provider rules of the scan, simplified (18 rules in the same order; token start and inside a token; the digit-or-capital
  guard): `crates/oneiron/src/batch/secret_scan/provider_tokens.rs` and `crates/oneiron-store/src/batch/secret_scan/provider_tokens.rs`
  (`key_matches`).
- The PEM private key block: `private_key_block_spans` in `crates/oneiron/src/batch/secret_scan/shapes.rs`, with a simpler check
  of the armored body.
- The strip forms (not the code; the rule as ARCH-0069 `#model-adapter-strip-forms` states it), from `crates/oneiron-broker/src/strip.rs`.
  The nested decodings of up to three levels are not lifted.
- The envelope is not lifted as written: today's `ONEV` header (suite, wrap, epoch, KDF) needs crates outside the manifest. Kept
  from it: a version byte, a purpose and a binding checked by the opener, strict length checks. The keystore keeps today's
  folder outside the vault, exclusive create of the key file and atomic replace (`crates/oneiron-keystore/src/key_dir.rs`), as one
  sealed file instead of one file per slot.

## For the lead

- core-store: implement `core_secret::CommitProof` for a commit answer that only `WriteHandle::apply` can make and that lists
  `committed_body_digest(body)` of every row it put. Until then SE-7 rests on the Gate's honesty (TRIAL[secret-5]).
- core-gate: turn `core_secret::kinds()` into `KindDecl`s (TRIAL[secret-1]); call `fold_act` with `ActParts` taken from the
  `SignedAct` (TRIAL[secret-8]); check `Keystore::is_saved()` before a commit names a key from `generate` (TRIAL[secret-3]); write
  `Batch::owe(WORK_LEND_CLEANUP, lend id)` when a lend ends; pass `purposes()` to `check_purposes_distinct`.
- core-store's file key: `Keystore::file_key(store_id)` gives the same `FileKey` for a store on every open.
- Outside crates: none added. `tempfile` (workspace version 3) as a dev-dependency for the tests. Worth adding later: `zeroize`
  (TRIAL[secret-2]) and `x25519-dalek` (TRIAL[secret-10]).

## Left to build

The broker's send (a port); a signed request placement (AWS SigV4); sealing to a machine (TRIAL[secret-10]); collecting orphan
wrapping keys after a failed commit; nested decodings in the strip; the binary-file rule of ARCH-0069 (a key inside a file the
engine cannot rebuild is marked, not lifted); the owner's "not a secret" and "kept as text by choice" marks; the off-record room's
secrets kept in memory only (DESIGN.md 3.16, N116); the T2 file identity checks of a lend into a file.

## Size

`wc -l src/*.rs`: 3,016 lines in all, of which about 505 are tests (`src/tests.rs` 431, plus the test modules of `broker.rs` and
`envelope.rs`); the rest is code with its comments. Last `nice -n 10 cargo check -p core-secret`: 0.8 s (incremental); last
`nice -n 10 cargo test -p core-secret`: 0.8 s incremental, 7.0 s with the first build of the test dependencies; 22 tests pass in
0.06 s.

# Second pass

Builder: Claude Opus 5.5, wave w6, Sun 29 Nov 2026, copy `build/w6/secret-2/core`. Only `crates/secret/` changed. Everything
is ADDED beside the first pass: no public name, signature, field or enum variant changed (`ValueState`, `CustodyReceipt`,
`RevealBasis`, `LendRecord`, `CustodyRecord`, `PutAsk`, `LendAsk`, `Binding` are as they were). One behaviour changed, named
below. Read with the Gate's NOTES-J1 (j1-3, -5, -6, -8, -9, -10), NOTES-VERBS-B (-14, -17, -18, -19), NOTES-G7-EFFECT (g7-11,
-12), NOTES-G6-OPEN (g6-1, -2), Store's NOTES (store-15) and Replica's copies NOTES (replica-copies-7).

## Added, and for whom

| Item | What (all public) | For | Id |
|---|---|---|---|
| 1 | `custody::prepare_erase`, `finish_erase`, `resume_erases`, `ErasePrepared`, `EraseTicket`, `KeysRetired`, the work name `WORK_RETIRE_KEYS` (`secret.retire_keys`) | the Gate's `secret.erase`, its `open` and `tick` | gate-j1-5, secret-4 |
| 2 | `CommitWitnessKey` (`store`, `witness`), `CommitWitness`, `WitnessedCommit`; `Keystore::commit_witness_key`, `witnessed_store`, `verify_commit`; the provided method `CommitProof::witness` (default: none) | the Store's writer, the Gate's `open` | store-15 |
| 3 | `custody::ArchiveKey`, `ExportBasis`, `ExportAsk`, `prepare_export`, `ExportOpened`, `PendingExport`, `export_values`, `SealedValues`, `ImportAsk`, `import_values`; `SealPurpose { Image, Archive }`, `FileKey::seal_for` / `open_for` | `replica.export_with_secrets`, `replica.import`, `replica.seal_image`, Replica's images and legal copies | gate-j1-8, gate-j1-9, gate-j1-10, replica-copies-7 |
| 4 | `Keystore::random(n)`; `FileKeyName` (`to_text`, `from_text`), `Keystore::new_file_key`, `file_key_named`, `file_key_for_folder`, `FILE_KEY_NAME_FILE` | the Gate's `open` and its `FreshSource` | gate-g6-1, gate-g6-2 |
| 5 | `custody::Sandbox`, `NoSandbox`, `hand_over_to`, `LendHandedOver`, `cleanup_seen_by`; `RevealRecipient`, `NoRecipient`, `hand_reveal_to`, `RevealHandedOver` | the Gate's ports | gate-j1-3 |
| 6 | `Binding::check_use`, `broker::BoundUseAsk`, `broker::admit_bound_use` | Grant, Pack, the Gate's `secret.use` | gate-g7-11, gate-g7-12, verbs-b-15 |
| 7 | every wipe by `zeroize`; buffers sized so they never grow over secret bytes | everyone | secret-2 |

Also: 12 words (`secret.witness_missing`, `witness_invalid`, `witness_already_given`, `no_sandbox`, `no_recipient`,
`cleanup_not_seen`, `file_key_unknown`, `file_key_name_missing`, `file_key_name_unreadable`, `archive_unreadable`,
`no_declared_purpose`, `purpose_not_declared`), 5 purposes (`secret.file_key_name`, `commit_witness`, `image_seal`,
`archive_seal`, `archived_values`), all in `words()` and `purposes()`. No new table, kind or act kind.

**The one behaviour that changed.** `custody::hand_over` and `hand_reveal` check the witness whenever the proof carries one,
and once the keystore has given its witness key they refuse a proof without one (`secret.witness_missing`). Until a witness key
is given (today, in every crate above, never) they answer as before; a test shows the old door still believing a liar there.

## Each move: what it destroys, and when

| Move | What it does to the keystore | What it destroys | First pass | Second pass |
|---|---|---|---|---|
| put, lift, `import_values` | adds a wrapping key and a known-value entry, saved | nothing | before the commit | the same (safe: a refused commit leaves an orphan key, no loss; secret-17) |
| rotate | adds the next version's key and entry, saved | nothing: old versions stay sealed for open lends (SE-5) | before the commit | the same (safe) |
| take back | nothing | nothing: the sealed bytes stay until an erase | pure | pure |
| erase | retires every version's wrapping key, drops the value's index entries | the value, for good, in every copy | BEFORE the commit: lost on a refused, stale or held commit | `prepare_erase` pure; `finish_erase` AFTER the witnessed commit; `resume_erases` after a crash |
| end of a lend | nothing | nothing in custody (the sandbox's copy goes with its clean-up) | pure | pure; clean-up seen through `cleanup_seen_by` |
| lend, reveal, export | nothing | secrecy itself: bytes shown cannot be taken back | after the commit, to the caller | after the WITNESSED commit, to a port (`hand_over_to`, `hand_reveal_to`) or sealed for the archive |
| use | nothing | the value goes out in one request | at the send, after the intent's commit (G7) | the same; `admit_bound_use` |
| `file_key`, `new_file_key`, `generate` | adds a key, saved | nothing | before a row or a name names it | the same |

The rule both columns now keep: what is ADDED goes into the keystore before any row names it; what is DESTROYED leaves the
keystore only after the row that releases it has committed, with a marker of the work owed until it is done.

## The calls the Gate's hands must switch to

- `open.rs` `file_key_for(&mut keystore, folder)` (line 412): `let (name, key) = keystore.file_key_for_folder(folder)?;`.
  Then, once the Store has its three lines (below): `handle.take_witness_key(keystore.commit_witness_key(name.id())?);` (a
  store in memory: any fresh id). Then at `open`: `custody::resume_erases(&mut keystore, &<the custody record of each
  WORK_RETIRE_KEYS marker>)` and clear the markers of the records it lists.
- `open.rs` `fresh_bytes(usage)` and `SecretFresh::draw`: `Keystore::random(32)` (copied into `[u8; 32]`), not a seal.
- `core_body/secret.rs` `erase_with_keystore` and `hands.rs` `Step::Erase`: the body calls `custody::prepare_erase(&record,
  &given)` (pure, so `secret.erase` needs no keystore and can be an ordinary body, held for its ask like any other); its batch is
  `closed_rows(version, &prepared.closed, &lends)` plus `.owe(WORK_RETIRE_KEYS, record.id.0.to_stored().to_vec())`; the ticket
  rides in `After::Erase { ticket }`; after the commit `custody::finish_erase(&mut gate.keystore, ticket, proof)`, then clear
  the marker. A refused, stale or held commit drops the ticket: nothing is destroyed. At `tick`: as at `open`.
- `hands.rs` `after_commit`, `After::Lend`: `custody::hand_over_to(&mut *ports.sandbox, &gate.keystore, &record, &lend,
  pending, proof)` with the committed lend row kept beside the ticket; `HandedValue.value` goes (the host gets
  `LendHandedOver`). `After::Reveal`: `custody::hand_reveal_to(&mut *ports.reveal_recipient, ..)`. `Ports` gains a
  `Box<dyn core_secret::custody::Sandbox>` (empty: `NoSandbox`) and a `Box<dyn RevealRecipient>` (empty: `NoRecipient`).
  `tick` clean-up: `custody::cleanup_seen_by(&mut *ports.sandbox, &lend)`.
- `Step::ExportWithSecrets`: the body adds `custody::prepare_export(&records, ExportAsk { basis: ExportBasis::OwnersOwn {
  owner, act }, archive })`'s counted records and receipts to the export's batch; after the commit
  `custody::export_values(&gate.keystore, &opened.records, pending, proof, &archive_key)` and the bundle's `to_bytes()` go
  into the archive as one file (the archive key comes from the host's input). A take-out by anyone else: `ExportBasis::OwnerYes`.
- `Step::Import`: `custody::import_values(&mut gate.keystore, &SealedValues::from_bytes(file)?, &archive_key, ImportAsk {
  archive, by, now })`, each `Kept`'s record a row with `Expected::Absent` in the import's commit.
- `Step::SealImage`: seal with `FileKey::seal_for(SealPurpose::Image, <the image's id>, ..)` (Replica's change), under a key
  found by name (`new_file_key` for an image that leaves this machine, or the store's own).
- `secret.use`: `broker::admit_bound_use(&record, BoundUseAsk { granted: <the binding of the Grant the act runs under>,
  declared_purpose: <the verb's VerbDecl::use_purpose>, request, hold }, &table)` in place of `admit_use` with a binding the
  caller names; at the send (`effect`) the same.

## What the Store must add (three lines, `crates/store/src/door.rs`)

1. On `WriteHandle`: a field `witness: Option<core_secret::CommitWitnessKey>` and
   `pub fn take_witness_key(&mut self, key: core_secret::CommitWitnessKey) { self.witness = Some(key); }`.
2. In `apply_proved`: `let witness = self.witness.as_ref().map(|k| k.witness(committed.seq, &bodies));` and build
   `ProofOfCommit { committed, bodies, witness }` (a field `witness: Option<core_secret::CommitWitness>`).
3. In `impl CommitProof for ProofOfCommit`: `fn witness(&self) -> Option<&core_secret::CommitWitness> { self.witness.as_ref() }`.

The Store should also leave the file `secret.file_key_name` in its folder alone (today it does: it removes only its own temporary
and image files).

## The one field Grant and Pack must each add (item 6)

- Grant, `core_grant::Grant`: `pub binds: Vec<core_secret::broker::Binding>`: the uses of kept values this Grant allows (the
  account, the destination, the purpose). The Gate hands the one the act runs under as `BoundUseAsk::granted`.
- Pack, `core_pack::VerbDecl`: `pub use_purpose: Option<core_register::Name>`: the purpose its use of a kept value serves
  (the type of `Binding::purpose`). The Gate hands it as `BoundUseAsk::declared_purpose`; none refuses
  (`secret.no_declared_purpose`), so the verb's name no longer stands in (gate-g7-12).

Both crates already depend on core-secret.

## Not built as designed (second pass): the new trial points

- **TRIAL[secret-12]** `resume_erases` cannot check that a record it is handed was committed: no proof outlives the process that
  committed, and the witness key is new after a restart. Built: only a record that reads erased with every sealed version
  dropped (the shape `prepare_erase` gives) is acted on, and the Gate hands the records of its `WORK_RETIRE_KEYS` markers, read
  from its view. A Gate that hands a record it never committed can still destroy a value on this path.
- **TRIAL[secret-13]** "A key the owner's export names (a passphrase-derived or a handed-in key)": no key-derivation function is
  in the manifest (Argon2 or scrypt would be the crate). Built: `ArchiveKey::from_bytes([u8; 32])`; the host derives or holds it.
- **TRIAL[secret-14]** One witness key per keystore per process, so one keystore witnesses one store (a second ask is
  `secret.witness_already_given`). The Gate holds the key between `commit_witness_key` and the Store's `take_witness_key`: the
  witness holds against code that forgets to commit or writes its own `CommitProof`, not against a Gate that keeps the key
  (that Gate holds the keystore anyway). store-15's other mend, the hand-over inside the Store, would also need the Store to
  hold the keystore, which `open` gives to the Gate.
- **TRIAL[secret-15]** The brief's `UseBinding` (account, destination, purpose) IS `broker::Binding`, which already holds exactly
  these three and is what custody records and the Gate's tests use. A second type of the same fields would be a second name for
  one concept (BUILDERS.md, "Code"), so none was made; `Binding::check_use` and `admit_bound_use` are the check.
- **TRIAL[secret-16]** An export carries the NEWEST version of each kept value only (a reveal shows the newest, step 3, 1.2);
  old versions and taken-back values stay behind (custody is closed, no reveal from them). So an imported vault cannot mask an
  old version that appears in raw text: SE-4 holds across a restore (the keystore stays), not across an export and import.
- **TRIAL[secret-17]** Orphan keys of a refused put, rotation or import are not collected. A refused commit does not prove the
  change did not land (an engine stop after the durable write gives an error and replays at the next open), and there is no
  proof of a non-commit; collecting by "every key no listed record names" destroys a live key when the list is short. The
  orphan loses nothing; its known-value entry is a keyed fingerprint of a value no record holds.
- **TRIAL[secret-18]** `Keystore::random` is an associated function (the Gate's `FreshSource` holds no keystore), so any crate
  below the Gate can call it. Rule 3 ("nothing below the Gate draws randomness, except Secret for keys") is held only by a
  workspace check, as `impl CommitProof` would be.
- **TRIAL[secret-19]** Secret writes one file, `secret.file_key_name`, into the store's folder, which is otherwise the Store's.
  A folder that holds files and no name is refused (`secret.file_key_name_missing`): a store made under the first pass's key by
  folder path cannot be opened this way without adopting its key under a name (not built; trial stores are thrown away).
- **TRIAL[secret-20]** `NoSandbox` never sees a clean-up done, and a lend row cannot say "its bytes never left" (`LendRecord`
  is built with a literal above, so it gets no field). A lend refused at its hand-over owes a clean-up that no sandbox will
  report; the Gate records it done itself (`custody::cleanup_seen_done`) when `hand_over_to` refused.

**What the first pass got wrong about the file key (g6-2).** `Keystore::file_key(store)` keeps a key "by the store's id". The
storage id is a row INSIDE the store that key opens, so it is not known when the key is needed (step 2, 4.5: "Secret gets or
makes the key for the files. The Store opens"). The first pass named a key by a value that exists only after the door it opens;
the Gate then keyed it by the folder's absolute path, which breaks when the folder moves. The mend: the key has a name of its
own, made with it, kept beside the store's files outside the sealed journal.

## The three questions, answered plainly

**Can custody across two stores of state (the keystore and the Store) be made safe without the two-phase shape?** No. With no
commit that holds both, every one-step order has a crash point where one store says what the other has not done. Retire first,
commit second (the first pass) loses the value when the commit does not land; commit first and retire in the same call cannot
be done, the call happens before or after. What is safe is the pair of orders above, with a durable record of what is owed: keys
added before the row that names them (a crash leaves an orphan), keys destroyed after the row that releases them (a crash leaves
a marker and a record reading "erased" while its key is kept, which `resume_erases` finishes). That is two phases with a
write-ahead record, and the only way out of it is one store: the keys inside the Store (refused by ARCH-0069, "outside every
restorable image", and the Store is above Secret) or the custody rows inside the keystore (then the lend row and its receipt
would not be in the act's one commit, against SE-7 and the Gate's one commit per act). **The design says nothing of it.** Step
3's "Where order matters" for Secret names the lend (SE-7: "a crash leaves a lend with no bytes out") and the clean-up of a file
lend; the erase row's "What it writes" lists "the wrapping key of every version retired in every copy the service keeps" as if
it were written in the move's commit; step 2's `receive` row ("the keys of what was erased retired") gives no order either.

**Does "exactly one module ever holds secret bytes" survive an export?** Inside the core, yes: a carried value is opened, written
into a buffer of Secret's, sealed and wiped there; Replica carries ciphertext. Outside it, no, and by design: the export puts the
owner's secrets into an archive anyone with the archive key can open, and that key's bytes were the host's to hand in. SE-1
counts it as a receipted reveal to the owner on each row. And it survives only if Replica changes: its `CarriedSecret` holds
PLAIN values, built for a Gate that would open them; kept as it is, the plain bytes would leave Secret into Replica. Replica
must carry `SealedValues::to_bytes()` as one file instead.

**What in SE-1 to SE-7 is still unshown.**
- SE-1: that the Gate never copies the bytes it is handed (today `HandedValue` copies a lent value into the host's answer;
  `hand_over_to` ends it once the Gate switches), that a sandbox keeps them only where the lend says (the port's promise), that
  a put's value never rests in a held act's row (verbs-b-14).
- SE-2, second half: a peer's delete mark at `receive` (the Gate, Replica).
- SE-3: the Grant live, and now the Grant's binding: Grant carries none until its field lands.
- SE-4: masking after an import (secret-16) and after an erase (secret-11).
- SE-5: shown through a sandbox; not shown with a real sandbox renewing at `tick`.
- SE-6: between the erase's commit and its finish the keystore still holds the key and the fingerprint (the marker says so);
  Memory's indexes and other machines' copies are the Gate's and Replica's to show.
- SE-7: shown with a writer stand-in holding the witness key; with the real Store after its three lines, and under real crashes,
  only by step 4's fuzzer with crash points.

## Wiping (secret-2)

`zeroize` 1.8 (resolves to 1.9.2, already in the lock as a dependency of ed25519-dalek and chacha20; `default-features = false`,
feature `alloc`) wipes every buffer this crate names: `Secret32`, `FileKey`, `SecretValue`, `LentValue`, `RevealedValue`,
`PlacedRequest`, the strip forms, the keystore's plain contents and its encode buffer, the machine key read, the bundle of an
export, the opened value of `hand_over_to` / `hand_reveal_to` (`Zeroizing`). Buffers that held secret bytes are sized once so
they never grow (a grown `Vec` frees its old copy unwiped). `ed25519-dalek` and `chacha20` have their `zeroize` features on.
Still a best effort: copies the compiler makes on a move or in a temporary (a `[u8; 32]` returned by value, a register spill),
the hasher state of the keyed fingerprints (`core_fingerprint`'s BLAKE3, without its `zeroize` feature), Poly1305's state, what a
caller copies out of `expose()` or held before a lift, and the operating system (swap, core dumps, hibernation).

## Invariants not tested here (second pass)

The first pass's list stands. Added: SE-7 and SE-6 against the real Store's witness (needs its three lines); `resume_erases` at
the Gate's `open` and `tick` from real markers; the sandbox port and the export door through `Gate::call`.

## Tests (second pass)

12 new, in `src/tests/second_pass.rs`: `se_6_a_prepared_erase_that_is_never_finished_leaves_the_value_usable`,
`se_6_a_finished_erase_cannot_be_opened`, `se_6_a_crash_between_the_commit_and_the_finish_is_completed_by_resume_erases`
(a keystore on disk, the process "dies" after the commit), `se_7_store_15_only_the_holder_of_the_witness_key_proves_a_commit`
(a test-only writer that holds the witness key; a liar without it; a witness under another keystore's key; a real witness of
another commit), `se_7_a_lend_hands_its_bytes_to_a_sandbox_and_never_to_the_caller`,
`se_5_through_the_sandbox_a_rotation_reaches_a_holder_only_on_renew_and_a_take_back_ends_every_lend`,
`se_1_a_reveal_hands_its_bytes_to_a_recipient_only_after_its_counted_record_is_committed`,
`se_1_an_export_carries_the_owners_values_sealed_and_counts_each_as_a_reveal` (and back in on another keystore),
`an_image_and_an_archive_part_have_seals_of_their_own`, `random_bytes_come_from_the_operating_system`,
`a_file_key_is_found_by_its_name_beside_the_store_before_the_store_opens` (the folder moved),
`se_3_a_use_is_bound_to_the_grants_binding_and_the_purpose_its_verb_declared`. All 34 of the crate pass.

## Lifted (second pass)

Nothing.

## For the lead (second pass)

- core-store: the three lines above (store-15). A workspace check that `impl CommitProof` appears only in core-store and in
  tests still helps: it closes the first pass's doors before a witness key is given.
- core-grant and core-pack: the one field each (item 6).
- core-gate: the calls above; `Ports` gains a sandbox and a reveal recipient; the `WORK_RETIRE_KEYS` marker at `open` and
  `tick`; `Keystore::random` for every draw (and a workspace check that only the Gate calls it, secret-18).
- core-replica: carry `SealedValues` bytes as one archive file in place of plain `CarriedSecret` values; seal images and legal
  copies with `FileKey::seal_for(SealPurpose::Image, ..)`; `bring_in` hands the bundle to `import_values`.
- Outside crate added: `zeroize` 1.8 (above). No other.

## Size (second pass)

`wc -l src/**/*.rs`: 4,594 lines (first pass 3,016), of which 987 are tests (`src/tests.rs` 434, `src/tests/second_pass.rs` 481,
the test modules of `broker.rs` 48 and `envelope.rs` 24); 3,607 are code with comments. New files: `src/custody/
erase_after_commit.rs` 129, `src/custody/export.rs` 267, `src/custody/handing.rs` 136, `src/keystore/witness.rs` 170,
`src/keystore/file_keys.rs` 153. Last `nice -n 10 cargo check -p core-secret` after a touch: 4.0 s; last `nice -n 10 cargo
test -p core-secret` after a touch: 5.2 s; 34 tests pass in 0.07 s.

## Core wave, first run (1 Dec 2026): what changed, and the points of this run

Read with cards T27 and T26 and the design's step 3, part 1.2. The sections above are the trial's; where they speak of the
order "keys retired BEFORE the row says erased", of a bare `nonce | ciphertext` envelope or of an Ed25519 signature of 64
bytes, this section holds.

**Built.**
- *One place for each primitive.* The crate names no cipher, signature or key-agreement crate: `envelope.rs` and `lib.rs`
  (`verify`, `sign_with`) call `leaf-crypto` only. A sealed envelope is format 2: the leaf's envelope in parts (a part cannot
  be moved, dropped or repeated); a signature is the leaf's signature record over the same framed bytes as before
  (`signed_bytes`); `verify` stays the one verifier. Seventeen packages left the lock file.
- *One binary each.* `PublicKey` (33 bytes: the format, then the key), `Signature`, `Envelope` and `ReceivingKey` write
  themselves as one binary in a binary form and as hex in a form people read (`codec::one_binary!`).
- *The id rule of a public key* is `PublicKey::id()`: an act's signer, a `KeyHandle`, a root and a machine's name.
- *Card T26.* `ReceivingKey` (X25519 with ML-KEM-1024), `Keystore::receiving_key` (made and saved on the first ask),
  `seal_for_machine`, `Keystore::open_sealed_for_this_machine`.
- *Card T27, a move that adds.* `custody::deposit` (the host, before `call`: sealed, remembered for masking, saved),
  `put_deposited` and `rotate_deposited` (pure: they read the keystore and give rows), `sweep_deposits` (one read by key per
  pending deposit; kept, waiting or dropped). A put's id is made from its deposit's handle. When the act must travel,
  `seal_value_for_custody` seals the value for the custody machine and `deposit_travelled` opens and deposits it there.
- *Card T27, a move that destroys.* Beside the erase (`prepare_erase`, `finish_erase`): `retire_after`, the second phase of a
  take-back and of a rotation, retires the keys the committed record no longer needs (every version's when it reads taken
  back, every version's but the newest when it reads kept), only against the witnessed commit; `resume_retires` finishes it
  at `open`. A custody record of an older image then opens nothing of a taken-back value and no old version of a rotated one.
- *Card T27, the proof.* `Keystore::verify_commit` takes the witness's word alone; what a `CommitProof` says by itself
  counts for nothing in `finish_erase`, `hand_over_to`, `hand_reveal_to`, `export_values`, `write_custody_section`.
- *Card T27, the Owner's archive.* `write_custody_section` (each kept value with its handle, bindings and placement, to the
  port `CustodySection`, after the witnessed commit), `write_custody_handles` (the box unticked), `import_kept_value`.
- *Stored form.* `custody::row_body`, `read_custody_record`, `read_lend_record` (the stored form of `core-rows`, fields by name).
- `INVARIANTS` holds SE-1 to SE-10 as the two cards word them; the kept value's life has the row "archive".

**The points of this run** (`id | kind | weight | one line`):

b05-1 | CROSS-NOTION | heavy | `custody::put` and `custody::rotate` stay as one-call forms (TRIAL[join-b05-1]) until the host deposits before `call` and `secret.put_args` carries the `PendingHandle`; until the Gate calls `sweep_deposits` at `open` and `tick`, every put leaves a pending mark in the keystore file.
b05-2 | CROSS-NOTION | heavy | PART CLOSED in the mail wave: `hand_over` and `hand_reveal` (bytes to the caller, a proof with no witness taken while the keystore gave no witness key) are deleted with their check; `hand_over_to` and `hand_reveal_to` are the only doors and always need the witness. Earlier lines of this file that describe the two old doors tell the history.
b05-3 | CROSS-NOTION | medium | A commit proves a row in the stored form or in the positional form (TRIAL[join-b05-3]) until the Gate writes Secret's rows with `custody::row_body`.
b05-4 | TYPE-GAP | medium | The leaf's envelope header names a purpose from a closed list of the old engine, a key id, a recipient and a vault, and its signature record one of six purposes. Secret binds by its own purpose and binding in the extra associated data and in the signed bytes, so every header and record of this crate says the same (CHOICE[leaf-header]).
b05-5 | CONTRACT-GAP | medium | `sweep_deposits` believes the Gate's read by key: an answer "no record" for a put that did commit drops its key. It is one read per deposit by the id the deposit names, and a failed read stops the sweep; it is not checked against a witness.
b05-6 | SILENT | medium | A deposited value is masked from the deposit on. A value that is already known keeps its first entry of the index: a second put of the same value does not move the entry, and an erase of the first then unmasks the second.
b05-7 | CONTRACT-GAP | medium | The machine key that seals the keystore file is still a plain file beside it. `leaf-keystore` (the platform's keystore behind one trait) is not wrapped yet; when it is, this crate's tests need a slot that lives in process memory as a plain public constructor, not behind the leaf's cargo feature `test-keystore`.
b05-8 | SILENT | light | A signature is the leaf's record: 159 bytes stored, where the bare one was 65. A sealed piece of a Store file carries the leaf's header: 137 bytes over its plain text, where the bare form had 41, and one key derivation more. The seconds are not measured yet.
b05-9 | CONTRACT-GAP | heavy | The guard before a secret leaving is not a declared risky Setting yet: `secret.reveal_without_basis`, `secret.lend_without_basis`, `secret.no_recipient` and `secret.no_sandbox` name no Setting that would let the move through. It needs the key's name and the Gate handing its value in.
b05-10 | TABLE-GAP | light | The Owner's archive is the move `Archive` of the kept value's life (kept to kept), as card T27 adds the row; each carried value is still counted in `reveals` and receipted as a reveal to the Owner.
b05-11 | TYPE-GAP | light | No format for a passkey's P-256 key or signature: `SIGNATURE_FORMAT` 1 is the leaf's Ed25519 record, and the leaf has no P-256 suite.
b05-13 | TABLE-GAP | heavy | What a take-back and a rotation destroy is read from card T27's list of destroying moves ("the old key of a rotation, a take-back"): the wrapping keys go after the commit, the sealed bytes stay in the record until an erase, the index of known values stays (CHOICE[T27] in `custody/erase_after_commit.rs`). The old engine's revoke erased the value at rest for most causes; step 3's rows "take back" and "rotate" do not say. Nothing calls `retire_after` yet, so no key goes until the Gate owes the step.
b05-14 | SILENT | medium | Once `retire_after` runs after a rotation, a lend made on the old version whose bytes were not yet handed over opens nothing and must be renewed; an old version cannot be brought back (no door opened one before either).
b05-15 | CONTRACT-GAP | heavy | The trial's envelope format 1 and its 64-byte signature are not read any more: a keystore folder, a store's sealed files and a signed act written by a build before this change do not open or verify after it. Reading them once would need a cipher and a signature crate of this crate's own again. No vault of the new format was said to exist; one that does must be made again.
b05-12 | ORDER | light | Three places still read a form with `postcard::from_bytes` (`acts.rs` payloads, the sealed bundle of an export and its carried custody); left as found.

**Marks.** Resolved: `secret-4` (the order is the design's now), `secret-5` (the witness alone proves; the boundary check holds
that only the Store implements `CommitProof`), `secret-17` (the sweep). Reworded: `secret-10` (Secret can seal for a
machine; a world's wrap is not made here yet), `secret-3` (`try_generate` reports the save). New: `join-b05-1`,
`join-b05-2`, `join-b05-3`, each one line that says when it goes. New choices marked: `CHOICE[leaf-header]`, `CHOICE[T27]`.

**Where a stopwatch or a counter of the engine will hang** (none is built): `envelope::seal_parts` and `open_parts` (every
seal and open: seconds, bytes); `Keystore::save` (the whole keystore file is written on every change: seconds, bytes);
`Keystore::mask_known_values` (keyed hashes per text); `verify` and `sign_with` (signatures); `scan::find` and `lift`;
`custody::sweep_deposits` and `resume_retires` (pending and owed work at `open`).

**Not brought.** Nothing of the old sign-in button for a vendor's chat product and no table of a provider's terms: Oneiron
polices no person for a third party's terms, so neither decides where a login may live.

**Left for the next run, by weight.** The broker's port (requests, renewal of a login under the same handle); the scan's
`detect` with the two rule tables copied; a world's key wrapped for a machine (`seal_for_machine` is its seal; the old
binding, pad and commitment are not ported); the old revoke's cases walked against `retire_after`; `leaf-keystore` under
the machine key; the risky Setting (b05-9).

## Core wave, second run (1 Dec 2026): what changed

**The second reader's findings on this crate, each checked in the code.**
- TAKEN, HIGH `envelope.rs` (parts of two seals of one binding could be mixed): the leaf (`leaf-crypto`) seals one part as one
  object and offers no seal of many parts, so the cut into parts stays here, the one place of the workspace. Each seal now draws a
  16-byte seal id, stored after the format byte and authenticated in every part. Test:
  `envelope::tests::any_mix_of_the_parts_of_two_seals_of_one_binding_does_not_open` (all 16 mixes of two 3-part seals).
- TAKEN, HIGH `keystore.rs` (an erase left the value's fingerprint in a pending deposit): `forget_values_of`, which every erase
  path calls, now also drops every pending deposit of the value, its sealed bytes and its wrapping key. Test:
  `tests::keystore_file::an_erase_leaves_no_fingerprint_and_no_pending_entry_of_the_value_in_the_keystore_file` (opens the
  keystore's file with the machine key and reads it).
- TAKEN, MED `keystore.rs` (a dropped deposit removed the masking entry a kept deposit of the same bytes needed): an entry of the
  index of known values now counts its holders; a dropped deposit gives back its own reference only. Test:
  `tests::keystore_file::a_dropped_deposit_leaves_the_same_bytes_masked_for_a_deposit_that_was_kept`.
- TAKEN, MED `custody.rs` (a version opened by its wrapping key alone): a kept value's seal is bound to the value's id and the
  version's own key. Test: `tests::second_reading::a_version_opens_only_through_the_record_of_its_own_value`. The version
  number is not bound: it is fixed after the deposit, and one key serves one version only.
- TAKEN, MED `custody/deposit.rs` (the bodies read a live keystore): `resolve_deposit` reads the deposit before the body;
  `put_resolved` and `rotate_resolved` take the resolved value and no keystore. `put_deposited` and `rotate_deposited` stay
  (the Gate's signatures) and call them. Test: `tests::second_reading::a_put_and_a_rotation_take_a_deposit_resolved_before_the_body`.
- TAKEN, LOW `envelope.rs` (a part too short to be any envelope of the leaf was accepted): `Envelope::from_bytes` parses each
  part with the leaf's parser; the baseline test `an_envelope_opens_only_with_its_key_purpose_and_binding` holds it.
- TAKEN, LOW `tests/two_phases.rs:154`: the rotation's stop test now drops and reopens a keystore on disk between the commit and
  the retire, and once more after it.
- TAKEN, LOW `tests/two_phases.rs:275`: the envelope is checked as one binary token (bin 8) in the stored form of a row.
- NOT TAKEN, the four HIGH on bytes written before the change of form (`keystore.rs:43,178`, `keystore.rs:624,630`,
  `lib.rs:109,154,181`, `lib.rs:181-193`): the brief of this run excludes them; no vault holds a keystore, a sealed file or a
  signed act of the new format yet.
- NOT TAKEN, MED `envelope.rs:98` (the seal draws the operating system's randomness): ARCHITECTURE rule 3 makes Secret the one
  notion that makes keys and draws randomness; a nonce from a host's entropy would change every seal's signature. A seam
  question for the lead.
- NOT TAKEN, MED `custody.rs:746` (a lend's id drawn at random): deriving it from the checked act's id needs the act's id in
  `LendAsk`, a field the Gate builds; a join for the Gate's builder.
- NOT TAKEN, LOW `custody.rs:285` (`row_body` beside `Draft::in_form`): `row_body` is the one call of `core_rows::form::encode`
  that the digest and the Gate's write share; the write itself is the Gate's.
- NOT TAKEN, LOW `codec.rs:86` (the one-binary visitor repeats `core-base`'s): sharing it means an edit of `core-base`, not mine.
- NOT MINE: the lines on `core-gate`, `core-gate-bodies` and `core-gate-read` (the Gate's builder holds them), and the MED lines
  on `custody.rs:518,533`, `deposit.rs:170`, `erase_after_commit.rs:128,142` and the archive and hand-over doors: the doors are
  built in Secret; what is missing is the Gate's call (the list at the top of the hand-in).

**The guards before a secret leaves** (`src/settings.rs`, the owner's ruling of 1 Dec 2026): three keys in Secret's own part of
the declaration, `setting_keys()`. `secret.reveal_needs_basis` and `secret.lend_needs_basis` (on, risky);
`secret.archive_carries_values` (on, normal: the Owner's export carries his secrets). An unreadable value reads as the strictest
(a basis needed; handles only). The Gate reads the values in force (`LeavingGuards::in_force`) and calls `reveal_under`,
`lend_under` and `write_custody_section_under`; `reveal`, `lend` and `write_custody_section` keep their signatures and read the
defaults. Each refusal names the Setting that would let it through. With a guard relaxed the receipt's basis reads
`GuardRelaxed`. `secret.no_sandbox` and `secret.no_recipient` name no Setting: no Setting can give the bytes a place to go.

**The ports.**
- The scan's recovery phrase (`src/scan/recovery_phrase.rs`, `src/scan/wordlist.rs`): the BIP39 English list copied as it is from
  `crates/oneiron-store/src/batch/secret_scan/wordlist.rs` (132 lines); the rule of `crates/oneiron/src/batch/secret_scan/shapes.rs`
  (`mnemonic`, the segments, the runs of one-word segments, the checksum) ported without its stream (a write reaches the scan
  whole). The checksum is SHA-256 by BIP39: `sha2 =0.11.0` (the leaf's release, already in the lock). The provider table (the
  first table) was already the old `PROVIDER_RULES`; checked row by row and marked.
- The scan's sensitive assignment (`src/scan/assignment.rs`): the old `detect()`'s generic rule, a value assigned to a
  credential's name in dotenv, shell, JSON or YAML, its literals copied as they are (FIX 7200, FIX 5392 rule 5); after the
  providers, so a provider's precise name wins at one start. Not brought: the blocklist (its entries file is data outside
  the old repository's Rust; a NEED for the lead if it is wanted).
- The key material of world keys (`src/world_key.rs`): a wrap for one machine's receiving key, bound to the world, generation,
  owner, policy revision and commitment; the key split by an erasable pad; the commitment checked after the open. Not ported,
  one line each in the file's head.
- The broker (`broker::use_through`, `broker::OutsideSend`): the send is a port the host fills; the answer and a refusal of the
  port are stripped of every form of the placed value, then every known value (each version) is masked.
- The value at rest under an erasable key: the deposit is the port; `src/custody/deposit.rs` names each old fix it holds.
- No row of the old broker that is a table of a provider's terms is brought, and nothing of `seat_login/siwc/` (the owner's
  ruling): Oneiron polices no person for a third party's terms.

**Where a stopwatch or a counter hangs** (none built): `envelope::seal_parts` and `open_parts`; `Keystore::save`;
`Keystore::mask_known_values`; `scan::find` (and `recovery_phrase::recovery_phrases` in it) and `lift`; `broker::use_through`
around the port's `send`; `custody::sweep_deposits` and `resume_retires`; `Keystore::open_world_key`.

## Core wave, third run (1 Dec 2026): what changed

- **A caller's basis never says that a guard is relaxed** (the second reader's HIGH on `custody.rs`). `RevealBasis::GuardRelaxed`
  and `LendBasis::GuardRelaxed` stay as the variant Secret writes on a row or a receipt (`relaxed_setting()` names the Setting:
  `secret.reveal_needs_basis`, `secret.lend_needs_basis`), but `reveal_under` and `lend_under` refuse a caller that names one as
  its basis, whatever the guards, with `secret.reveal_without_basis` / `secret.lend_without_basis` and the Setting's key in the
  text. Only the `LeavingGuards` the Gate hands in relax a guard, and only for a caller that names no basis. The variants could
  not leave the type: a Gate test builds a `LendRecord` with a `LendBasis` value, and the Gate's arguments carry the same type.
  `reveal` and `lend` stay, with every guard on. Tests: `tests/caller_basis.rs`, one per door.
- **Equal bytes of two kept values** (the second reader's HIGH on `keystore.rs`). An entry of the index of known values holds,
  per kept value's id, how many holders of that id need the bytes. A dropped deposit or an erase takes its own id's share; the
  mask names the least id that still holds the bytes; the entry goes with its last id. The keystore's contents are version 3.
  Property: `tests/equal_bytes.rs`, every order of two deposits of equal bytes, each kept, dropped or erased.
- **The nested strip** (MED, `broker.rs`): a run whose first decoding shows more of the value than its plain forms and the
  value itself go whole, so a second occurrence escaped otherwise does not stay. `StreamStrip` says it reads the plain forms
  and the offset cores only. The hex digit is `core_base::hex::nibble_any_case`. `plain_path` says a trailing `/` is an empty
  segment (refused, as the old `check_path` refused it). `watchable` is public, for a put meant for the broker.
- **Test data** (LOW): the two BIP39 vectors are made from their entropy in the test, and the word list is pinned by the SHA-256
  of `english.txt` as BIP39 publishes it; the broker's tests take the host from the test binding; the assignment fixtures say
  they are made up.
- **Not taken**, each with its reason: the three HIGH on bytes written before a change of form (`envelope.rs` format 2,
  `keystore.rs` contents, both reopen paths): no vault holds the new format, by this run's brief. MED randomness below the
  host (`envelope.rs`, `world_key.rs`) and MED the lend id drawn in the body (`custody.rs`): as in the second run, a seam question
  and a field the Gate builds. MED `broker.rs:284` the eligibility at put: custody keeps any value; the check is now public for
  the Gate. MED and HIGH lines on `core-gate`, `core-gate-bodies`: not this crate's files.

## Core wave, fourth run (1 Dec 2026): what changed

- **The cover check of the strip** (the second reader's HIGH on `broker.rs`). Nothing is counted any more. After the plain pass,
  `strip_uncovered` decodes what is left, up to `NESTED_DEPTH` layers of JSON and percent escapes, and keeps for every decoded
  byte the span of the answer it stands for. A match of the value in any layer is one the plain pass did not cover: the runs
  its bytes stand in go whole, and the check runs again; a match still found after four rounds leaves only the mark. A spelling
  equal to the raw value, and overlapping matches, can no longer pass. `strip_nested` keeps one rule: a run still escaped after
  `NESTED_DEPTH` layers goes whole. Property: `no_decoding_of_a_stripped_answer_holds_the_value_under_any_nesting_of_the_escapes_the_strip_reads`
  (4,000 random values and nestings, beside the strip in `broker.rs`).
- **`watchable` refuses a value that lies inside the mark** (`redacted`, `[redacted` ...): every stripped answer would hold it.
- **A pending deposit never takes the place of a settled kept handle** (the second reader's MED on `keystore.rs`). The mask and
  the scan's lookup (`known_secret_of`) name the least id that a settled version backs (its references outnumber its pending
  deposits on that entry); only when pending deposits alone hold the bytes, the least of their ids. The strict half, that a
  pending-only id is never given out, waits for the Gate: the keystore learns of a commit only at `sweep_deposits`, so between
  a put and the next sweep every new value is pending-only (see "For the lead").
- **Wiping** (the second reader's MED on `broker.rs`): the forms a dedup drops are wiped (`longest_first_wiping_repeats`), and
  the copies the wrapped and nested passes made are wiped before `strip_value` returns. The cloned plain array is gone.
- **Test data** (LOW): the assignment scan's test makes its made-up values at run time; the word list's digest is written by
  `core_base::hex::encode`.
- **Not taken**: MED randomness below the host and the lend's id: seam questions, as in the earlier runs. Lines on `core-gate`
  and `core-gate-bodies`: not this crate's files.

## Core wave, fifth run (1 Dec 2026): what changed

- **The cover check looks for every promised form** (the second reader's HIGH on `broker.rs`). In the answer and in each decoded
  layer, `decoded_matches` looks for every form `forms_of` gives (the value, its JSON escapes, its base64 forms and offset cores,
  its percent forms), and for the base64 forms also where blanks wrap them. Before, a layer was searched for the literal value
  only, so the value's base64 under a layer of escapes passed. The property test's oracle now also looks for the whole base64
  forms at every depth, and decodes with the tests' own decoder (`layer_decoded_apart`), apart from the strip's. A second test
  goes through the door the Gate calls: `a_placed_requests_answer_releases_no_base64_of_the_value_inside_a_layer_of_escapes`.
  Both fail with the old check (checked) and pass with the new one.
- **One scan for all hits** (MED): the hits are sorted, and a hit inside a run already found is not scanned again, so many hits
  in one long run cost one pass over its bytes, not one per hit.
- **Every rewrite sized before its first copy** (MED): the wrapped, nested and cover rewrites go through `with_spans_stripped`,
  which sizes its buffer exactly; the plain pass sizes for the most marks its shortest form allows. No buffer that holds a form of
  the value grows, so none leaves an unwiped copy behind.
- **The mask counts pending deposits once per call** (MED on `keystore.rs`): `pending_counts` is one pass over the deposits per
  `mask_known_values` or `known_secret_of` call; before, each matching window rescanned every deposit for each holder.
- **LOWs**: the assignment scan's stand-ins are made at run time; the strip's two decoders share one walk (`each_decoded`, type
  `Escape`).

## Core wave, sixth run (1 Dec 2026): what changed

- **The strip reads JSON's own blank escapes** (the second reader's MED on `broker.rs`): `json_escape_at` reads `\n`, `\r` and
  `\t` as their bytes, so the value's base64 wrapped by them inside a JSON string is found in the first decoded layer and its
  run goes whole. Before, the two characters stayed as they were, no layer held a blank, and the wrapped base64 passed. The
  tests' own decoder reads the same three. The door test
  `a_placed_requests_answer_releases_no_base64_of_the_value_wrapped_inside_a_layer_of_escapes` wraps the base64 every 20
  characters by `\n`, `\r\n`, `\t`, `%0d%0a`, and by real CR LF under a JSON and a percent layer. It fails without the
  mend, and also with the blank branch of `decoded_matches` and `holds_a_form` taken out (both checked).
- **One helper leaves the blanks out** (LOW): `blanks_left_out` gives the bytes without blanks and each one's offset; the
  quick check, the cover check and the wrapped pass call it.
- **An unknown value costs the scan's lookup no pass over the deposits** (LOW on `keystore.rs`): `known_secret_of` answers a
  fingerprint the index does not hold before it counts the pending deposits.

## The old-fix properties of brief 05, and the test that holds each

| property | held by |
|---|---|
| SC1 a write is scanned before it is kept; values only in custody | `a_write_is_never_refused_for_a_secret_the_value_is_lifted_and_a_handle_left`; `a_value_assigned_to_a_credentials_name_is_found_and_a_stand_in_is_not` |
| SC2 inputs stay sealed or become handles | `t27_a_held_put_that_is_refused_leaves_no_row_and_no_key`; `a_put_and_a_rotation_take_a_deposit_resolved_before_the_body` |
| SC3 the same value in every layout | `a_recovery_phrase_is_found_in_every_layout_and_prose_or_a_wrong_checksum_is_not`; `the_scan_finds_its_declared_patterns_and_leaves_prose_alone` |
| SC4 masking changes only the value's spans | `se_4_a_rotated_or_taken_back_value_stays_masked_also_after_a_restore`; `equal_bytes_of_two_values_stay_masked_as_a_value_that_holds_them_in_any_order_of_deposits_keeps_drops_and_erases` |
| SC5 streaming finds hits across chunk edges | the broker: `a_reply_in_parts_is_stripped_as_it_passes_also_where_an_edge_cuts_a_form`; the scan: fell away (a write reaches it whole) |
| SC6 memory reserved before allocation, no whole-input assembly | `StreamStrip` holds fewer bytes than the longest form, never the whole reply; buffers that hold a value are sized once (`envelope::open_parts`) |
| SC7 secret temporaries wiped | `debug_shows_no_key_bytes`; the wipe is by type (`Secret32`, `PlacedRequest`), not by a test |
| SC8 a release is a safe copy, a placeholder or a refusal | `a_use_sends_through_the_hosts_port_and_nothing_of_any_version_comes_back` |
| SC9 receipts and views carry no value | `se_1_secret_bytes_exist_only_in_custody_or_where_a_lend_or_a_reveal_put_them` |
| SC10 each use admitted at dispatch against the live grant and exact binding | `se_3_every_use_is_judged_when_it_happens` |
| SC11 one receipt per presentation | `se_3_every_use_is_judged_when_it_happens` (one admission, one receipt, one request) |
| SC12 every spelling of the value stripped, also after rotation | `every_form_of_the_value_is_stripped_from_an_answer`; `a_use_sends_through_the_hosts_port_and_nothing_of_any_version_comes_back`; `a_run_with_a_plain_form_and_a_second_escaped_occurrence_goes_whole`; `no_decoding_of_a_stripped_answer_holds_the_value_under_any_nesting_of_the_escapes_the_strip_reads`; `a_placed_requests_answer_releases_no_base64_of_the_value_inside_a_layer_of_escapes`; `a_placed_requests_answer_releases_no_base64_of_the_value_wrapped_inside_a_layer_of_escapes` |
| SC13 a lend and its receipt commit before bytes | `se_7_a_lend_hands_its_bytes_to_a_sandbox_and_never_to_the_caller` |
| SC14 a reveal delivers once | `se_7_store_15_only_the_holder_of_the_witness_key_proves_a_commit` (the ticket is consumed) |
| SC15 lends end; records stay until clean-up | `a_lend_ends_at_its_cutoff_and_its_clean_up_is_owed_until_seen_done` |
| SC16 rotated or taken back stay masked, no check-out through old records | `t27_a_take_back_retires_its_keys_only_after_its_commit_and_an_older_record_then_opens_nothing`; `t27_the_old_key_of_a_rotation_goes_after_its_commit_also_when_a_stop_cut_the_step` |
| SC17 erasure leaves no value or fingerprint | `se_6_an_erased_secret_leaves_no_fingerprint`; `an_erase_leaves_no_fingerprint_and_no_pending_entry_of_the_value_in_the_keystore_file`; `equal_bytes_of_two_values_stay_masked_as_a_value_that_holds_them_in_any_order_of_deposits_keeps_drops_and_erases` (an erase takes its own id only) |
| SC18 a key retired only after a recheck | `se_6_a_prepared_erase_that_is_never_finished_leaves_the_value_usable`; `a_dropped_deposit_leaves_the_same_bytes_masked_for_a_deposit_that_was_kept` (masked as the kept value, also after a reopen) |
| SC19 custody rows do not travel | `se_2_custody_rows_stay_on_one_machine` |
| SC20 shipments open only for the admitted recipient | `a_world_key_opens_only_for_its_machine_its_binding_and_its_pad`; `t26_what_is_sealed_for_a_machine_opens_only_in_that_machines_keystore` |
| SC21 carrier data verifies against the exact request | `the_rules_of_secrets_signed_acts`; `t27_a_value_that_must_travel_goes_sealed_for_the_machine_that_holds_custody` |
| SC22 a key is durable before data under it commits | `t27_a_held_put_that_is_refused_leaves_no_row_and_no_key` |
| SC23 read-only views agree with the writer | fell away here: Secret keeps no view; the Gate's reads are the Store's |
| SC24 restore applies no unproven evidence | `t27_a_put_cut_after_its_commit_is_kept_at_the_next_open` (a short answer touches no kept key) |
| SC25 owed work survives failure | `se_6_a_crash_between_the_commit_and_the_finish_is_completed_by_resume_erases`; `t27_a_put_cut_after_its_commit_is_kept_at_the_next_open` |
| SC26 stored marks match recomputed facts | fell away here: no stored mark of Secret is derived; the custody record is the one fact |
| SC27 one canonical form | `a_public_key_a_signature_and_an_envelope_write_themselves_as_one_binary`; `any_mix_of_the_parts_of_two_seals_of_one_binding_does_not_open` |
| SC28 mutations check slot, purpose and state | `the_two_lives_have_no_faults`; `a_version_opens_only_through_the_record_of_its_own_value` |
| T27 a refused row commit never destroys the only key | `se_6_a_prepared_erase_that_is_never_finished_leaves_the_value_usable` |

## The old broker's rules (`crates/oneiron-broker/src/`, 11,014 lines), row by row

Brought: the send is the host's port (`broker::OutsideSend`, with the old `send.rs` contract in its comment: verified TLS,
no redirect, no retry, no proxy, no decoding); a refusal carries no value (`error.rs`, held by `use_through` stripping the
port's refusal); the buffered strip of the raw value, `Bearer`, JSON escapes, percent forms and both base64 alphabets
(`strip.rs`, FIX 6103: `strip_value`, the trial's, now with the old offset cores: the value's base64 at any byte offset of a longer stream); base64 wrapped across whitespace and the nested decodings through percent and JSON
escapes to depth 3, a deeper run stripped whole (`strip.rs`, FIX 8560 and 11564: `strip_wrapped`, `strip_nested`); a reply in parts stripped as its parts pass, a form cut by an edge found whole (`send/reply_forms.rs`, FIX 6103: `StreamStrip`); the watchable rule (`strip.rs`: a value under 8 bytes, with `%`,
the redaction mark or bytes outside visible ASCII is never placed: `secret.value_not_watchable`); the plain path
(`call.rs`, `check_path`: no escape, no dot or empty segment, no fragment, checked before any key is read: `secret.path_not_plain`); the credential headers the
broker alone adds (`shape.rs`, `digest.rs`: `Placement`). Not brought yet, each a later piece:  the exact `https` origin and the request's own headers (`call.rs`, FIX 8558; NEW's request has no scheme and no headers yet); the request digest (`digest.rs`) is held by the type: `AdmittedUse` keeps the request private and `place` consumes it, so nothing changes it between the admission and the send; the one-hop download redirect (`send.rs`, `shape.rs`); the Git and LFS exchanges (`git_http.rs`,
`lfs_http.rs`, OSH-3). Not brought, by the owner's ruling: none of the old broker's rows is a table of a provider's terms
(its `Shape` rows are wire protocol, not where a login may live), so nothing is left out for that reason; nothing of
`seat_login/siwc/` is brought. The old crate holds no renewal of a login and no receipt per presentation: renewal is the
base host's (brief 26), and the receipt per use is Secret's `CustodyReceipt::Used` from `admit_use`.
mw-p2-1 | CONTRACT-GAP | medium | One more way to carry a value (the mail design's gap mail-4): `broker::Placement::BearerRenewed { issuer, path }`. The rule: the kept value of such a login is placed in no request of a caller (`place` refuses it); `renewal_request` gives the one request to its issuer with the value in the body (`grant_type=refresh_token&refresh_token=...`), and `place_renewed` places the short-lived value the Gate bought, with an answer stripped of both values. The refusal of `place` reuses the word `secret.wrong_secret`; a word of its own would say it better.
mw-p2-2 | SILENT | light | The two old doors that gave bytes to the caller (`hand_over`, `hand_reveal`), `LentValue`, `RevealedValue` and the check that believed a proof with no witness are deleted (the mail wave): `hand_over_to` and `hand_reveal_to` are the only doors. `percent_encoded` is public: the one percent encoder of the workspace.

## The mail wave, the second run of card T12's ports (Tue 1 Dec 2026)
Numbers on the builders' host (`RUNS=1 JOBS=6 tools/crate_seconds.sh core-secret`): check **0.41 s**, test **2.03 s**, **7,658** lines of Rust.
- mw-p2-s1 | CONTRACT-GAP | medium | `broker::release(keystore, placed, bytes)` is the one release of bytes that came back from outside: the placed value stripped in every form, then every known value masked, in text and in bytes that are not text (each run of text between the other bytes is screened; the other bytes stay). `use_through` and the Gate's broker both call it. A known value that is itself no text is not found: the keystore's masking reads text.

## The second core wave: the rule of a capsule class (the encryption switch's piece 4, Tue 1 Dec 2026)
**The class of a capsule that carries none (the lead's ruling after the second reading of the mend; it reverses the mend's "registered class").**
A capsule in the form that carries no class (exchange `0x0101`) is ALWAYS of its purpose's fixed class (`policy::unstamped_class`), at the seal and at the open.
No registration, present, absent or changed, moves the class an open judges by: no open is handed one, and a registration that states another class than its purpose's for such a capsule is refused as a registration (`in_inventory`), never obeyed.
A raised class is sealed only in a form that stamps the class into authenticated bytes (the list form), and that seal waits (`WaitsFor::NotBuilt`) until Secret may seal the list form.

`src/rule.rs`, a module that holds no secret bytes: the grammar of a rule (design version 2 of the switch, part 5), its one
stored form, the check of a list against it, the comparison of two rules, and what a list stands on (part 14). Every function
is pure and takes the catalogue's facts as values (`rule::catalogue_facts()` gives the build's, from `leaf-crypto`).
- cw2-c4-1 | CONTRACT-GAP | medium | the stored form of a rule is a Setting `Value`: `{grammar: 1, lines: [{kind, at_least, of_family or of_group, from, different}]}`; a rule has no stored bytes of its own any more (`Rule::to_stored` and `Rule::read_stored` went with the second reading: no caller, and the reader was not bounded); the policy carries it as an entry of its value. `Rule::read` looks at the grammar's version first and at nothing else under an unknown one; then it takes only what `Rule::to_value` writes (no other entry, no line twice, the lines in the order of their stored values, so that the one writing of a rule does not hang on the order of an enum in any build).
- cw2-c4-2 | CONTRACT-GAP | medium | a family or a group is known only when an algorithm of the catalogue handed in has it: today's build has four rows, so a rule that names `goppa-code` or `shared-secrets` is unreadable in it. The three kinds are the grammar's own (`KINDS`): a fourth kind is a new version of the grammar.
- cw2-c4-3 | CONTRACT-GAP | medium | `Rule::meets` reads the list strictly: an algorithm the catalogue does not have, one algorithm twice, or the algorithms in another order than rising by id (the one order the leaf's parser takes) is `Unreadable`, never counted, and is found so before anything is set aside for the list (`rule::check_list`). An algorithm counted as nothing that the list does not name changes nothing.
- cw2-c4-4 | CONTRACT-GAP | medium | the comparison is safe and not complete. `at_least_as_strict_as` is true only where every line of the other rule is covered; `Looser` says the other rule was shown at least as strict and this one was not, which can be two rules that mean the same. `Rule` and `Line` have no `Ord`: two rules are ordered by `compare` alone. `Strictness::of` is the fold piece 5 uses for two whole policies.
- cw2-c4-5 | CROSS-NOTION | light | the "stands on" line is written in the leaf's stored names ("module-lattice"); the words a person reads are the picker's (the switch's piece 12).
- cw2-c4-6 | TYPE-GAP | light | a pack's algorithm (piece 15) is to add to a line's count and never to its different families; `AlgorithmFacts` has no mark for it, so `Line::holds` counts the family of every part.
- cw2-c4-7 | CONTRACT-GAP | light | not here, by the brief: the policy record, its Setting key, the classes, the eight conditions of an act (piece 5). The default rule and the default list are `Rule::default_of_the_build()` and `rule::DEFAULT_LIST`.
Tests (`src/rule/tests.rs`, 8, 1.2 s on the builders' host), by brute force over every list of the four rows and two parts that are no row (64 lists, each under every set counted as nothing): adding a part never turns "meets" into "fails"; the comparison never calls a looser rule stricter (every pair of the 528 one-line rules and of the 406 small rules of one and two lines); two families never cover two groups; an unknown grammar version or name is unreadable; only the one writing of a rule is read; today's list meets the default rule and X25519 alone fails it; the "stands on" line of the design's presets.

## The second core wave: key handles per record (the encryption switch's piece 6, the part in Secret, Tue 1 Dec 2026)

Built: `core_secret::{AlgorithmId, AlgorithmFacts}` at the root (the one door to the leaf's catalogue); `ReceivingKey::parts`
(the public bytes of today's two parts under their ids); `Keystore::make_part_key` and `Keystore::part_key`
(`src/keystore/part_keys.rs`, with the text on how a part's private key is made); `algorithm_id_form`, the stored form of
the id for a field of a signed record. Tests: `src/tests/part_keys.rs`, 8.

- cw2-c6s-1 | CONTRACT-GAP | heavy | no entry opens a capsule's part with a handle yet: `make_part_key` and `part_key` give handles, and the open of a part (the leaf's `Algorithm::decapsulate` with the kept private half) is the capsule builder's (pieces 2, 3 and 7). For generation 1 it needs the two private halves in the providers' forms, and the leaf gives them only inside `HybridSecretKey`: the leaf must give a part's private bytes from the receiving seed, or open a part with that key.
- cw2-c6s-2 | CONTRACT-GAP | medium | a later part key is kept in its provider's own private form (the catalogue's size), not as a 32-byte seed expanded again on every use: a seed expanded through a provider's key generation gives another key the day a provider draws in another order. A FrodoKEM-1344 key so adds 64,618 bytes to the keystore file, which is written whole on every change.
- cw2-c6s-3 | CONTRACT-GAP | medium | the part keys follow the rest of the keystore's contents under the same version byte, and only when there is one. A build before this one refuses a keystore that holds a part key (`secret.keystore_damaged`) and does not drop the key at its next save; it opens every keystore that holds none.
- cw2-c6s-4 | CONTRACT-GAP | medium | a part key is never dropped here: a retired key record's private half stays in the keystore until an entry to erase it is built with the retirement (piece 6 in Machine says when no live capsule names the record).
- cw2-c6s-5 | SILENT | light | `Keystore::part_key` makes the receiving key from its seed on each ask that no kept part key answers (one ML-KEM-1024 key generation); an open that asks per capsule may want the two public halves kept in memory.
- cw2-c6s-6 | CROSS-NOTION | light | the handle of a part key is the id of (algorithm id, public bytes) under `secret.part_key`; Machine's key record id is its own id of the stated record. Neither is derived from the other: the join is the public bytes.
- cw2-c6s-8 | TYPE-GAP | medium | the leaf's `AlgorithmId` has no serde form (the leaf names no serde), and a key record holds the id in a signed form: `core_secret::algorithm_id_form` writes it as the plain newtype of two bytes would (`#[serde(with = ...)]` on the field). If the leaf gives its id a serde form of its own, this module goes.
- cw2-c6s-7 | TABLE-GAP | light | the other kinds of recipient keep no private half in a machine's keystore, and nothing here makes a key for them: a recovery root's is derived from the paper secret, a host's is in the supervisor's custody, an escrow holder's is the holder's, an outside intake has only a public half.

## The second core wave: the crypto policy (the encryption switch's piece 5, Tue 1 Dec 2026)

Built: `src/policy.rs`, a module of pure functions that holds no secret byte. The record (`Policy`, `ClassPolicy`, `Span`,
`PayloadCipher`, `Close`; stored form `Policy::to_value`, read by `Policy::read`); revision 1
(`Policy::default_of_the_build`: today's two parts and today's rule in every class); the key (`policy::key()`:
`vault.crypto_policy`, risky, at the vault, on every machine, the live vault's choice on restore, ordered and never merged,
absent as the strictest end) with what Secret supplies for it through Setting's seam (`policy::supplied_rules()`: the order
`no_wider` and the check `check`, the eight conditions of the design's part 8); the class of a capsule (`class_of`); and the
read every seal and every open of a capsule is handed (`PolicyRead`, `PolicyStanding`, `WaitsFor`). In `src/envelope.rs`:
`seal_for`, the ONE place that seals to a public key, answering `Sealing::Sealed` or `Sealing::Waits`; `seal_for_machine`
is `seal_for` with the class "between your machines"; the two constants and the fixed object epoch are gone.

Who seals to a public key, each through `seal_for`: `seal_for_machine` (the hand-over's image, from
`core-gate-bodies/src/core_body/replica.rs`), `world_key::seal_world_key`, `custody::seal_value_for_custody`. No crate but
this one names the leaf. Who opens a capsule, each handed the read: `Keystore::open_sealed_for_this_machine`,
`Keystore::open_world_key`, `custody::deposit_travelled`.

The stored form of the record, the value of the Setting:

    { grammar: 1, revision: n, marks_seen: k, counted_as_nothing: [id], withdrawn: [id], signed_as: f, closes: "acknowledged" | "anyway" (only in a close),
      classes: { "kept-for-years": class, "between-your-machines": class, "to-someone-else": class },
      payload_cipher: { written: suite id, read: [suite id] } }
    class = { rule: the rule's value, written: [id], read: [span], leaving: [span] }      span = { list: [id], from: epoch, to: epoch }

Every list stands in its one order (ids rising, spans by their stored values), none twice; the grammar's version is read
first; no entry the grammar does not have is taken; no epoch lies past the record's own revision.

- cw2-c5-1 | CONTRACT-GAP | heavy | the key is NOT yet in the table of keys: `settings::setting_keys()` does not hold it, because the Gate's tables are built with `KeyTable::build`, which refuses a key that names a supplied rule. The join is two lines (`KeyTable::build_with(keys, core_secret::policy::supplied_rules())` in `core-pack`, `policy::key()` beside Secret's other keys). Until then no vault holds the key, and the two callers in the Gate's bodies hand `PolicyRead::never_changed()` (marked `TRIAL[cw2-c5-policy-1]`): a join that adds the key and leaves those two would seal and open under revision 1 whatever the vault's policy says.
- cw2-c5-2 | CONTRACT-GAP | heavy | the read is a value the Gate hands in (`PolicyRead { value, standing, restored_copy }`), so the guard is as true as the read: Secret sits below Setting and Replica and fetches nothing. `PolicyStanding` repeats Setting's `SlotStanding` name for name.
- cw2-c5-3 | CONTRACT-GAP | heavy | THE QUEUE: Secret keeps no seal that waits. `seal_for` seals nothing and takes nothing and answers `Sealing::Waits(why)`; the plain bytes stay the caller's (`seal_value_for_custody` borrows its value for that). The work that asked stays owed as a wait of the kind `secret.seal_waits_for_policy`, which the key's change hook names in `waits_cleared`. A caller that cannot wait calls `Sealing::sealed()` and gets the refusal `secret.seal_waits_for_policy`, which names the Setting and what ends the wait.
- cw2-c5-4 | CONTRACT-GAP | heavy | condition 6 is judged as far as two values allow: points leave the coverage only from "leaving", and only in an act that states `closes`. That every machine acknowledged the window is a fact among the act's ancestors, which seam 2's check is not handed; so under a Grant NO close counts (stricter than the design's condition 8), and the Owner's `closes: acknowledged` is his statement. The switch's piece 9 hands the acknowledgements in.
- cw2-c5-5 | CONTRACT-GAP | heavy | the check is handed no value before for the first signed act on the place and for the rooting's act. So it knows its own default (revision 1), and the Owner's first act at a revision above 2 is taken as it stands alone (conditions 3 and 4): the strict chain starts at the first signed act.
- cw2-c5-6 | CONTRACT-GAP | heavy | two builds answer alike, or the older one stops: a value a later build may have written (a grammar, an algorithm, a family or a cipher this build lacks: `Unreadable::may_be_a_later_builds`) counts here whoever signed it and is unreadable here; this build then seals to no public key and opens no capsule. A value malformed in grammar 1 is refused by every build. A list's length is bounded by the leaf's `MAX_PARTS`, not by this build's catalogue.
- cw2-c5-7 | CONTRACT-GAP | medium | the open reads the coverage of the value in force whatever the standing (a wait or a conflict stops the seal, not the open) and in a restored copy too. Under a policy that cannot be read no capsule opens (`secret.capsule_point_not_read`); the capsule is not consumed. A capsule of a revision this machine has not heard of waits the same way.
- cw2-c5-8 | CONTRACT-GAP | medium | condition 2 with one number: `signed_as` is the lowest format of the core's signature the NEXT act must carry, and every act this build proves carries `SIGNATURE_FORMAT` (1). The rule and the list per use of the design's part 12 need the kind "hash-based", which grammar 1 does not have (the switch's piece 11). Stating `signed_as: 2` before format 2 exists leaves a policy no later act of this build can change.
- cw2-c5-9 | CONTRACT-GAP | medium | the record holds no digest of the act before: the signed act names the heads it saw, and a function of two values could not check a digest.
- cw2-c5-10 | CROSS-NOTION | medium | `class_of(by_role, declared)` takes the class the recipient's role gives as a value: the role's type is in `core-machine`. Today's capsules (`0x0101`) carry no class stamp; the stamp is the list form's (the switch's piece 3), and each entry that seals or opens states its class.
- cw2-c5-11 | CONTRACT-GAP | medium | this build seals one list, today's two parts as `0x0101`, with one payload cipher. Where the policy in force writes another list for the class or another cipher, the seal waits (`WaitsFor::NotBuilt`): never a capsule under another list than the policy's, never one this build's own open would refuse. What is sealed under a key of this machine uses no public key and reads no policy.
- cw2-c5-12 | SILENT | light | the check runs at every read of the slot (Setting's choice) and reads both values from their stored form each time: for a policy of s spans about s squared comparisons. Spans of one list may overlap or touch; the record does not force one writing of a coverage.
- cw2-c5-13 | CONTRACT-GAP | light | the order of two policies is the rule's comparison class by class with the two id lists as supersets; it is safe and not complete, so the taint line holds a policy whose rule cannot be compared with the default.

Tests: `src/policy/tests.rs`, 16 (0.6 s). The check is proved in Setting's own fold (`core-setting` is named for tests
only), with Secret's rule handed in beside the key, on two machines that hear the same acts in two orders: one test per
condition, each with refused acts of its own and the same act counting where the Owner may do it; and one sweep that
hears six acts in each of the 48 orders that keep an act after what it saw. Twenty-three changes of the policy's code
were tried against the tests: 22 failed a test at once, and the one that passed (a seal under a payload cipher this
build's open does not read) has its own line in the seal's test since.

## Second core wave: the inventory's registration half, and the mends after two second readings (1 Dec 2026)

The encryption switch's piece 7, the registration half (design version 2, part 9): `src/inventory.rs`. The one place
that seals to a public key (`seal_for`) answers the capsule WITH its registration (`Registered`); the capsule leaves
that value only through `into_parts`, which gives the registration with it. The body that asked stores both in one
batch (the registration as a row of the kind `secret.capsule_registration`, found by the capsule's id). The one read
is `ways_to_every_key`. Not built here, and standing on that read: the question, the dry run, the preview, the close's
reconciliation.

Mended in the same run, each with its test: the key handles after their second reading (the keystore's tail is checked
on borrowed bytes before a key is copied and an algorithm of no row is refused; `part_key` asks the catalogue first; an
occupied handle is refused and a failed save leaves no next file; the draw is handed in; the old keystore is written
by its test; opened contents are held wiped), and the crypto policy after its second reading (a capsule's class is
worked out alike at the seal and at the open; a value counts unread only in a higher grammar with the fields every
grammar keeps; the first act states revision 2; the open asks for the payload cipher; lists are bounded before they
are collected; an unproved "acknowledged" lets no point leave; a signature line this build cannot sign to is refused).

inv-1 | CONTRACT-GAP | heavy | a registration's kind of row is declared nowhere yet: it must TRAVEL with the row that carries its capsule, and Secret's `kinds()` lists only rows that stay on one machine; the Gate's tables declare it at the join
inv-2 | CONTRACT-GAP | heavy | no caller stores a registration yet: the one caller outside this crate (the hand-over's image) takes the capsule out of the pair and drops the registration, marked `TRIAL[cw2-c7-inventory-1]`
inv-3 | CONTRACT-GAP | medium | seam 3: `declared_class` takes a slice of `core_decls::secret::SealedFormatDecl`, which stands in for the field `sealed_formats` of a pack's declaration (`TRIAL[cw2-c7-inventory-1]`)
inv-4 | TYPE-GAP | medium | today's capsule carries no class, so a class its open cannot work out (a recipient that is no machine, under a purpose that declares nothing) is not sealed: the seal waits (`WaitsFor::NotBuilt`) until the list form, which carries the class, is sealed
inv-5 | TYPE-GAP | medium | a registration's key records are the handles of the parts of the recipient's receiving key (generation 1); a list that names another algorithm needs Machine's key records handed in
inv-6 | SILENT | medium | a registration of the kind `InContainer` names the real recipient: it belongs in the Owner's rows and never rides the container it describes
inv-7 | CROSS-NOTION | medium | a close that claims acknowledgements lets no point leave until the acknowledgements are handed to the policy's check (the switch's piece 9); the Owner closes with `anyway`
inv-8 | TYPE-GAP | light | the seal of a capsule still draws from the operating system inside this crate (`envelope.rs`, the seal id and the leaf's seal); only key generation takes a handed-in draw
inv-9 | DOCS-DIFFER | light | the design's "where it lives" is here the purpose and a digest of the purpose with the binding; the row itself is the one committed in the same batch

Twelve faults were put into the inventory's code and run against its tests: ten failed a test at once, and the two
that passed (a registration bound to its purpose alone; a key's commitment made under the capsule's purpose) each
fail a line of the tests since.

## Second core wave: the client of a login that renews itself, and the mends of the inventory's reading

Builder r1-renewal-1, Tue 1 Dec 2026. Two pieces: `src/renewal.rs` with its tests (`src/tests/renewal_client.rs`), and
ten mends of the second reading of the inventory's hand-in, one commit each, each test written first.

Old code read for the renewal (the old engine at fc850abbb26): `crates/oneiron/src/connector_key/setup.rs`
(`exchange_google_refresh`, `StoredGoogleGrant`, `GrantAccess`) and `crates/oneiron/src/connector_key/setup/microsoft_code.rs`
(`refresh_stored_microsoft_grant_at`). What they did, and what is here:
- The old grant was ONE kept value, a JSON text of the refresh value, the client's id and the client's secret. Here the
  client's secret is a kept value of its own (`Placement::ClientSecret { issuer }`), the login's placement names it by
  its handle (`Placement::BearerRenewedByClient`), and the id stands in the row.
- The old form of the renewal is kept: `grant_type`, `refresh_token`, `client_id`, and `client_secret` when there is one,
  in the body, percent-encoded.
- The old engine exchanged at every call and kept no short-lived value ("presented once and never kept"), so it had
  no rule of expiry. Here: `renewal_due`, with the Setting `secret.renew_ahead_seconds`.
- The old Microsoft refresh wrote a newer refresh value back to custody after the door returned. Here:
  `deposit_replaced`, then `replace_deposited`, in the two phases of card T27.

ren-1 | CONTRACT-GAP | medium | a placement cannot change after its put: a login whose client's secret was ERASED (not rotated) is connected again by a new put, under a new handle
ren-2 | SILENT | medium | an issuer that replaces the kept value at every renewal adds one version entry (without sealed bytes) to the custody row and one fingerprint to the keystore's index per renewal; dropping the entries of versions whose keys are retired is a custody change of its own
ren-3 | TYPE-GAP | light | the issuer's answer is read for three members without a JSON parser (none below the host): a value with an escape in it reads as absent, and a member of the same name inside a nested object is taken
ren-4 | CONTRACT-GAP | medium | a replaced value whose commit is lost is dropped by the sweep of deposits; the old value is then sent once more, and an issuer that refuses it ends the login. The Gate can keep the deposit across a reopen by naming it in its open act
ren-5 | SILENT | light | after `end_login` the wrapping key of the ended version stays in the keystore until the Owner's rotation retires it (`retire_after` keeps the newest version's key of a kept value); the row holds no sealed bytes of it
ren-6 | DOCS-DIFFER | light | the renewal sends no `scope` (the old Microsoft refresh sent the stored one): the issuer keeps the scope the login was granted
ren-7 | CROSS-NOTION | medium | `secret.renew_ahead_seconds` is declared beside its rule (`renewal::renew_ahead_key`) and is not in `settings::setting_keys`; until the Gate's table declares it, the Gate reads the default of 60 seconds
ren-8 | CROSS-NOTION | heavy | the Gate's renewal step is as it was: it hands in no client's record, reads the answer itself, keeps no expiry and commits no replaced value. A login of a confidential client is refused there with `secret.client_not_connected` until the join
inv-10 | CONTRADICTION | medium | a purpose declared "kept for years" makes no capsule today: a capsule without a class has the one class of its purpose, "between your machines", so seam 3 reaches the seal as a wait and no registration until the list form is sealed
inv-11 | TYPE-GAP | medium | CHOICE: a key's commitment stays core-base's one digest (`Id::of`), whose BLAKE3 state is not wiped when it ends, so the last block of the key stays in the hasher's buffer until that memory is used again. The framing of an id is core-base's rule and is not written a second time here; Secret wipes the key's own buffers. Needed: a digest for secret input in core-base (blake3's `zeroize` feature), then `KeyCommitment::of` and `WorldKey::commitment` call it
inv-12 | TYPE-GAP | medium | inv-8 is mended in part: `seal_for_from` seals to a public key with every random byte from the draw handed in, and the save that `make_part_key` reaches draws from its draw (`envelope::DrawRng` gives a draw to the leaf's seal; `rand_core` is a direct dependency for the trait). The entries WITHOUT a draw (`seal_for`, `seal_for_machine`, `seal_world_key`, `seal_value_for_custody`, `Keystore::save`) still draw from the operating system: their callers in the Gate's bodies hand no draw yet
inv-13 | CONTRACT-GAP | light | a world key's wrap seals a form of the key (split by its pad), so it goes through the crate's inner door `seal_registered`; every caller outside the crate seals a wrap only around the key's own 32 bytes

## Second core wave: the mend after the second reading of the renewal piece

What changed, by the reading's lines; the points left open are below, one line each.

- REVERSED by the second mend (below): an open is handed no registration; a capsule that carries no class is of its purpose's fixed class (`Keystore::open_sealed_for_this_machine`, the one open; `policy::class_at_open` and `open_registered_for_this_machine` are gone).
- A seal takes no key record (`NO_KEY_RECORD_HANDED`) or ONE active set of them (`inventory::key_records_of`); a declared class that conflicts with the role refuses it (`policy::class_for_seal`); the class and the policy are resolved before a key is read.
- A stored envelope is read by one borrowed walk (`envelope::Frames`, `envelope::whole_parts`); a policy's spans and ciphers are judged before they are collected.
- A hash of secret input goes through `Id::of_secret` of `core-base`.
- A renewal: `broker::place_renewed_for_client` refuses a short-lived value that repeats the kept value or the client's secret and strips both from the answer; `renewal::read_renewal_answer` reads one whole JSON object from its top level; the commit of `renewal::end_login` owes `WORK_RETIRE_KEYS`.
- A draw handed in: `seal_for_machine_from`, `seal_world_key_from`, `custody::seal_value_for_custody_from`, `custody::deposit_from`, `custody::deposit_travelled_from`, `Keystore::save_with`, and `renewal::deposit_replaced`.

mend-1 | CONTRACT-GAP | heavy | CLOSED by the second mend: no open takes a registration; the join keeps the registration's row with the capsule for the inventory's read (`in_inventory`, `ways_to_every_key`) and hands it to no open
mend-2 | CONTRADICTION | medium | Secret does not seal the list form, on purpose: the leaf's combiner of a list's parts is to be read from outside the project first; until then `seal_under` answers `WaitsFor::NotBuilt` for every list but today's two parts, and the reader refuses a capsule in the list form before any key
mend-3 | ORDER | medium | the transition of a signed policy value: no vault holds a signed value of `secret.crypto_policy` (the Gate does not declare the key yet), so the fold as it stands is the first that any signed act is judged by, and from the commit that declares the key a change to what the fold counts is a new grammar version, never another reading of grammar 1
mend-4 | TYPE-GAP | medium | `Registration::key_records` holds ids of Machine's signed key records and nothing is stored yet: the join hands one `HandedKeyRecord` for each part from Machine's active record of the recipient, the purpose `machine.receives_sealed` and the algorithm (its id, its recipient's id, its purpose, its algorithm, its key's bytes, whether its state is active); a key too large to travel in an act is handed by its fetched bytes
mend-5 | TYPE-GAP | medium | still drawn from the operating system inside Secret, each a form another crate calls: `seal_for`, `seal_for_machine`, `seal_world_key`, `custody::seal_value_for_custody`, `custody::deposit`, `custody::deposit_travelled`, `custody::put`, `custody::rotate`, `Keystore::save`, and what makes a key or an id (`generate`, `try_generate`, `receiving_key`, `file_key`, a file key's name, a lend's id, the commit witness's key, an archive's seal); the variants that take the draw stand beside the first six and `save`
mend-6 | TYPE-GAP | medium | CLOSED by the second mend (mend2-1): `Id::of_secret` overwrites the hasher and the output reader through the hash crate's `zeroize` feature
mend-7 | FAULT | light | a seal to a public key whose draw gives no bytes is refused with `secret.receiving_key_unreadable` (the leaf's error of a seal is mapped to one word); a word of its own, as a deposit has (`secret.draw_gave_no_bytes`), is not built
mend-8 | CONTRACT-GAP | medium | `renewal::end_login` and `renewal::replace_deposited` give a row and a receipt and cannot owe work themselves: the body that commits either owes `WORK_RETIRE_KEYS` with the value's id in the same batch, as a rotation's body does
mend-9 | TYPE-GAP | light | a number of `expires_in` is read when it is a run of digits, bare or as a string; a fraction or an exponent reads as no life named, and the value is then placed until the far side refuses it
mend-10 | CONTRADICTION | medium | CLOSED by the second mend: the seal's wait and the open's fixed class are one rule (the three sentences at the top of the notes on classes); a capsule under a raised class exists only in the list form, which stamps it
mend-11 | CONTRACT-GAP | light | `Keystore::open_world_key` opens under the purpose's fixed class as every open does; a wrap of another class is the list form's

## Second core wave: the second mend of Secret (the second reading of the mend)

What changed, by the reading's lines; the points left open are below, one line each.

- The class of a capsule that carries none: the three sentences at the top of "The second core wave: the rule of a capsule class". `Keystore::open_sealed_for_this_machine` is the ONE open again; `in_inventory` refuses a row that states another class than its purpose's.
- `broker::place_renewed` is `place_renewed_for_client` handed no record: a login that names a client's secret is refused there (`secret.client_not_connected`).
- An issuer's answer: one bound of depth before every descent (`renewal::Json::skip`); names and the error code are compared as what they stand for on borrowed bytes (`renewal::decoded`, `renewal::stands_for`).
- `PlacedRequest::strip_answer` and `broker::release` wipe each intermediate copy.
- A stored envelope is judged on borrowed bytes and copied once after (`Envelope::from_borrowed`); the conditions the leaf's open holds a header to are asked before the receiving key is derived, against the one policy value the open uses (`envelope::with_open_policy`, `Envelope::opens_as_a_capsule`).
- A world key's wrap resolves the policy first; a stored policy is judged whole (all three classes, every epoch) before a list is collected (`ClassPolicy::check`, then `ClassPolicy::collect`); a stored list and a typed list pass ONE check (`rule::check_ids`).
- Key records are matched against the slot the caller expects (`CapsuleContext::expected_slot`), each with its own id.
- A deposit whose save fails is rolled back; an occupied wrapping handle is refused (`Keystore::make_wrapping_key_from`).

mend2-1 | TYPE-GAP | light | `Id::of_secret` is mended in core-base with the lead's word: the hash crate's wiping feature is on (no new package in the lock file), the digest is read through the output reader, and the reader and the hasher are overwritten by `zeroize`; what stays a best effort is a copy the compiler or the processor made on the way, which no crate reaches
mend2-2 | TYPE-GAP | medium | `TRIAL[cw2-c9-secret-2]` (`envelope::header_stands_under`): the leaf holds a header to an open's policy only inside its open, after the key; Secret asks the same conditions on the header alone, a second writing of them that goes when the leaf gives the check
mend2-3 | TYPE-GAP | medium | the borrowed frame walk still reads each header through the leaf's owning `Header::parse_prefix` (the leaf copies the header's fields and encodes it); a reader of the leaf that only validates on borrowed bytes is the leaf's to give, and Secret then calls it in `envelope::whole_parts` and `Envelope::every_capsule_point`
mend2-4 | CONTRACT-GAP | medium | CHOICE: the door without a client refuses a confidential login with the word of the checked door handed no record (`secret.client_not_connected`), one mechanism; its text tells the Owner to connect the client's secret, which is not the fault when the caller only left the record out
mend2-5 | CONTRACT-GAP | medium | CHOICE: the slot a set of key records is matched against is a field of the seal's context (`expected_slot`: the recipient's id in the notion that holds key records, and the key's purpose there); a set handed with no slot named is refused; Secret cannot check that the slot is the right one for the receiving key, only that the records state it
mend2-6 | ORDER | light | a wrap of a world key asks the policy's wait twice, once before the key is hashed and once in the one body of every seal; both read the same value handed in
mend2-7 | ORDER | light | where one malformed policy value holds two faults, the fault reported is still the first in the order the reader always walked; a stored list that holds both a value that is no id and an unknown algorithm before it now reports the value that is no id (the length and the ids are judged before the one check of ids)
mend2-8 | FAULT | light | no test can show that a freed buffer was wiped or that a list was not allocated: the lines on `broker.rs:291`, `policy.rs:406` and the names of `renewal.rs:334` are held by the tests of their verdicts and by the code as read

## Second core wave: the third mend of Secret (the reading of the second mend)
The reading's lines that are Secret's, each mended with a test seen failing first where a test can show it; the tests are in `src/tests/third_mend.rs`.
- Headers are judged through the leaf's two key-free readers: `HeaderRef` in the stored envelope's preflight and in the walk over capsule points (nothing is allocated before the extent check), `OpenPolicy::check_header` before any key. `TRIAL[cw2-c9-secret-2]` (`envelope::header_stands_under`) is gone; notes mend2-2 and mend2-3 are answered.
- `broker::release` masks kept values on windows of the answer's BYTES (`Keystore::mask_known_bytes`): a kept value that is no text is masked where it stands.
- The three values of a placed login are stripped in ONE pass (`broker::strip_values`), and what is left is held to the forms of all three.
- A stored envelope that arrives in pieces (hex text, a list of numbers) is judged frame by frame as it is read (`envelope::judged_so_far`, through `one_binary!`).
- A stored rule is judged on the borrowed value (`Rule::check`); the three rules of a policy are built after all three classes passed.
- No key record carries a flag `active`: the seal looks the slot up in the state handed in (`ActiveKeyRecords`).
- A deposit that is rolled back has ONE rollback (`Keystore::roll_back_deposit_just_made`), which takes the index's key away where the deposit made it.
- The header check before a key stands in the one open of parts; the receiving key is derived only when that open asks for it. A world key's wrap resolves the policy once. An occupied wrapping handle is refused by its own word.

mend3-1 | CONTRACT-GAP | medium | the list form is HELD ON PURPOSE (the reading's MED on `envelope.rs:137`): a canonical explicit list that the leaf accepts with the right class, even a list of today's two algorithms, is refused at Secret's reader (`envelope::is_opened_here`), and its seal waits; this is the lead's hold on the list form, not a working reader of it
mend3-2 | TYPE-GAP | medium | LIMIT of `Id::of_secret` (the reading's MED on `fingerprint.rs:98`, written in its doc line): the wipe reaches the hasher and the output reader, not the hash crate's own intermediate outputs; for a framed input over one chunk (1,024 bytes) with a tail, blake3 1.8.8 replaces an output that holds the last block of the tail (at most 64 bytes of the parts) without wiping it; a key of 32 bytes or a short kept value stays within one chunk and never meets it; a kept value longer than about 1,000 bytes does
mend3-3 | CONTRACT-GAP | medium | CHOICE: what proves that a key record is active is a trait Secret asks (`ActiveKeyRecords::active_set`, the slot's lookup), which the notion above (Machine) implements for its folded records; Secret still cannot tell Machine's state from another implementation, so the proof is the join's to hand; a state that answers nothing for the slot is refused, and "no record handed" is the case of no state handed
mend3-4 | SILENT | light | the text door `Keystore::mask_known_values` keeps whole characters (it gives a `String`): a kept value that is no text and stands inside a text at no character boundary is not masked by it; bytes from outside go through `broker::release`, which uses the bytes door
mend3-5 | ORDER | light | a stored envelope in pieces is judged when a frame's last byte arrived: a frame is read to the length it claims before its header is judged (bounded by what the input holds), and the format byte is judged with the first frame's length (after 21 bytes); `PublicKey`, `Signature` and `ReceivingKey` keep the reading they had, which collects a list of numbers of any length before it refuses it
mend3-6 | FAULT | light | no test can show that a rule's vector of lines is not built before the policy passed (`policy.rs:283`): no verdict changes; the line is held by the code as read
mend3-7 | FAULT | light | NOT DONE, two LOW lines of the reading: `custody/deposit.rs:100` (the two doors of a travelled deposit repeat two lines; a shared body is longer than the repeat, and the door without a draw goes when its callers move); `renewal.rs:273` (the escape table stands in `Json::string`, in `decoded` and, as a subset, in the broker's strip: three readers with three policies, strict, decoding and permissive; one primitive under them is a change through two files that no line of the brief sizes)
mend3-8 | ORDER | light | answered: note mend2-6 (a world key's wrap asked the policy twice): the one body of every seal is two steps, `envelope::resolved` and `envelope::seal_resolved`, and the wrap calls the first once; what its test observes is the order of the answers, and that nothing is hashed or split before a wait is held by the code as read
mend3-9 | ORDER | light | the header check before a key stands in the one open of parts (`envelope::open_parts`), for every part before its key supplier is asked at all; the keystore derives the receiving key inside that supplier, so `Envelope::opens_as_a_capsule` and the keystore's own preflight are gone; the check reads each header with the leaf's owning reader (a copy of the header's fields, no ciphertext), since `OpenPolicy::check_header` takes a `Header`
mend3-10 | CONTRACT-GAP | light | a new refusal word, `secret.wrapping_handle_occupied`: a deposit whose draw repeats the seed of a kept wrapping key's handle (it was refused with `secret.draw_gave_no_bytes`); a host that maps Secret's words to text for a person has one more to map

## Second core wave: the fourth mend of Secret (the reading of the third mend)
The rule. What leaves is judged ONCE, on its final bytes, and fails closed: after every mark is written, the bytes are searched for every value handed in plain (in the forms the strip reads) and for every value the keystore knows (at any byte, also under the escapes the strip reads), and on a match nothing of the answer is handed on (`secret.answer_withheld`). A mark never cuts a character of an answer that is valid text, and a value that holds a mark's text is refused where it would be kept (`secret.value_holds_a_mark`). One body owns that end (`broker::released`, its check `broker::holds_a_value`), and every door of release and strip ends in it. The tests are in `src/tests/fourth_mend.rs`, each seen failing first.
- The doors and their end: `broker::release_all` (new: the placed request's three values, every value a caller holds in plain, and the keystore's, at once; it answers `Result`), `broker::release`, `broker::strip_value`, `broker::strip_values`, `PlacedRequest::strip_answer`, `Keystore::mask_known_bytes`, `Keystore::mask_known_values`, `broker::use_through` (the answer, and the sentence of a port's refusal), `StreamStrip::feed` and its end. A door that answers with bytes gives `broker::WITHHELD` (the word's text) for a withheld answer, or nothing where a value stands in that word itself.
- A kept value that is one byte of a two-byte character, in an answer of valid text: the answer is WITHHELD WHOLE, never broken. The mask does not cut the character, so the byte is still in what would leave, and the promise is on the bytes that leave.
- Where a value that holds a mark's text is refused: `custody::deposit_for`, the one door by which a value enters custody (a put, a rotation, a travelled deposit), before anything is made; and `broker::watchable` for a value to place (so also the short-lived value a renewal bought).
mend4-1 | CONTRACT-GAP | medium | two new refusal words: `secret.answer_withheld` (a release) and `secret.value_holds_a_mark` (a put or a rotation); a host that maps Secret's words to text for a person has two more to map
mend4-2 | CONTRACT-GAP | medium | LIMIT of the final check: the index of known values holds keyed fingerprints, not values, so a value the keystore knows is found in the bytes as they are and under JSON and percent escapes (up to `NESTED_DEPTH` layers), NOT in its base64 forms; every form is searched for the values handed in plain (the placed value, the kept one behind it, the client's secret, and what a caller hands `release_all`)
mend4-3 | SILENT | medium | a value that a mark's edge would complete (it ends as a mark begins, or lies inside a mark's text, as a kept value of one or two bytes does inside a handle's id) is NOT refused at keeping: the brief names the refusal for a value that holds the mark's text. The final check finds the completed value and the answer is withheld whole; a keystore with such a short kept value withholds most answers that carry a mark
mend4-4 | TYPE-GAP | light | cost: the final check walks the answer once more per layer of escapes it decodes (one keyed fingerprint per window and known length, as the mask does), so a release costs from two to five such walks where it cost one; not measured in this run
mend4-5 | CONTRACT-GAP | medium | `StreamStrip` (no caller in the workspace yet) withholds the REST of a stream where a mark would complete a value in what leaves, read with the last bytes that left; bytes that left before cannot be taken back, and held no value. `StreamStrip::end` answers `secret.answer_withheld` for such a stream, `finish` gives nothing. SC5 stands for a value said plainly: it becomes its mark and the stream goes on. The stream reads the plain forms only, as before (no wrapped base64, no nested escapes), and has no keystore: known values are not masked in a stream
mend4-6 | SILENT | light | `Keystore::mask_known_values` and `mask_known_bytes` now give the text `secret.answer_withheld` where the final check finds a known value left (a value inside a character; a handle that completed a value); `scan::lift`, which writes handles into a text a person typed, is not a release of bytes from outside and does not end in this check
mend4-7 | TYPE-GAP | medium | LIMIT, as at the third mend (note mend3-2): the hash crate's tail block. The wipe after a fingerprint reaches the hasher and the output reader, not that crate's own intermediate output for an input over one chunk with a tail; the final check fingerprints windows of an answer, which are as long as a known value, so the same bound holds: a kept value longer than about 1,000 bytes meets it
mend4-8 | CONTRACT-GAP | medium | LIMIT (`inventory.rs:196`): `active_set` is the implementor's testimony, not proof. Secret checks that the rows handed in are one active set for the recipient and purpose; it checks no signature and no folded status, so the production provider must be built from the trusted folded active records and never from a caller's rows
mend4-9 | FAULT | light | DONE of the small lines: `codec.rs:93` for `PublicKey` (33 bytes) and `ReceivingKey` (the leaf's `HYBRID_PUBLIC_KEY_LEN`); `envelope.rs:177` (a frame that says more than twice the leaf's `MAX_PLAINTEXT_LEN` is refused at its length; the sum is checked)
mend4-10 | FAULT | light | OPEN of the small lines: `codec.rs:93` for `Signature` (its bound comes from the leaf's record limits, `MAX_SIGNATURES` and `MAX_PROOF_LEN`, which the leaf does not export); `envelope.rs:177`, the header judged before the frame's body is buffered (a frame within the bound is still read whole first); `envelope.rs:250` (the policy check on `HeaderRef` is the leaf's to expose); `envelope.rs:256` (try every preflighted frame before refusing); the list form refused by Secret stays held on purpose (note mend3-1)

## Second core wave: the fifth mend of Secret (the reading of the fourth mend)

The rule of the fourth mend stands: what leaves is judged ONCE, on its final bytes, and fails closed. This run closes the holes the reading found in it. Tests: `src/tests/fifth_mend.rs`, seven, each seen failing before its mend.

One line per HIGH and MED of the reading (2 HIGH, 17 MED), in the reading's order:
- HIGH `core-gate/src/effect/broker.rs:231`: NOT Secret's. FOR THE JOIN, line J1.
- HIGH `broker.rs:1061` (the final check missed valid JSON spellings of a kept value): DONE. `broker::json_escape_at` is THE ONE decoder of a JSON string escape: every escape of the grammar (the quote, the backslash, the slash, backspace, form feed, newline, return, tab, and the escape of a UTF-16 unit), to the UTF-8 of its character; a high surrogate reads the low one after it as one character; half of a pair and an escape the grammar does not have do not read. `broker::percent_escape_at` is the one decoder of the percent form. Both are reached only through `each_decoded`, which the cover pass of the masking (`decoded_matches`) and the final check (`some_layer_holds`) both walk: the two cannot read an answer differently. Test `an_answer_that_spells_a_kept_value_with_json_escapes_is_withheld`.
- MED `core-gate/src/effect/broker.rs:179`: NOT Secret's. Line J2.
- MED `core-gate/src/effect/broker.rs:218`: NOT Secret's. Line J3.
- MED `core-gate/src/effect/broker.rs:180`: NOT Secret's. Line J4.
- MED `broker.rs:550`, `:620` (the refusal's sentence went round the check): DONE. The sentence of `secret.answer_withheld` is judged by the same final check with the same values, and is EMPTY where a value stands in it. In `use_through`, a port's sentence that is withheld is replaced by that checked sentence, and a port's word is handed on only where the release leaves it byte for byte as it was; otherwise the word is `secret.answer_withheld`. Test `a_refusal_of_a_withheld_answer_carries_no_kept_value_in_its_sentence_or_word`.
- MED `custody/deposit.rs:118` (a refused value written into the sentence): DONE. The refusal says WHICH mark in words (`broker::mark_held`: "the mark of a stripped value", "the start of a handle's mark") and never writes a mark's text. Test `the_refusal_of_a_value_that_holds_a_mark_never_writes_the_value`.
- MED `core-gate/src/call.rs:456`: NOT Secret's. Line J5.
- MED `keystore.rs:609` (the mask's output grew over an unmasked copy): DONE. `Keystore::mask_known` finds the places first and sizes the output exactly before its first byte is copied.
- MED `broker.rs:937` (the stream's held bytes grew over an unmasked copy): DONE. `envelope::reserve_wiping` grows a buffer by copying into a new one and wiping the old before it is freed; `StreamStrip::feed` reserves through it. Test `the_buffers_of_the_mask_and_of_the_stream_never_grow_over_an_unmasked_copy` (it shows the exact size and that a copy after the reserve moves nothing; that freed bytes are zero cannot be shown without reading freed memory).
- MED `broker.rs:920` (the stream cut a character): DONE. A mark is written only between two characters (`broker::between_characters`, on the bytes held, so it holds across parts), and what stays held starts between two characters. A value inside a character is not marked, so the final check finds it and the rest is withheld.
- MED `broker.rs:953` (the stream's own final check): DONE with one limit. The stream's check IS `holds_a_value`, the function that judges a whole answer, with the wrapped base64 forms. LIMIT, open line O2 below: it reads the part with the last `keep` bytes that left, and no keystore. Test `a_stream_never_cuts_a_character_and_ends_in_the_check_of_the_whole_answer`.
- MED `envelope.rs:186` (a frame up to twice the largest plaintext was buffered): DONE. The bound is the leaf's `ONEV_HEADER_PREFIX_MAX + MAX_PLAINTEXT_LEN + TAG_LEN`; the test asks one byte past it.
- MED `envelope.rs:187` (a body buffered before its header was judged): DONE. `judged_so_far` asks for the bytes that always hold a header, judges them with the leaf's `HeaderRef` (its refusal, `is_opened_here`, and that the header says the frame's own length), and only then asks for the body. Test `a_frame_in_pieces_has_its_header_judged_before_its_body_is_buffered`.
- MED `envelope.rs:253` (a wrong recipient's header is copied by the owning parse before `check_header` refuses it; Replica clones a frame before the structural check): OPEN, line O5. Half is Replica's (line J7).
- MED `envelope.rs:125` (the list form is refused by Secret's reader): LIMIT, held on purpose. Secret seals and opens the pair; a list capsule is refused at the reader until the open of the list form is wired through the policy.
- MED `lib.rs:195` (`Signature` read with no bound on its length): LIMIT. The bound is the leaf's record limits, which the leaf does not export; nothing in Secret can state it without repeating the leaf's numbers.
- MED `custody/export.rs:337` (an old custody bundle that holds a mark's text): OPEN, line O4; what an import answers today is written there.
- MED `core-gate/src/effect/renewal.rs:77`: NOT Secret's. Line J6.

FOR THE JOIN (lines for the holders of the Gate's crates and of Replica; Secret's side of each is in place):
- J1 | heavy | `core-gate/src/effect/broker.rs:231` with `effect/renewal.rs:55`: the fold of cached logins runs AFTER `release` has judged the answer, so a mark it writes can complete a kept value that the check already passed. Borrow every cached short-lived value under one lock and call `core_secret::broker::release_all(keystore, placed, &cached, bytes)` ONCE; remove the fold. `release_all` takes them as `also` and answers `secret.answer_withheld` as a refusal.
- J2 | medium | `core-gate/src/effect/broker.rs:179`, `:206`: call `release_all`, not `release`, and keep its typed refusal in the send and in the look-up, recorded as after the send; today a withheld answer reaches the pack as a body that holds the notice, and a pack's JSON reader then reports its own error.
- J3 | medium | `core-gate/src/effect/broker.rs:218`: wipe the wire's owned bytes and the decoded body of the far side on every exit, also where the release withholds; the same for the copy the renewal's status probe makes (`effect/renewal.rs:99`).
- J4 | medium | `core-gate/src/effect/broker.rs:180`: take and wipe the port's sentence of a failed send, run it through `release_all`, and use the refusal's checked sentence where it is withheld (as `core_secret::broker::use_through` now does, the port's word too).
- J5 | medium | `core-gate/src/call.rs:456` with `call/hands.rs:147`: wipe the raw input of a put or a rotation where the deposit refuses (`secret.value_holds_a_mark` among the refusals), and before it is replaced on success.
- J6 | medium | `core-gate/src/effect/renewal.rs:77`, `:84`: a direct login kept before the fourth mend, or a fresh value of an issuer, that holds a mark's text is refused at its use by `watchable`; find it before the send and tell the Owner to rotate it. `core_secret::broker::mark_held` says which mark in words for that sentence.
- J7 | medium | `core-gate-bodies/src/core_body/replica.rs:258`: read a frame with `Envelope::from_borrowed`, which judges the borrowed bytes, before any clone of it.
- J8 | light | `core-gate/src/call/hands.rs:147`, `:151` and `core-gate-bodies/src/core_body/replica.rs:250`: hand the host's draw to the `_from` doors of the deposit and of the seal; they still draw from the operating system.

STILL OPEN in this track, in the order of weight (the next lane starts here):
- O1 | heavy | J1 above: until the Gate calls ONE `release_all` with every cached value, an answer can leave the Gate with a kept value that the fold completed after the check.
- O2 | medium | the stream's window. `StreamStrip` judges each part with the last `keep` bytes that left (`keep` is the longest plain form) and with no keystore. A spelling under two or three layers of escapes is longer than that: handed in parts smaller than itself, it leaves before the check sees it whole; and a value that only the keystore knows is not looked for at all. A stream cannot take back what left. Either a stream holds back as many bytes as the longest spelling the check reads (nine times the value for each further layer) or `StreamStrip` is said to promise the plain forms only and its caller releases the whole answer at the end. It has no caller in the workspace yet: decide before the first one. SINCE THE SIXTH MEND the stream also withholds at once at a form it may not cut, and it cuts at any byte once the bytes SEEN are no valid text: it judges text by what has arrived, so a form inside a character of a stream that only later turns out to be no text is withheld, where the whole answer's pass would have written a mark.
- O3 | light | a value that is no text, spelled per byte: CLOSED IN THE CHECK in this run, open in the masking. The one decoder reads the escape of a unit to the UTF-8 of its character, where the old one read a unit up to 0xff as ONE BYTE; a kept value that is no text, written into JSON byte by byte, was then no longer found. The final check now reads each layer a second way (`broker::layer_or_its_bytes_hold`: every character up to U+00FF that stands as two bytes of UTF-8, taken as its one byte), so such an answer is WITHHELD WHOLE, with escapes or without. What is open: the cover pass of the masking writes no mark for that spelling (the old decoder's reading gave one for the escaped spelling), so a value handed in plain that is no text and is spelled per byte costs the whole answer, not one run of it. Test `an_answer_that_spells_a_value_that_is_no_text_byte_by_byte_is_withheld`.
- O4 | medium | `custody/export.rs:337`, an old custody bundle with a value that holds a mark's text. What an import answers TODAY (read in the code, not run): the whole import is refused with `secret.value_holds_a_mark` at the first such entry; the sentence does not name the entry; the entries read before it stay staged in the keystore's memory (their wrapping keys and deposits, unsaved), and no row is written. To build: read and judge the whole bundle before anything is staged, restore the entries that can be kept, and answer with a refusal that names each entry that was not (its id, never its value). The return type holds either the kept list or one refusal, so this needs a door beside `import`, not a change of it.
- O5 | medium | `envelope.rs:253`: the owning parse copies a structurally valid header for another recipient before `check_header` refuses it. Give `check_header` a form that takes the leaf's `HeaderRef`, so the policy is judged on the borrowed bytes; then J7.
- O6 | medium | the other sentences of Secret's refusals. Only the release's and the deposit's were read in this run. Twenty-one refusals in the crate (outside its tests) build their sentence with `format!`; each wants one look for a caller's bytes or a kept value in what it writes.
- O7 | medium | J2 to J6 above.
- O8 | light | the two limits held on purpose (the list form; `Signature`'s length), until the leaf exports its record bounds and the open of the list form is wired.
- O9 | light | the reading's six LOW lines, none mended here: `codec.rs:113` (the piecewise reader pulls one byte before it asks the judge again, so a refused frame costs one byte of it: the tests of this run count that byte); `tests/fourth_mend.rs:146` (the hex text visitor is not exercised); `tests/fourth_mend.rs:150` (keys and a frame from the operating system's randomness in tests); `custody/deposit.rs:62` (J8); `keystore.rs:603` (`holds_known_bytes` builds the same inventory of lengths as the mask); `broker.rs:514` (`WITHHELD` repeats the word's spelling of `lib.rs`).
- O10 | light | the five LOW lines of the reading of the fifth mend. Mended: the stream's test with a kept value of 8 bytes and the edge at every place of it; the comment of `envelope::judged_so_far`; a test of the port's sentence that is withheld. Open: `tests/fifth_mend.rs:96` asserts `capacity() == len()`, which `Vec::with_capacity` does not promise (a change of a baseline test's condition: the lead's word first), and no test drives `StreamStrip::feed` over a growth; `renewal.rs:275` (`decoded`) is a second decoder of JSON string escapes that reads `\q` as `q` and a signed `\u+041`, where `broker::json_escape_at` reads neither: one function for what an escape stands for, called by both walks; whether a refusal of a port whose SENTENCE was withheld also takes the word `secret.answer_withheld` (today it keeps the port's word).
- O11 | light | the cost of the walk of every decoding step (`broker::some_decoding`): an answer escaped six deep in both escapes is read as up to 127 layers, each a copy of the answer's size, where the walk before read 4; a step that changes nothing ends its branch, so an answer with one layer of each escape is read as about 5. Bounded and not measured.

mend5-1 | CONTRACT-GAP | medium | the sentence of `secret.answer_withheld` can be EMPTY (a kept value stood in the fixed sentence); a host that shows a refusal's sentence shows the word alone then
mend5-2 | CONTRACT-GAP | medium | `use_through` hands on a port's word only where the release leaves it unchanged, else `secret.answer_withheld`; the reading proposed a check against the declared set of words, which Secret cannot see for a port's own words
mend5-3 | SILENT | light | the JSON decoder reads the escape of a unit to UTF-8 where it read a unit up to 0xff as one byte; the final check reads each layer per byte as well, so a value that is no text, spelled per byte, withholds the answer whole where the old cover pass wrote a mark for its run (open line O3)
mend5-4 | CONTRACT-GAP | medium | `StreamStrip` holds back one byte more than before (the byte after a form is read before the form is cut) and cuts no character of valid text; its check reads a window, not the stream (open line O2)
mend5-5 | TYPE-GAP | light | a release whose answer spells a value the keystore knows under an escape is WITHHELD WHOLE, not masked: the index holds keyed fingerprints, so the mask finds a known value only in the bytes as they are (note mend4-2)
mend5-6 | TYPE-GAP | light | `reserve_wiping` and the sized mask close the growth the code names; copies the allocator or the compiler make stay a best effort (the trial's mark secret-2)
mend6-1 | FAULT | heavy | MENDED: one layer was JSON then percent and only the result was judged; the masking and the final check now share one walk (`broker::some_decoding`) that judges the bytes of every decoding step, JSON and percent in every order, six steps deep (the two passes of each of the three layers). Test `the_bytes_of_every_decoding_step_are_judged_in_both_orders`
mend6-2 | FAULT | medium | MENDED: a form a stream may not cut, straddling the edge of the bytes held back, left all but its last bytes; the stream is now withheld as soon as such a form starts before the edge. Test `a_form_that_may_not_be_cut_withholds_before_a_byte_of_it_leaves`
mend6-3 | FAULT | medium | MENDED: a stream that is no text was not cut after a lead byte; `StreamStrip` keeps whether the bytes seen can be valid text and cuts at any byte once they cannot (SC5 holds for a media body again). Test `a_stream_that_is_no_text_is_cut_at_any_byte`
mend6-4 | CONTRACT-GAP | light | a stream judges "text" by the bytes that have arrived, the whole answer's pass by the whole answer (open line O2); the walk of every decoding step costs more layers on a deeply escaped answer (open line O11)
switch-sig-1 | OPEN | medium | The mark list of the switch (design part 12) stays open: its rule is a row of `SIGNATURE_RULES` (`SignatureUse::MarkList`, classical and hash-based) and nothing signs or reads an entry yet. The piece is done when an entry is signed under that rule and checked against trusted pins.
switch-sig-2 | CHOICE | medium | The Setting seam carries no signature: `policy::check` (the supplied check) still refuses a line of format 2 and judges condition 2 as format 1, because the supplied rule's function cannot see an act's signature. `check_signed` judges an act with its verdict in hand, and `check_line_by_verdict` is the supplied check of a Gate that calls `signed_at_least` with each act's verdict in its fold; the Gate swaps it in together with that call (GATE-LINES of builder c-switch-sig-2), never alone, or an act could lower the line for itself.

## Hedged draws for every seal (`envelope::hedge`)

Every seal in `core-secret` (both `envelope::seal_parts` and `envelope::stream::seal`, covering `0x0101` hybrid capsules, multi-part `SealKey::Parts` capsules, symmetric `FileKey` / keystore / custody / archive / witness / local-unlock envelopes, and streaming file pieces) draws its sealing randomness through ONE central generator, `envelope::hedge::HedgedRng`. Both `leaf_crypto::seal_with_aad` and `leaf_crypto::Envelope::seal_with_aad_in_place` are wrapped inside `envelope/hedge.rs` (`seal_part` and `seal_part_in_place`) and accept ONLY `&mut HedgedRng`, making bare `getrandom::SysRng` / `getrandom::fill` impossible to pass straight into sealing by type and verified by source scan.

- **Inputs mixed (domain-separated, length-prefixed BLAKE3 via `Id::of_secret`)**:
  1. A fresh 32-byte raw draw from the OS or caller-supplied `TryCryptoRng` (failing closed on RNG error).
  2. A 32-byte machine/process secret initialized once from OS CSPRNG (`OnceLock<Option<Secret32>>`, failing closed on OS RNG error; symmetric seals additionally mix the sealing key itself — such as `machine.key`, `FileKey`, or the wrapping key — through `KeyContext`). Per-seal `HedgedRng` seeds and temporary draw/digest buffers implement `ZeroizeOnDrop` / `Zeroizing` and are wiped immediately on drop; the process-lifetime static is reclaimed on process exit.
  3. Every bound field of the seal: envelope format, payload cipher suite, leaf purpose, epoch / policy revision, header `key_id` / `recipient` / `vault_id`, key & recipient commitment (`KeyContext`: KEK, hybrid `kem_suite` + public key, or list `CapsuleClass` + every part's `(algorithm, public_key, key_record)`), Secret's `Purpose`, caller `binding`, total `plain_len`, `part_index`, `part_count`, prior `seal_id` (for `part_index >= 1`), and the part's plaintext chunk.
- **Zero wire format change**: capsules remain 100% byte-compatible with `leaf-crypto` envelopes in both directions (`0x0101` default pair and multi-part `SealKey::Parts` lists).
- **Equal inputs repeat disclosure**: hedging defends against key/nonce reuse whenever the payload, any bound field, or the kept machine secret differs. The ONE thing a repeated RNG draw still shows is exact equality of all inputs: sealing identical `(replayed_draw, machine_secret, bound_fields, payload)` twice yields identical capsule bytes (proved in `hedged_equal_inputs_repeat_produces_identical_capsule`). It never leaks keystream XOR across distinct payloads or bound fields.
- **Streaming-start boundary (`envelope/stream.rs`, `FileKey::seal_stream`)**: a single-pass streaming seal buffers at most one part (`MAX_PLAINTEXT_LEN`, 16 MiB) and cannot inspect later chunks before writing the envelope header. At stream start, `stream::seal` draws `first_draw` (32 bytes, failing closed before `produce` runs) and computes `KeyContext` over the sealing key; once chunk 0 is complete, part 0 commits `seal_id` and its AEAD salt/nonce from `(first_draw, machine_secret, key, header/purpose, piece, total_len, parts, chunk_0)`. Every subsequent part `i >= 1` draws a fresh 32-byte draw and mixes it with the same stream-start fields, `seal_id`, `part_index = i`, and `chunk_i`. Thus for every seal `<= 16 MiB` (1 part), the entire payload is bound into both `seal_id` and the encryption key/nonce; for multi-part streams `> 16 MiB`, every chunk `i`'s encryption key and nonce depend on `chunk_i` itself while `seal_id` depends on stream-start fields and chunk 0 only (preserving byte-for-byte identity between `FileKey::seal` and `FileKey::seal_stream` for identical draws without buffering the full stream).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it. To prove a guard, make its break, run `cargo test -p core-secret <the function name of the guard>`, see it red, undo the break, see it green. Every guard below was red three times of three under its break on 2026-12-24 in the dev test build; the clean tree was green. A test may guard more than one line. A row that thins the tests of this crate keeps every test this list names.

- **read/write beyond grant**: an empty PIN or passphrase neither binds nor opens an owner key, so holding the device is never enough to sign as its owner; a device that lacks the counted secret or the sealed store is refused with nothing written (the type holds that half: `LocalUnlock` cannot be built without both). Guard: `tests/local_unlock_owner_key.rs::empty_secret_or_either_missing_capability_writes_nothing`. Break: in `src/keystore/local_unlock.rs`, `LocalUnlock::new`, `if unlock_secret.is_empty() {` becomes `if false {`.
- **owner locked out**: the binding of a sealed envelope is made the same way in every build, so what an earlier build sealed (the Store's files, the keystore's file, every kept value) still opens. Guard: `tests::named_guards::an_envelope_an_earlier_build_sealed_still_opens`. Break: in `src/envelope.rs`, `associated_data`, `binding, &part, &of]` becomes `binding, &of, &part]`.
- **owner locked out**: the two signing keys of a recovery kit are made from the kit's seed in the one same way in every build, so a printed kit always gives the vault's root key. Guard: `tests::named_guards::a_kit_and_a_kept_seed_give_the_keys_an_earlier_build_made_of_them`. Break: in `src/keystore.rs`, `Keystore::hold_kit`, `&[seed]` becomes `&[b"kit", seed]`.
- **owner locked out**: the post-quantum keys of a signing key are made from its kept seed under the same labels in every build, so they stay the keys a vault has pinned. Guard: `tests::named_guards::a_kit_and_a_kept_seed_give_the_keys_an_earlier_build_made_of_them`. Break: in `src/signing.rs`, `post_quantum_signing_key`, `LABEL_SLHDSA_SECRET_SEEDS, LABEL_SLHDSA_PUBLIC_SEED, seed` becomes `LABEL_SLHDSA_PUBLIC_SEED, LABEL_SLHDSA_SECRET_SEEDS, seed`.
- **sole-copy data lost**: locking a local owner key drops only a key that local unlock had opened; a key of the keystore's file or of a held kit stays. Guard: `tests/local_unlock_owner_key.rs::save_never_adds_the_bound_key_to_an_existing_folder`. Break: in `src/keystore/local_unlock.rs`, `Keystore::lock_local_unlock_owner_key`, `if self.local_owners.remove(handle) {` becomes `if true {`.
- **secret leaves**: an owner key opened with the PIN or passphrase lives in memory only; no save writes it into the keystore's folder. Guard: `tests/local_unlock_owner_key.rs::save_never_adds_the_bound_key_to_an_existing_folder`. Break: in `src/keystore/local_unlock.rs`, `Keystore::reopen_local_unlock_owner_key`, the line `self.held_only.insert(*handle);` is deleted.
- **read/write beyond grant**: after a lock the owner key signs nothing until the device has checked the PIN or passphrase again. Guard: `tests/owner_signing_presence.rs::confirmation_precedes_key_lookup`. Break: in `src/keystore/local_unlock.rs`, `Keystore::lock_local_unlock_owner_key`, the line `self.keys.remove(handle);` is deleted.
- **read/write beyond grant**: an identity act (key enrolment, key removal, switch) always needs a fresh confirmation; an open 15-minute window is never enough. Guard: `tests/owner_signing_presence.rs::an_identity_act_requires_a_fresh_pin_even_after_a_correct_pin`. Break: in `src/keystore/owner_confirm.rs`, `Keystore::confirm_and_sign_owner_act`, `let confirmation = loop {` becomes `let act = OwnerActClass::Ordinary; let confirmation = loop {`.
- **read/write beyond grant**: an owner's act is not signed when the device's presence check is declined, needs a PIN, or cannot be asked. Guard: `tests/owner_signing_presence.rs::confirmation_precedes_key_lookup`. Break: in `src/keystore/owner_confirm.rs`, `Keystore::confirm_and_sign_owner_act`, `gate.confirm(reason).map_err(OwnerConfirmError::Presence)?` becomes `gate.confirm(reason).unwrap_or(PresenceConfirmation::Prompted)`.
- **owner locked out**: the setup of a local owner key fails, and gives no handle, when the device did not store the sealed key. Guard: `tests/local_unlock_owner_key.rs::a_key_the_device_did_not_store_is_never_named`. Break: in `src/keystore/local_unlock.rs`, `Keystore::bind_new_owner_key_to_local_unlock`, `.is_err()` becomes `.is_err() && false`.
- **sole-copy data lost**: the private half of every later key record is written into the keystore's file, so it is there after the keystore is opened again. Guard: `tests::part_keys::a_part_key_the_keystore_already_holds_is_not_made_again_and_the_held_one_stays`. Break: in `src/keystore.rs`, `Keystore::encode`, the line `part_keys::encode(&self.part_keys, &mut w);` is deleted.
- **sole-copy data lost**: a machine's receiving key is on disk before its public half is given out. Guard: `tests::two_phases::t26_what_is_sealed_for_a_machine_opens_only_in_that_machines_keystore`. Break: in `src/keystore.rs`, `Keystore::receiving_key`, the line `self.save_changes()?;` is deleted.
- **sole-copy data lost**: a wrapping key's handle that is already in use is refused; the key kept under it is never replaced. Guard: `tests::second_mend::a_draw_that_repeats_the_seed_of_a_kept_wrapping_handle_is_refused_and_the_kept_key_stays`. Break: in `src/keystore.rs`, `Keystore::make_wrapping_key_from`, `if self.wrapping.contains_key(&handle) {` becomes `if false {`.
- **sole-copy data lost**: one deposit becomes one version of a value and is never named a second time. Guard: `tests::two_phases::t27_a_refused_rotation_leaves_the_record_and_its_value_as_they_were`. Break: in `src/custody/deposit.rs`, `rotate_resolved`, `if record.versions.iter().any(|v| v.wrap == deposit.handle.0) {` becomes `if false {`.
- **sole-copy data lost**: a deposit made for one value is never taken as a version of another value. Guard: `tests::two_phases::t27_a_refused_rotation_leaves_the_record_and_its_value_as_they_were`. Break: in `src/custody/deposit.rs`, `deposited_version`, `if deposit.secret != secret {` becomes `if false {`.
- **sole-copy data lost**: a sweep of the pending deposits that cannot read the Store stops and drops nothing. Guard: `tests::two_phases::t27_a_held_put_that_is_refused_leaves_no_row_and_no_key`. Break: in `src/custody/deposit.rs`, `sweep_deposits`, `record_of(&d.secret)?.is_some_and(` becomes `record_of(&d.secret).unwrap_or(None).is_some_and(`.
- **sole-copy data lost**: a deposit that an open act still names waits; a sweep never drops it. Guard: `tests::two_phases::t27_a_held_put_that_is_refused_leaves_no_row_and_no_key`. Break: in `src/custody/deposit.rs`, `sweep_deposits`, `open_acts.contains(&handle)` becomes `false`.
- **sole-copy data lost**: a part key this keystore already holds is refused before anything is put in its place, so a failed save cannot take the held key away. Guard: `tests::part_keys::a_part_key_the_keystore_already_holds_is_not_made_again_and_the_held_one_stays`. Break: in `src/keystore/part_keys.rs`, `Keystore::make_part_key_of`, `self.part_key(part.facts.id, &pair.public_key).is_some()` becomes `false`.
- **sole-copy data lost**: an erase retires no key before the witnessed commit of the record that reads erased. Guard: `tests::second_pass::se_6_a_finished_erase_cannot_be_opened`. Break: in `src/custody/erase_after_commit.rs`, `finish_erase`, the line `ticket.digest.witnessed(keystore, proof)?;` is deleted.
- **secret leaves**: the old key of a rotated value is retired after the commit, so an old record opens nothing of the old value. Guard: `tests::two_phases::t27_the_old_key_of_a_rotation_goes_after_its_commit_also_when_a_stop_cut_the_step`. Break: in `src/custody/erase_after_commit.rs`, `no_longer_needed`, `v.number == newest` becomes `v.number <= newest`.
- **secret leaves**: a kept version opens only through the record of its own value. Guard: `tests::second_reading::a_version_opens_only_through_the_record_of_its_own_value`. Break: in `src/custody.rs`, `seal_binding`, `binding[..33].copy_from_slice(&secret.0.to_stored());` becomes `let _ = secret;`.
- **secret leaves**: the bytes of a lend go only to the holder and target of the lend row that was committed. Guard: `tests::second_pass::se_7_a_lend_hands_its_bytes_to_a_sandbox_and_never_to_the_caller`. Break: in `src/custody/handing.rs`, `hand_over_to`, `lend.id != pending.lend || body_digest(lend) != pending.digest` becomes `false`.
- **secret leaves**: no byte is handed over for a lend that has ended before the hand-over. Guard: `tests::named_guards::a_lend_that_ended_before_the_hand_over_hands_over_no_byte`. Break: in `src/custody/handing.rs`, `hand_over_to`, `LendState::Open || !record.open_lends.contains(&lend.id)` becomes `LendState::Open`.
- **secret leaves**: a lend's clean-up counts as done only when the sandbox has seen the file or sandbox gone. Guard: `tests::second_pass::se_7_a_lend_hands_its_bytes_to_a_sandbox_and_never_to_the_caller`. Break: in `src/custody/handing.rs`, `cleanup_seen_by`, `if !sandbox.cleanup_seen_done(lend) {` becomes `if false {`.
- **secret leaves**: when one of two kept values with equal bytes is erased, the bytes stay masked for the other one. Guard: `tests/reply_prefix.rs::the_beginnings_of_a_kept_value_go_with_the_last_kept_value_that_holds_it`. Break: in `src/keystore.rs`, `Keystore::forget_values_of`, `left_by_it |= k.holders.remove(secret).is_some();` becomes `if k.holders.remove(secret).is_some() { left_by_it = true; k.holders.clear(); }`.
- **secret leaves**: when a deposit is dropped, equal bytes that a kept value still holds stay masked. Guard: `tests::keystore_file::a_dropped_deposit_leaves_the_same_bytes_masked_for_a_deposit_that_was_kept`. Break: in `src/keystore.rs`, `Keystore::release_value`, `if k.holders.is_empty() {` becomes `if true {`.
- **secret leaves**: where one kept value begins with another, the longest is masked, so no tail of it is left. Guard: `tests::named_guards::of_two_kept_values_that_begin_alike_the_longer_is_masked_to_its_end`. Break: in `src/keystore.rs`, `Keystore::mask_windows`, `windows.sort_unstable_by(|a, b| b.cmp(a));` becomes `windows.sort_unstable_by(|a, b| a.cmp(b));`.
- **read/write beyond grant**: once the open of a vault lets the recovery kit go, this machine no longer signs with the kit's keys. Guard: `tests::named_guards::a_recovery_kit_is_in_no_file_and_signs_nothing_once_it_is_let_go`. Break: in `src/keystore.rs`, `Keystore::let_kit_go`, `self.keys.remove(&handle);` becomes `let _ = handle;`.
- **secret leaves**: the keys of a recovery kit are held in memory and never written into the keystore's file. Guard: `tests::named_guards::a_recovery_kit_is_in_no_file_and_signs_nothing_once_it_is_let_go`. Break: in `src/keystore.rs`, `Keystore::hold_kit`, the line `self.held_only.insert(handle);` is deleted.
- **secret leaves**: a caller cannot name a relaxed guard as its own basis for a lend. Guard: `tests::caller_basis::a_lend_whose_caller_names_a_relaxed_guard_is_refused_and_a_relaxed_setting_is_named_on_its_row`. Break: in `src/custody.rs`, `lend_under`, `Some(LendBasis::GuardRelaxed) => return Err(caller_named_relaxed_guard(words::LEND_WITHOUT_BASIS, KEY_LEND_NEEDS_BASIS)),` becomes `Some(LendBasis::GuardRelaxed) => LendBasis::GuardRelaxed,`.
- **secret leaves**: a caller cannot name a relaxed guard as its own basis for a reveal. Guard: `tests::caller_basis::a_reveal_whose_caller_names_a_relaxed_guard_is_refused_and_a_relaxed_setting_is_named_on_the_receipt`. Break: in `src/custody.rs`, `reveal_under`, `Some(RevealBasis::GuardRelaxed) => return Err(caller_named_relaxed_guard(words::REVEAL_WITHOUT_BASIS, KEY_REVEAL_NEEDS_BASIS)),` becomes `Some(RevealBasis::GuardRelaxed) => RevealBasis::GuardRelaxed,`.
- **sole-copy data lost**: the key of a sealed session span is on disk before the masked session is stored. Guard: `tests::named_guards::the_key_of_a_sealed_session_span_is_on_disk_when_the_seal_returns`. Break: in `src/session_evidence.rs`, `seal_session`, `keystore.save_changes()` becomes `Ok::<(), Refusal>(())`.
- **secret leaves**: a secret that lies across the edge of two scan windows of an imported session is found and masked. Guard: `tests::named_guards::a_secret_of_a_session_is_found_across_an_edge_and_after_bytes_that_are_no_text`. Break: in `src/session_evidence.rs`, `scan_utf8_windowed`, `SCAN_WINDOW_BYTES - SCAN_WINDOW_OVERLAP_BYTES` becomes `SCAN_WINDOW_BYTES`.
- **secret leaves**: bytes that are no text do not end the scan of an imported session; what stands after them is scanned too. Guard: `tests::named_guards::a_secret_of_a_session_is_found_across_an_edge_and_after_bytes_that_are_no_text`. Break: in `src/session_evidence.rs`, `scan_raw_bytes`, `pos += good + err.error_len().unwrap_or(1);` becomes `break;`.
- **secret leaves**: where two located secrets of an imported session overlap, both are masked to their last byte. Guard: `session_evidence::tests::of_two_secrets_that_overlap_both_are_covered_to_their_last_byte`. Break: in `src/session_evidence.rs`, `merge_candidates`, the line `last.end = cand.end;` is deleted.
- **read/write beyond grant**: a sealed row opens only as the row it was sealed for. Guard: `tests::named_guards::a_sealed_row_does_not_open_as_another_row_of_its_table`. Break: in `src/sealed_row.rs`, `binding`, `core_rows::form::encode(key)` becomes `core_rows::form::encode(&key.table)`.
- **read/write beyond grant**: custody work names only an executor that may hold custody. Guard: `tests::named_guards::custody_work_for_a_machine_that_may_not_hold_custody_is_refused`. Break: in `src/acts.rs`, `fold_act`, `if !facts.may_hold.contains(&p.executor) {` becomes `if false {`.
- **secret leaves**: the key of an archive never shows its bytes in a debug print. Guard: `tests::named_guards::the_debug_text_of_an_archives_key_holds_no_byte_of_it`. Break: in `src/custody/export.rs`, `ArchiveKey::fmt`, `f.write_str("ArchiveKey(..)")` becomes `write!(f, "ArchiveKey({:?})", self.key.0)`.
- **secret leaves**: every 32-byte key of the keystore is overwritten when it is dropped. Guard: `tests::named_guards::a_dropped_key_is_overwritten`. Break: in `src/envelope.rs`, `Secret32::drop`, the line `wipe(&mut self.0);` is deleted.
- **secret leaves**: the kept value of a login that renews itself and the secret of its client are never placed in a caller's request. Guard: `tests::renewal_client::a_confidential_clients_renewal_carries_its_id_and_secret_and_goes_to_the_issuer_alone`. Break: in `src/broker.rs`, `place`, `Placement::BearerHeader => None,` becomes `Placement::BearerHeader | Placement::BearerRenewed { .. } | Placement::BearerRenewedByClient { .. } | Placement::ClientSecret { .. } => None,`.
- **secret leaves**: bytes that a release withholds are never handed back by the door that answers with bytes. Guard: `tests::fourth_mend::an_answer_of_valid_text_is_never_broken_by_a_kept_value_inside_one_of_its_characters`. Break: in `src/broker.rs`, `release`, `withheld_bytes(Some(keystore), &placed.map_or([&[][..]; 3], PlacedRequest::values))` becomes `bytes.to_vec()`.
- **secret leaves**: a login can send to its issuer, as its client's secret, only a value kept as the secret of a client at that same issuer. Guard: `tests::renewal_client::a_confidential_clients_renewal_carries_its_id_and_secret_and_goes_to_the_issuer_alone`. Break: in `src/broker.rs`, `open_client_secret`, `if client.placement != (Placement::ClientSecret { issuer: issuer.clone() }) {` becomes `if false {`.
- **secret leaves**: the door that is handed no client's record places nothing for a login that names a client's secret. Guard: `tests::renewal_client::the_door_without_a_client_refuses_a_login_that_names_a_clients_secret`. Break: in `src/broker.rs`, `place_renewed`, `place_renewed_for_client(keystore, record, None, admitted, short_lived)` becomes `place_bought(keystore, record, Vec::new(), admitted, short_lived)`.
- **secret leaves**: a streamed answer that still spells the placed value under escapes is withheld. Guard: `tests::fifth_mend::a_stream_never_cuts_a_character_and_ends_in_the_check_of_the_whole_answer`. Break: in `src/broker.rs`, `StreamStrip::judged`, `self.withheld |= holds_a_value(None, &self.forms, &self.b64, &seen);` becomes `self.withheld |= holds_a_form(&seen, &self.forms, &self.b64);`.
- **secret leaves**: each part of a streamed answer is judged together with the bytes that left before it. Guard: `tests::fifth_mend::a_stream_never_cuts_a_character_and_ends_in_the_check_of_the_whole_answer`. Break: in `src/broker.rs`, `StreamStrip::judged`, the line `seen.extend_from_slice(&self.left);` is deleted.
- **secret leaves**: a kept value known only from disk is held back in a stream also where the far side writes its bytes above ASCII as characters. Guard: `tests/reply_prefix.rs::a_value_read_from_disk_shows_nothing_where_its_bytes_are_written_as_characters`. Break: in `src/broker/release_prefix.rs`, `ReleasePrefix::crossed_from`, `if (0..layer.len()).any(|i| per_byte_at(layer, i).is_some()) {` becomes `if false {`.
- **secret leaves**: the answer of a use through the host's port comes back stripped of the placed value and of every known value. Guard: `tests::broker_port::a_use_sends_through_the_hosts_port_and_nothing_of_any_version_comes_back`. Break: in `src/broker.rs`, `use_through`, `let out = release_all(keystore, Some(&placed), &[], &answer);` becomes `let out = Ok(answer.clone());`.
- **secret leaves**: every byte of a pack's put is scanned, however long its content is. Guard: `tests::named_guards::a_key_is_found_after_the_first_window_and_across_an_edge`. Break: in `src/scan/on_put.rs`, `first_pattern_in`, `if end == content.len() {` becomes `if true {`.
- **secret leaves**: a key that lies across the edge of two scan windows is found. Guard: `tests::named_guards::a_key_is_found_after_the_first_window_and_across_an_edge`. Break: in `src/scan/on_put.rs`, `first_pattern_in`, `start += SCAN_WINDOW_BYTES - SCAN_WINDOW_OVERLAP_BYTES;` becomes `start += SCAN_WINDOW_BYTES;`.
- **secret leaves**: a stored row's text fields are scanned each by itself, so the framing around a field hides no secret. Guard: `tests::named_guards::a_stored_text_is_scanned_without_the_length_before_it`. Break: in `src/scan/on_put.rs`, `first_pattern_in_stored`, `first_pattern_in(stored, allowed).or_else(|| decoded_runs(stored).iter().find_map(|run| first_pattern_in(run, allowed)))` becomes `first_pattern_in(stored, allowed)`.
- **secret leaves**: a wallet's recovery phrase is named also where a stray letter after it makes its last word a longer list word. Guard: `scan::recovery_phrase::tests::a_phrase_is_named_also_where_a_letter_after_it_makes_a_longer_word`. Break: in `src/scan/recovery_phrase.rs`, `Letters::word`, `.filter(|&k| whole.is_none() || k < kept).filter_map(starting)` becomes `.filter(|_| whole.is_none()).filter_map(starting)`.
- **secret leaves**: the answer of a paid read is scrubbed of key-shaped values over its whole length. Guard: `tests::named_guards::a_key_is_found_after_the_first_window_and_across_an_edge`. Break: in `src/scan/on_put.rs`, `matched_spans_in_bytes`, `if end == content.len() {` becomes `if true {`.
- **secret leaves**: a value whose stripping from an answer cannot be sure is never placed in a request. Guard: `tests::broker_port::a_use_sends_through_the_hosts_port_and_nothing_of_any_version_comes_back`. Break: in `src/broker.rs`, `place`, `if !watchable(&value) {` becomes `if false {`.
- **secret leaves**: a short-lived value whose stripping from an answer cannot be sure is never placed in a request. Guard: `tests::renewed_login::a_renewed_logins_kept_value_goes_to_its_issuer_only_and_an_answer_is_stripped_of_both_values`. Break: in `src/broker.rs`, `place_bought`, `if !watchable(short_lived) {` becomes `if false {`.
- **secret leaves**: the debug text of a renewal's request holds no byte of its body. Guard: `tests::renewal_client::the_debug_texts_of_a_renewal_hold_neither_value`. Break: in `src/broker.rs`, `RenewalRequest::fmt`, `self.body.len()` becomes `String::from_utf8_lossy(&self.body)`.
- **secret leaves**: the debug text of what a renewal bought holds no byte of the short-lived value. Guard: `tests::renewal_client::the_debug_texts_of_a_renewal_hold_neither_value`. Break: in `src/renewal.rs`, `Bought::fmt`, `self.lives_seconds, self.replaced.is_some()` becomes `String::from_utf8_lossy(&self.short_lived), self.replaced.is_some()`.
- **sole-copy data lost**: a policy counts only where what it writes now is under "read" at its own epoch, so that what is sealed now can be opened. Guard: `policy::tests::condition_4_a_written_list_that_is_not_under_read_at_its_own_epoch_has_no_effect`. Break: in `src/policy.rs`, `Policy::stands_alone`, `if !covered(&held.written, self.revision, self.revision, held.read.iter()) {` becomes `if false {`.
- **sole-copy data lost**: a policy counts only where the payload cipher it writes is among the ciphers it reads. Guard: `policy::tests::a_policy_that_does_not_read_the_cipher_it_writes_does_not_stand`. Break: in `src/policy.rs`, `Policy::stands_alone`, `if !self.payload_cipher.read.contains(&self.payload_cipher.written) {` becomes `if false {`.
- **sole-copy data lost**: a point under "read" never leaves the coverage in one act: it passes through "leaving" first, so its capsules are wrapped again. Guard: `policy::tests::condition_6_a_point_leaves_the_coverage_only_in_an_act_that_closes_the_window`. Break: in `src/policy.rs`, `Policy::follows`, `if !old.read.iter().all(stays) || (self.closes` becomes `if (self.closes`.
- **sole-copy data lost**: a close that only claims that every machine acknowledged lets no point leave. Guard: `policy::tests::condition_6_a_point_leaves_the_coverage_only_in_an_act_that_closes_the_window`. Break: in `src/policy.rs`, `Policy::follows`, `self.closes != Some(Close::Anyway) && !old.leaving` becomes `self.closes.is_none() && !old.leaving`.
- **owner locked out**: the refresh value and the client's fields go to the issuer percent-encoded, so the issuer reads the value that is kept. Guard: `tests::renewal_client::a_confidential_clients_renewal_carries_its_id_and_secret_and_goes_to_the_issuer_alone`. Break: in `src/broker.rs`, `push_form_field`, `let mut encoded = percent_encoded(value, b"0123456789ABCDEF");` becomes `let mut encoded = value.to_vec();`.
- **owner locked out**: only the issuer's own refusal of the kept value (status 400 or 401 with invalid_grant) ends a login. Guard: `tests::named_guards::a_failing_gateway_that_says_invalid_grant_ends_no_login`. Break: in `src/renewal.rs`, `read_renewal_answer`, `400 | 401 if error_is(b"invalid_grant")` becomes `_ if error_is(b"invalid_grant")`.
- **read/write beyond grant**: an act on the crypto policy under a line of format 2 counts only with a hash-based signature, not with any dual record. Guard: `policy::tests::an_unreadable_head_of_the_policy_asks_the_strictest_line_not_the_default`. Break: in `src/policy.rs`, `line_met`, `crate::SIGNATURE_FORMAT_DUAL && verdict.meets(crate::rule_of(crate::SignatureUse::PolicyAct))` becomes `crate::SIGNATURE_FORMAT_DUAL`.
- **secret leaves**: no list that is written or read names a withdrawn algorithm. Guard: `policy::tests::condition_3_a_written_or_read_list_that_fails_its_rule_or_names_a_withdrawn_algorithm_has_no_effect`. Break: in `src/policy.rs`, `Policy::stands_alone`, `self.withdrawn.contains(id)` becomes `false`.
- **secret leaves**: every list under "read" meets the class's rule, so a stricter rule puts the older capsules in the window to be wrapped again. Guard: `policy::tests::condition_3_a_written_or_read_list_that_fails_its_rule_or_names_a_withdrawn_algorithm_has_no_effect`. Break: in `src/policy.rs`, `Policy::stands_alone`, `&held.written) || held.read.iter().any(|span| fails(&span.list))` becomes `&held.written)`.
- **read/write beyond grant**: a point that left the coverage never comes back through "leaving". Guard: `policy::tests::condition_5_a_point_that_left_comes_back_neither_through_read_nor_through_leaving`. Break: in `src/policy.rs`, `Policy::follows`, `true)).chain(new.leaving.iter().map(|span| (span, false)))` becomes `true))`.
- **read/write beyond grant**: the span of the written list brings in its own new epoch alone, never the older epochs of that list that left. Guard: `policy::tests::condition_5_a_point_that_left_comes_back_neither_through_read_nor_through_leaving`. Break: in `src/policy.rs`, `Policy::follows`, `{ span.to - 1 }` becomes `{ span.from - 1 }`.
- **secret leaves**: the act that ends a fork keeps every algorithm that any head counted as nothing or withdrew, unless it is made for the lift. Guard: `policy::tests::switch_review::the_act_that_ends_a_fork_keeps_what_any_head_counted_as_nothing_unless_it_is_made_for_the_lift`. Break: in `src/policy.rs`, `Policy::follows`, `heads.iter().any(|head| !is_superset(&self.counted_as_nothing` becomes `std::slice::from_ref(kept).iter().any(|head| !is_superset(&self.counted_as_nothing`.
- **read/write beyond grant**: while two acts on the policy conflict, a capsule opens only at a point that every head covers. Guard: `policy::tests::switch_review::under_a_conflict_a_point_opens_only_where_every_head_covers_it`. Break: in `src/policy.rs`, `PolicyRead::covers`, `one(&self.value) && self.heads.iter().all(one)` becomes `one(&self.value)`.
- **read/write beyond grant**: a capsule whose payload cipher the policy no longer reads does not open. Guard: `policy::tests::a_capsule_whose_payload_cipher_the_policy_no_longer_reads_does_not_open`. Break: in `src/policy.rs`, `PolicyRead::covers`, `with_leaving); policy.payload_cipher.read.contains(&point.cipher) &&` becomes `with_leaving);`.
- **read/write beyond grant**: a request whose path holds a `..` segment is refused before the value is read. Guard: `tests::broker_port::a_use_whose_path_is_not_plain_is_refused_before_the_value_is_read`. Break: in `src/broker.rs`, `plain_path`, `"." && seg != ".."` becomes `"."`.
- **read/write beyond grant**: an admission for one kept value never places another one. Guard: `tests::named_guards::an_admission_for_one_kept_value_places_no_other`. Break: in `src/broker.rs`, `place`, `if record.id != admitted.secret {` becomes `if false {`.
- **secret leaves**: the client's secret sent in a renewal is the one the login names, and only while it is in custody. Guard: `tests::renewal_client::a_clients_secret_that_was_taken_back_goes_in_no_renewal`. Break: in `src/broker.rs`, `open_client_secret`, `client.filter(|c| c.id == named.0 && c.state == ValueState::Kept)` becomes `client`.
- **owner locked out**: nobody asks the next act on the policy for a signature line that their own signature does not meet. Guard: `policy::tests::switch_review::an_act_that_asks_a_line_its_own_signature_does_not_meet_is_refused`. Break: in `src/policy.rs`, `line_met_by_itself`, `if asked > met` becomes `if false && asked > met`.
- **secret leaves**: a refusal word that the outside port made is not handed on where it holds a kept value. Guard: `tests::fifth_mend::a_refusal_of_a_withheld_answer_carries_no_kept_value_in_its_sentence_or_word`. Break: in `src/broker.rs`, `use_through`, `{ refused.word } else { words::ANSWER_WITHHELD }` becomes `{ refused.word } else { refused.word }`.
- **read/write beyond grant**: an act on the crypto policy that is signed below the line the policy itself asks for has no effect. Guard: `policy::tests::an_act_signed_format_2_may_ask_format_2_of_the_next_and_the_next_is_held_to_it`. Break: in `src/policy.rs`, `match asked.max().filter(|asked| *asked > carried) {` becomes `match asked.max().filter(|asked| *asked > carried && false) {`.
- **read/write beyond grant**: a point that left the coverage never comes back through "read". Guard: `policy::tests::condition_5_a_point_that_left_comes_back_neither_through_read_nor_through_leaving`. Break: in `src/policy.rs`, `if span.from <= to && !covered(` becomes `if false && span.from <= to && !covered(`.
- **read/write beyond grant**: an act on the crypto policy under a Grant only tightens the rule. Guard: `policy::tests::condition_8_an_act_under_a_grant_only_tightens`. Break: in `src/policy.rs`, `if !by_owner && !heads.iter().all(tightens) {` becomes `if false && !by_owner && !heads.iter().all(tightens) {`.
- **secret leaves**: a kept value written in base64 is stripped from an answer. Guard: `broker::tests::a_reply_in_parts_is_stripped_as_it_passes_also_where_an_edge_cuts_a_form`. Break: in `src/broker.rs`, `b64.push(base64(value, alphabet, pad));` becomes `let _ = (alphabet, pad);`.
- **secret leaves**: a finished erase destroys the wrapping keys of the value. Guard: `tests::renewal_client::a_replaced_refresh_value_is_kept_under_the_same_handle_and_the_old_bytes_leave_the_keystores_file`. Break: in `src/custody/erase_after_commit.rs`, `keystore.retire(w);` becomes `let _ = &keystore;`.
- **secret leaves**: a kept value written percent-encoded is stripped from an answer. Guard: `broker::tests::a_run_with_a_plain_form_and_a_second_escaped_occurrence_goes_whole`. Break: in `src/broker.rs`, the line `forms.push(percent_encoded(value, b"0123456789ABCDEF")); forms.push(percent_encoded(value, b"0123456789abcdef"));` is deleted.
- **read/write beyond grant**: a capsule opens only at a point the crypto policy reads. Guard: `envelope::list_form_tests::a_capsule_sealed_under_revision_1_opens_after_revision_2_moves_the_list`. Break: in `src/policy.rs`, `self.covers(class, point, true)` becomes `{ let _ = (class, point); true }`.
- **sole-copy data lost**: a keystore's file that cannot be looked at is never written over by a new keystore. Guard: `tests::a_keystore_file_that_cannot_be_looked_at_is_never_written_over`. Break: in `src/keystore.rs`, `Keystore::open`, `.map_err(|e| io_refusal("look for its file", e))?;` becomes `.unwrap_or(false);`.
- **sole-copy data lost**: a failed `deposit_replaced` keeps the issuer's rotated refresh value inside `Bought` so a retry can still deposit it. Guard: `tests::renewal_client::a_failed_deposit_replaced_keeps_the_new_refresh_value_for_retry`. Break: in `src/renewal.rs`, `deposit_replaced`, `let Some(new) = bought.replaced.as_ref() else { return Ok(None) };` becomes `let Some(ref new) = bought.replaced.take() else { return Ok(None) };`.
- **secret leaves**: the debug text of `LocatedSpan` holds no byte of its raw or decoded secret spans. Guard: `session_evidence::tests::located_and_opened_span_debug_redacts_secret_bytes`. Break: in `src/session_evidence.rs`, `LocatedSpan::fmt`, `.field("raw_len", &self.raw_bytes.len())` becomes `.field("raw_bytes", &self.raw_bytes)`.
- **secret leaves**: the debug text of `OpenedSpan` holds no byte of its opened secret plaintext. Guard: `session_evidence::tests::located_and_opened_span_debug_redacts_secret_bytes`. Break: in `src/session_evidence.rs`, `OpenedSpan::fmt`, `.field("raw_len", &self.raw.len())` becomes `.field("raw", &self.raw)`.
