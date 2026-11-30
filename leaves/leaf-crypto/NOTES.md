# leaf-crypto: notes

Measured by hand with `time` on the builders' host at 8 jobs (`tools/crate_seconds.sh` is not in NEW yet):
- `cargo check -p leaf-crypto` after a warm one-line edit: 0.3 s (from nothing, with its 61 outside crates: 8.2 s)
- `cargo test -p leaf-crypto`: 104 s to 146 s for the tests alone (44 tests; two runs, the second while other builders used the machine), about 10 s more with the build. With the outside crates optimised as in the old root manifest: 38 s (C-2)
- lines of Rust: 5,421 (source 3,426 in 17 files, tests 1,995 in 4 files)

Copied from `crates/oneiron-crypto/` @ fc850abbb26: the whole of `src/` except `totp.rs`, `legal_clone.rs` and `backup/` (2,343 lines left behind), the four test files, and byte for byte `tests/vectors/` (`kat.json`, `golden_envelopes.json`, `golden_envelopes.py`). 5,403 old lines. Each copied `*.rs` file's first line names the old file. The fuzz folder did not come (the lead's ruling).
Edits (17 lines): in `lib.rs` the three module lines of the adapters that did not come, and the stack probe's gate (C-4); the tests name `leaf_crypto`.
Outside crates, each pinned to the exact release of the old manifest: `aes-gcm` 0.11.1, `argon2` 0.6.0, `chacha20poly1305` 0.11.0, `ed25519-dalek` 3.0.0, `hkdf` 0.13.0, `hmac` 0.13.0, `poly1305` 0.9.1, `ml-kem` 0.3.2, `rand_core` 0.10.1, `sha2` 0.11.0, `sha3` 0.11.0, `slh-dsa` 0.2.0-rc.5, `x25519-dalek` 3.0.0, `zeroize` 1.9.0, and `thiserror`. 61 crates build on Linux. Not needed without the three adapters: `blake3`, `rmp-serde`, `schemars`, `serde`, `sha1`, the second `hmac`.
Where a meter of the engine will hang: `seal_with_aad_into` (one seal), `Envelope::open_with_aad_into` (one open), `sign` and `VerifyingKey::verify` (SLH-DSA dominates), `stretch_passphrase` (Argon2id: seconds and 19 MiB to 2 GiB of RAM).

`id | kind | weight | one line`

C-1 | DOCS-DIFFER | medium | `lib.rs`'s doc says the byte format, the suite table and the key schedule are specified in `README.md` next to this crate, and `tests/vectors/golden_envelopes.py` builds its vectors from it; the old README (the only written specification of ONEV and ONSG) is not named by the brief and did not come.
C-2 | SILENT | medium | The tests need 104 s or more because NEW builds outside crates unoptimised; the old root manifest had `[profile.dev.package."*"] opt-level = 2`; with it the same 44 tests need 38 s (the stack-probe tests and SLH-DSA signing are the long ones). The root profile is the lead's.
C-3 | CROSS-NOTION | medium | Two releases of the same primitives compile in the workspace until `core-secret` wraps this leaf: `ed25519-dalek` 2.2.0 and 3.0.0, `chacha20poly1305` 0.10.1 and 0.11.0, `sha2` 0.10.9 and 0.11.0.
C-4 | CONTRADICTION | medium | The old gate of `stack_probe` was `any(test, feature = "stack-probe", oneiron_test_support)`: a feature and a cfg for another crate's tests, both test doors by 00-COMMON; here it is `test` only, so the probe serves this crate's three unit-test modules and no one else.
C-5 | CONTRACT-GAP | light | `error.rs` keeps three variants only the backup adapter produced (`BackupMalformed`, `BackupRead`, `BackupCommitmentMismatch`); `Purpose` keeps `BackupArtifact = 4`, `LegalClone = 31` and the other feature purposes: stored numbers, they must not be renumbered or dropped.
C-6 | SILENT | light | The byte strings `oneiron-crypto/v1/aead-key`, `oneiron-crypto/v1/extra-aad`, `oneiron-crypto/v1/sig` and `oneiron-crypto/kem-x25519-mlkem1024-v1` are inputs of the key schedule and of signatures, not names: renaming one breaks every sealed envelope and every signature record.
C-7 | SILENT | light | `stack_probe` and the three unit-test modules that use it are compiled only on x86_64 or aarch64 with Linux or macOS, as in OLD; elsewhere the crate has one unit test.
C-8 | CROSS-NOTION | light | The tests keep the dev-dependency `hex = "0.4"`: a second hex beside `core_base::hex`, in tests only, because the tests come unchanged; the leaf itself names no crate of the core.
