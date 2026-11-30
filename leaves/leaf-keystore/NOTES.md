# leaf-keystore: notes

Measured by hand with `time` on the builders' host at 8 jobs (`tools/crate_seconds.sh` is not in NEW yet):
- `cargo check -p leaf-keystore` after a warm one-line edit: 0.2 s (from nothing: 4.5 s)
- `cargo test -p leaf-keystore`: 3.3 s with the build, 0.1 s for the tests alone (37 tests); with `--features test-keystore`: 83 tests and 2 ignored, seconds in HAND-IN.md
- lines of Rust: 9,981 (source 6,625 in 21 files, tests 3,356 in 5 files)

Copied from `crates/oneiron-keystore/` @ fc850abbb26: all 21 source files and the 5 test files (9,960 lines). Each file's first line names the old file.
Edits (63 lines, all of one of these kinds): `oneiron_hex::encode_into` is `core_base::hex::encode_into` (1 call); the old engine's test-door cfg `oneiron_test_support` is dropped from 14 cfg lines; the tests name `leaf_keystore`.
Outside crates: `thiserror`, `zeroize`; on Apple `core-foundation`, `security-framework`, `security-framework-sys`; on macOS `block2`, `objc2`, `objc2-foundation`, `objc2-local-authentication`; on Windows `windows`, `windows-future`, `windows-sys`. 21 crates build on Linux (with `core-base`'s `blake3` and `serde`), 44 over all targets.
Where a meter of the engine will hang: `DeviceKeystore::get` and `DeviceKeystore::create` (one slot read or written), `PresenceGate::confirm` (the wait for the device's user).

`id | kind | weight | one line`

K-1 | CONTRADICTION | heavy | `CHOICE[test-keystore-feature]`: the feature `test-keystore` is kept, because three test files (46 tests, 2 ignored) need the memory adapter, the scripted prompt, the manual clocks and the TPM tier on a socket that it builds; 00-COMMON forbids a test door, the brief forbids changing the tests: the lead rules.
K-2 | SILENT | medium | `cargo test --workspace` and `cargo test -p leaf-keystore` skip `tests/user_presence.rs`, `tests/sealed_bytes.rs` and `tests/linux_tpm_auth_bound.rs` without a word (`required-features`); they run with `--features test-keystore`.
K-3 | CONTRACT-GAP | medium | The crate names `core-base` for one call (`push_hex`, hex of one byte), and `core-base` brings `blake3` (a build script that uses `cc`) and `serde`; the old manifest allowed nothing that needs a C toolchain, so that the Apple and Windows adapters can be checked from Linux. Not checked for those targets here.
K-4 | SILENT | light | On Linux five files are not compiled (`apple.rs`, `apple_enclave.rs`, `macos_presence.rs`, `windows.rs`, `windows_presence.rs`) and two test files are empty (`file_tier_access_control.rs` is Apple's, `windows_tier_key_dir.rs` is Windows'); the two ignored tests need `swtpm` or this machine's TPM chip.
K-5 | DOCS-DIFFER | light | Doc comments are the old ones: they say `oneiron-keystore`, `cargo test -p oneiron-keystore --all-features`, "the engine" and FIX numbers of the old list.
K-6 | CROSS-NOTION | light | `SlotKind` lists the old engine's secrets by feature (machine encryption, device signing, vault unlock, checkpoint signing, host root, host issuer seed, owner signing, recovery pieces, legal-clone order seed); LIFT-MAP section 13 asks for this list to move to the declaration edge if the core needs extensible slots: `core-secret`'s brief, not this copy.
