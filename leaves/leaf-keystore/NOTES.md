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
K-4 | SILENT | light | On Linux five files are not compiled (`apple.rs`, `apple_enclave.rs`, `macos_presence.rs`, `windows.rs`, `windows_presence.rs`) and the ACL case in `tests/key_directory.rs` is Apple-only. The public key directory tests exercise the file tier on Unix and DPAPI on Windows; the two ignored tests need `swtpm` or this machine's TPM chip.
K-5 | DOCS-DIFFER | light | Doc comments are the old ones: they say `oneiron-keystore`, `cargo test -p oneiron-keystore --all-features`, "the engine" and FIX numbers of the old list.
K-6 | CROSS-NOTION | light | `SlotKind` lists the old engine's secrets by feature (machine encryption, device signing, vault unlock, checkpoint signing, host root, host issuer seed, owner signing, recovery pieces, legal-clone order seed); LIFT-MAP section 13 asks for this list to move to the declaration edge if the core needs extensible slots: `core-secret`'s brief, not this copy.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A key directory that group or other users can reach is refused when the file keystore opens. Guard: `file::tests::an_open_key_directory_is_refused_on_open`. Break: in `src/file.rs`, `open`, `if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {` becomes `if !meta.is_dir() {`.
- **secret leaves**: A key directory inside a vault is refused even when reached under another spelling of the vault. Guard: `key_dir::tests::the_vault_check_compares_directories_not_only_their_spellings`. Break: in `src/key_dir.rs`, `refuse_inside_vaults`, `if by_path || by_identity {` becomes `if by_path || (false && by_identity) {`.
- **secret leaves**: An erase whose lock file cannot be opened fails instead of reporting success with a copy left behind. Guard: `file::tests::an_erase_whose_lock_file_does_not_open_reports_it`. Break: in `src/key_dir.rs`, `sweep_and_hold`, `Err(e) => return Err(e),` becomes `Err(_e) => return Ok(SweepHold(None)),`.
- **secret leaves**: Deleting a slot removes every temporary copy of its seed, including one left under this process's pid. Guard: `file::tests::delete_removes_a_dead_writers_copy_of_the_seed_under_this_process_pid`. Break: in `src/key_dir.rs`, `sweep_and_hold`, `remove_temps(dir, |file_stem, _pid| file_stem == stem)?;` becomes `remove_temps(dir, |file_stem, pid| file_stem == stem && pid != std::process::id())?;`.
- **secret leaves**: The device PIN key is sealed with the PIN-derived auth value, so only that value opens it. Guard: `linux_tpm::command_client::tests::a_create_carries_the_auth_value_before_the_secret`. Break: in `src/linux_tpm/command_client.rs`, `create_command`, `push_sized(&mut sensitive, auth);` becomes `push_sized(&mut sensitive, &auth[..0]);`.
- **sole-copy data lost**: Replacing a keystore slot secret refuses a slot path that is not a regular file. Guard: `file::tests::replacing_a_slot_through_a_symlink_is_refused`. Break: in `src/file.rs`, `replace`, `Ok(_) => return Err(KeystoreError::Corrupt("the slot is not a file")),` becomes `Ok(_) => {}`.
- **owner locked out**: A slot's sealed TPM object is exempt from the dictionary-attack count, so it opens during lockout. Guard: `linux_tpm::command_client::tests::only_a_slots_template_is_exempt_from_the_lockout_count`. Break: in `src/linux_tpm/command_client.rs`, `sealed_object_template`, `if no_da {` becomes `if false && no_da {`.
