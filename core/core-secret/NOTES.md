# core-secret: notes of the builder (notion 4, Secret)

**The three numbers (core wave, first run, 1 Dec 2026; `tools/crate_seconds.sh core-secret`, 4 jobs, on a shared build machine):**
`cargo check -p core-secret` after a warm one-line edit **0.38 s**; `cargo test -p core-secret` **0.93 s**; lines of Rust **5,548**
(the test files 1,220 of them). Before this run: 4,568 lines (the test files 915).

Builder: Claude Opus 5.5, wave w1, Sun 29 Nov 2026. Read with `src/lib.rs` (head comment) and step 3, part 1.2.
The second pass (wave w6, same day) is the last part of this file, "Second pass".

## Built

- **The one sealed format** (`src/envelope.rs`). Format 1: `format byte | 24-byte nonce | XChaCha20-Poly1305 ciphertext and tag`.
  The associated data is the id of `(format, purpose, binding)`, so an envelope opens only for the purpose and the thing it was
  sealed for. Neither is stored; the opener names both. Sealing and opening are crate-private. `FileKey::seal`/`open` now use this
  same format, bound to the piece's number (`FILE_SEAL_FORMAT` is the envelope's version byte). The fixed surface is unchanged.
- **The keystore** (`src/keystore.rs`). `Keystore::in_memory()` as before. `Keystore::open(folder)` makes or opens a folder on this
  machine with `machine.key` (32 random bytes, mode 0600), `keystore.sealed` (all contents, sealed under the machine key, replaced
  whole by write-and-rename on every change) and `keystore.lock` (held with `File::try_lock`, so one process opens it at a time).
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
  hold); `place` consumes the admission and puts the value into one request (`Placement::BearerHeader` or a named header);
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
b05-2 | CROSS-NOTION | heavy | `hand_over`, `hand_reveal` (bytes to the caller, a proof with no witness taken while the keystore gave no witness key) and the erase in one call stay (TRIAL[join-b05-2]) until the Gate's `open` hands the Store's writer the witness key and its bodies call the two-phase doors.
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
