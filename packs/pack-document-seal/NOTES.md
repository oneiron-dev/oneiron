# pack-document-seal (pack name `seal`): notes of the first build and its mend run

## The three numbers (on the builders' machine, shared)
- Lines of Rust: 965 of code (`src/` without `src/tests.rs`), 591 of tests (`src/tests.rs`, `tests/document_seal/`).
  Of the code, 201 lines were the forms of the port `esign.seal`: since then they are the types of `forms-e-sign`, the
  crate `esign` publishes them in. The mend run: code 34 lines added, 58 taken out; tests 68 added, 13 taken out.
- `tools/crate_seconds.sh pack-document-seal` (median of 3, 4 jobs, a shared machine): check after a one-line edit
  0.32 s, the workspace's check after it 0.56 s, the tests 2.25 s; 1,556 lines of which 596 are tests
  (`tools/check_budget.py`, under the 40,000 budget). `tools/test_change.py`: 22 tests, 22 passed.
- Outside crates, each the old code's own at its pinned version: `url` 2 (the old fetcher), `sha2` =0.10.9, `cms`
  =0.2.3, `der` =0.7.10, `const-oid` =0.9.6, `x509-cert` =0.2.5 (the old binding). Their first check with this crate
  took 6.4 s on the builders' machine.

## What this build is
The declaration, the identity rows, the five entries of the port `esign.seal`, and three pure parts ported with their
rules: the level a seal is planned at, the listed origins with every hop of a redirect, and the binding (SEAL-I2): the
places after the frozen bytes, the sign ask refused before Secret is asked, and the admission of a sealed output by
the CMS in its hole. Nothing reads a PDF: the organ that would is a name and no call in the core (G32), a body
in two parts is not built (G72), Secret does not sign for a purpose (G5), and the organ's library (25,109 lines, brief
section 3 COPY) is a leaf this builder does not hold (line SEAL-LEAF to the lead). So every member that would read a
PDF answers `seal.organ_not_here` and no PDF is parsed (the invariant of the dropped `O/pdf_work/native.rs`).

Readings marked in the code: `CHOICE[SEAL-1]` (one port, no registry row), `CHOICE[SEAL-2]` (SEAL-I2 in the compiled
part), `CHOICE[SEAL-3]` (the key is Secret's; the row holds its handle), `CHOICE[SEAL-4]` (no identity is generated),
`CHOICE[SEAL-5]` (every time stamp service failed: sealed without trusted time), `CHOICE[SEAL-8]` (the reads take the
PDF's bytes, not a reference to another pack's artifact), `CHOICE[SEAL-G2]` (the declaration says
`BodyForm::Compiled`, not `Organ`: no organ program exists to pin; it changes when G72 lands). The lead's ruling
SEAL-FORM: `BodyForm::Compiled` stands until an organ's program exists, because an `Organ` names the hash of a program. `SEAL-6` (a report is
made at each read and not stored) and `SEAL-7` (a new identity is an Owner's act) hold by the declaration: no kind
holds a report; `seal.identity.set` is in no role preset.

## The gate (brief section 6), sentence by sentence
| # | state | test, or the need it waits for |
|---|---|---|
| 1 | NOT PASSED | G32, G72, SEAL-LEAF: no verifier reads a PDF here |
| 2 | NOT PASSED | G5, G72, G32, G3, SEAL-LEAF (G1 is built; `esign` has not landed: a stand-in of it calls the port) |
| 3 | NOT PASSED | G5, G72, G32 (no organ asks, Secret does not sign). The rule itself is built and proved with Secret as a closure: `tests::binding::an_ask_for_another_range_operation_place_or_digest_is_refused_before_secret_is_asked`, `..._the_key_signs_only_the_hash_of_the_attributes_over_the_place_computed_here_once_for_each_place`, `..._a_sealed_output_is_admitted_only_with_the_issued_signature_in_its_hole_and_its_bytes_unchanged_outside` |
| 4 | NOT PASSED | G26 (a request with no secret, answered inside the call), G19 (the services' and origins' hosts are known only at run time, from the Settings, so no row of declared requests can name them), G72, G32. Its rules are proved as properties: `tests::pure::*` (time stamp failed: plain, says why; an origin is listed by scheme, host and port only; every hop checked again) |
| 5 | PART | the identity row after a close, a reopen and a tick: `s5_installed_and_used_with_no_step_by_hand_after_a_close_a_reopen_and_a_tick_the_identity_row_is_there`. A seal stopped in the middle, sealed once after the reopen: NOT PASSED, G5, G72, G32 |
| 6 | PART | no power, nothing from the three reads (refused by the Gate's own word `grant.missing_power`, before the body); a member elsewhere sees no identity of home; a member may not set one: `s6_a_reader_with_no_power_gets_nothing_from_identity_read_inspect_and_verify`. "A reader who may not read the artifact": by `CHOICE[SEAL-8]` the pack reads no artifact, so the bytes are the reader's own; no door proves more |
| 7 | PART | "no identity": `s7_part_through_a_stand_in_of_esign_no_identity_answers_no_identity_and_generates_none_no_organ_is_a_constant_today`, through the port from a stand-in of `esign` in its place (`esign` has not landed). "No organ": NOT PASSED, G72, G32: every machine answers `seal.organ_not_here` today, a constant, until an organ can be there |
| 8 | PART | a PDF handed to the port's seal and verify and to `seal.verify` stays in no stored row or large bytes (with a positive control on the identity row): `s8_part_a_pdf_handed_to_the_port_or_to_verify_stays_in_no_stored_row`. The erase of the caller's artifact: `esign` has not landed. "No file of the organ's process": NOT PASSED, G32, G72 |
| 9 | NOT PASSED | G5, G26, G32, G72: no clause runs through the base host. A secret leaving (the key never comes to the pack: its row holds a handle), a hostile PDF reaching no file or address, money leaving (a paid service's hold), the owner locked out (a lost key; an old copy still verifies). What the declaration asks, by the lead's ruling on a filler's Grant (the five entry powers and nothing else; one write, the identity set, in no role preset), is checked by `the_declaration_asks_no_grant_for_the_pack_beyond_the_entry_powers_of_the_port_it_fills` and `the_declaration_holds_one_write_the_identity_set_and_no_role_preset_gives_it`: checks of the declaration, not the sentence |

The four every pack owes: installed and used with no step by hand, and close, reopen and tick with the same result
once (`s5_...`); a second reader (`s6_...`); an erase reaches everything with the body switched off: the pack's one row
is erased with nothing BY DESIGN (below), and no other row of the pack exists; a PDF handed in is kept nowhere (`s8_...`).

## The old lines each piece stands for
| piece | new lines | old file (lines) | mark |
|---|---|---|---|
| declaration, identity row, entries (`declaration.rs`, `body.rs`, `forms.rs`, `lib.rs`) | 375 | `crates/oneiron/src/blob_artifact/esign/sealer.rs` (79) as the list of cases; the brief's section 2 | REWRITE |
| the level (`level.rs`) | 48 | `crates/oneiron-server/src/api/esign/seal_worker.rs` lines 194 to 260 (67) | PORT |
| the listed origins (`origins.rs`) | 48 | `crates/oneiron-seal/src/native/fetch.rs` (688) rule 1 and the redirect loop; `crates/oneiron-organ-host/src/seal/fetch.rs` (53). Address classes, pinned names and the cache of 64 answers for 300 s are the broker's and the core's | REWRITE |
| the binding (`binding.rs`) | 305 | `crates/oneiron-organ-host/src/seal/binding.rs` (544): all its rules, the record before the key runs kept as a mark of the place asked (a property: `..._a_key_that_signs_and_still_fails_spends_its_place_and_is_not_used_again_for_it`); its mutexes, the key's trait and the receipt itself are Secret's now (G5, SEAL-I1) | PORT |
| the port's forms (`seal_port.rs`) | 8 | `esign`'s own types, from `forms-e-sign` | USE of a crate |

Numbered fixes of the ported files: binding FIX 6270 (one place per rung, or one larger place) is a property
(`..._once_for_each_place`, two rungs); FIX 6271 (a bounded alias of a long operation id) has nothing to bound, the
operation being a fixed-length id. The fetch's FIX 7655, 8455, 8457 (the fetcher's memory leases and its cache) and
FIX 6196 (the organ host's hold of a fetched body) are the broker's and the core's mechanisms (brief section 3,
REWRITE): no property here.

## What stays after an erase, and why
- `seal.identity` rows: erased with nothing (brief section 2): an old identity stays so that old seals verify; it is
  never replaced (a set under a name that stands is refused, `seal.identity_exists`) and no verb deletes one. A row
  holds the Owner's label, public certificates (which name the sealing entity, as every certificate does) and the
  handle of the key in Secret; never the key, never a document.
- Nothing else: no report is stored (`CHOICE[SEAL-6]`), every entry is a read and keeps no answer.

## What is NOT done, and why
- The organ's library (brief section 3 COPY, 25,109 lines) and the organ's entry (`S/organ.rs` and two files, 1,348
  lines): a leaf outside this folder; the lead's call (line SEAL-LEAF).
- Two readings of the binding a second reader should check: (1) the old `signed_attributes` refused, in turn, attributes
  that are not DER, not canonical, without this messageDigest, and not the three a seal signs; the port keeps only the
  last check, byte for byte equality with the expected encoding, which accepts exactly the same bytes (equal bytes are
  canonical DER with this digest) and differs only in the refusal's sentence. (2) The old key service named the key's
  algorithm; here it is read from the identity's certificate (its key's OID: P-256 or RSA, else refused), as the
  brief's addendum says the certificate names it.
- The second opinion (`O/verify.rs`, `O/evidence.rs`), inspect and prepare (`O/pdf_work*.rs`, `O/producer.rs`), the
  organ's verbs and asks (`S/organ*.rs`): G32, G72, G3 and the leaf.
- Writing the signature place (`crates/oneiron/src/blob_artifact/esign/signature_revision.rs`, 675): it reads the
  prepared PDF's trailer with a PDF parser, and a PDF is read only in the organ (the brief's DROP of
  `O/pdf_work/native.rs`): whether the compiled part may read the organ's prepared PDF to append the place is a
  question for the lead before it is ported.
- `seal.identity.set` does not refuse a certificate that does not match its key: SEAL-N1 (the public part of a key
  Secret keeps).
- The second opinion's host-side proof (`crates/oneiron-organ-host/src/seal/evidence.rs`, 1,309 lines): it reads the
  DSS of the sealed PDF with a PDF parser in the host, and checks time stamps and revocation material with crates the
  old host pinned (`x509-tsp`, `pkix-chain`); the same question as the signature place, and a run of its own.
- The sizing of an organ call (`O/observe.rs`): a measurement for when an organ runs (beacon 4); nothing to measure yet.
- Receipt words (`sealed`, `sealed_without_time`, `verified`, `input_refused`) and the word `seal.try_again`: declared
  with the code that ends in them.
- `seal.identity.set` is declared one-way: the brief's undo, "set again", would replace an identity that must stay,
  and no verb removes one (the old code read its one identity from files and retired none). Line SEAL-UNDO to the lead.
- The six Settings no code reads yet, taken out of the declaration (guide part 3: a key is offered only where code
  reads it); owed, with the old code's defaults, to the run that builds the part that reads each: `seal.level` (normal;
  default `seal.level.highest`, strictest `seal.level.baseline_b`); `seal.timestamp.services` (normal; none);
  `seal.timestamp.wait` (normal; 5,000 ms, the old fetch policy's `timeout_ms`, `crates/oneiron-seal/src/api.rs`);
  `seal.revocation.origins` (RISKY: a hostile PDF may name any address, only a listed origin is asked; none);
  `seal.answer.size` (normal; aia 1,048,576, crl 8,388,608, ocsp 1,048,576, tsa 1,048,576 bytes, the old
  `FetchPolicy::default`); `seal.verify.time_skew` (normal; 300 s, smaller is stricter, strictest 0; the old
  verifier's `OCSP_PRODUCED_AT_MAX_SKEW_SECS` and `TS_GEN_TIME_MAX_SKEW_SECS`).
- `Admitted` does not carry the old `signer_chain` (old binding.rs 88 and 281), the validation data the host's evidence
  check proved (FIX 7654): it comes back when `evidence.rs` is ported.
- The seal and renew entries are declared reads with no losses; the brief's section 2 gives the seal member "a secret
  leaving, money leaving": `Loss::SecretLeaving` and `Loss::MoneyLeaving` come in the change that adds the time stamp
  request (true today: nothing leaves).
- `level.rs` (`planned`, `without_time`), `origins.rs` (`listed`, `parse_listed`, `after_redirect`) and all of
  `binding.rs` are reached only from the tests today: the first organ commit calls them from the body, or they go.

## The names other packs lean on
`esign`'s Setting `esign.sealer` names this filler with the text `seal`. The entries: `seal.entry.inspect`,
`seal.entry.clean`, `seal.entry.seal`, `seal.entry.verify`, `seal.entry.renew`, each a read filling the operation of the
same last name of `esign.seal`, with the forms `esign` published (34b5806e; the same at 59b8c44b, whose request and
answer bytes a test compares: `the_ports_request_and_answer_encode_byte_for_byte_as_esign_publishes_them`). Today: the seal entry answers
`SealAnswer::Unable(Unable::Retryable { stage: "seal", code: "seal.no_identity" | "seal.organ_not_here", retry_after_ms:
None })`; `seal.identity.set` under a name that stands is refused with `seal.identity_exists`; the one Setting is
`seal.identity.default` (RISKY); verify and renew answer `Unable::Retryable` with `seal.organ_not_here`; inspect and clean are refused with
`seal.organ_not_here`. Every name with its form: `NAMES.md` in the job folder of this build.

## The stand-in
No outside service is reached by this build, so no stand-in of a provider. The tests' stand-in of the offering pack
`esign` (`tests/document_seal/esign_stand_in.rs`) declares the port as `esign`'s own declaration does and calls the
entries with the request handed to it, byte for byte; it goes when `esign` lands and becomes a dev-dependency.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: The sealing key is asked to sign only the three signed attributes for this place's own digest and signer. Guard: `tests::binding::an_ask_naming_another_digest_is_refused_before_secret_is_asked`. Break: in `src/binding.rs`, `signed_attributes`, `if set != expected_attributes(content, signer) {` becomes `if false && set != expected_attributes(content, signer) {`.
- **read/write beyond grant**: The sealing key signs only for the ByteRange of a signature place of this call, and a mismatched ask is refused before Secret is asked. Guard: `tests::binding::an_ask_naming_another_byte_range_is_refused_before_secret_is_asked`. Break: in `src/binding.rs`, `sign_ask`, `if ask.byte_range != revision.byte_range {` becomes `if ask.byte_range != revision.byte_range && false {`.
