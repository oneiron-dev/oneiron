# pack-git-bridge: notes of the first build (brief `git-bridge`)

THE THREE NUMBERS (on the builders' machine, shared with other builders): `cargo check -p pack-git-bridge` after a
one-line edit 0.59 s (median of 3, `tools/crate_seconds.sh`; the workspace's check after it 0.72 s); its tests 19.5 s
by `cargo test -p` and 66 tests in 11 to 38 s by `tools/test_change.py` (build 2 to 30 s, run about 9 s; the spread is
the machine's load); lines of Rust about 3,700 in the crate (this run: about 610 of code and 450 of tests, beside the
2,039 + 682 of the pure modules, PORTED.md).

## What this build is
The pure modules ported ahead (PORTED.md, unchanged here except that `RefUpdate` is also the form of a push's move)
and the first declared part of the pack, on the core as it is:
- kinds `git.origin`, `git.ref`, `git.keep`, `git.lfs`, each a table with `ReaderRule::ReadersOfSources`, written
  FROM the repository's Entity row `code.repository`, so a reader not shown the repository is shown none and its erase
  takes them. A ref, keep or large-file row's key is the repository's stored id, `/`, then a FINGERPRINT of the name
  (`git.ref.key`, `git.keep.key`, `git.lfs.key`): the erase mark and the receipt lines keep a row's key past its
  erase (found by the erase test).
- CHOICE[GIT-9] the brief makes `git.lfs` a Record of Memory's; it is a table written from the repository here: a
  large file is bytes with no text to index, it is read by git's id, and the repository's erase must take it.
- `git.refs` (read), `git.push` (the ref moves of one push), `git.origin.move`, `git.keep`, `git.lfs.put`,
  `git.lfs.get` (read), `git.lfs.verify` (read). Their forms: NAMES below.
- CHOICE[GIT-4] a large file's bytes are the Store's: `git.lfs.put` checks the declared size, then the SHA-256
  (`check_lfs_digest`, ported), also for a file the repository holds already, and stages and binds new bytes to the row
  in one batch. The bytes travel in the verb's input until a host stages a large body (G3).
- CHOICE[GIT-1] a push's moves are one batch: it expects the origin row and every ref row as read, so a raced push or a
  moved origin lands nothing (the old landing's coordinator lock and compare-and-set for each ref, `SH/landing.rs`).
- CHOICE[GIT-2] the body the brief names is an organ; no host starts one (G32), so this build's body is compiled and
  runs no process.
- CHOICE[GIT-8] the undo of `git.origin.move` is the same verb naming the machine before.
- In THIS build "here" is "a ref tip of the repository or a kept id": no git object is in the vault until a push's
  pack (G3) or an export (G32) writes one. `git.keep` stands in for what those will write: a kept id is the word of
  the caller who holds `git.keep` (given by name; in no preset). Because a new id must be a ref tip or a kept id, every
  ref tip is a kept id after any run of pushes (property `after_any_run_of_landed_pushes_every_ref_tip_is_a_kept_id`):
  no push of this build loses a commit, and `git.push` declares no loss. The brief's loss "data with no copy" and its
  guarded effect come with the pack bytes (G3, GITB-N1).

## The gate (brief section 6), sentence by sentence
1. NOT PASSED: G32 (no host starts the organ that runs `git http-backend`), G3, G16. The advertisement's rule (a ref
   is shown only when its objects and large files are here) is ported pure (`advertisement_rewrite`, its tests).
2. NOT PASSED: G3 (a push's pack in the verb's input), G32, G16; the queue's change waits for G3 (`merge-queue`).
3. PART. `sentence_3_a_large_file_up_and_down_a_body_that_does_not_match_its_sha256_answers_git_lfs_digest_differs_and_the_bytes_are_one_copy`:
   a wrong SHA-256 and a wrong size each answer `git.lfs_digest_differs` and leave no byte; a true body comes back
   whole and in a stretch; verify needs the id and the size; the same bytes in two repositories are one file of large
   bytes in the Store (`large_bytes_holding`). NOT PASSED: through git's wire with a stock client (G16, G32) and a
   body larger than an input (G3).
4. PART. Whole or none at the Gate: `sentence_4_part_a_refused_move_lands_no_other_move_of_its_push` (a raced move, a
   missing object and a second create of one name each land no move). NOT PASSED: the stop of a process between steps of a push with a pack (G3, G32), the
   workdir made again from rows (G38), `git.maintain` at a tick (G32, G38).
5. PART. `sentence_5_a_caller_without_git_refs_for_the_repository_gets_no_ref`: without `git.refs` the Gate refuses;
   a member of another world who holds it there is answered `git.not_there`; the member given it at home reads the
   ref first. NOT PASSED: no object (`git.fetch`: G3, G32); the masked bytes (G97).
6. PART. `an_erase_of_the_repository_takes_its_origin_refs_keep_rows_and_large_files_with_the_body_switched_off`:
   the four rows, the ref's name, the kept id and the large file's bytes are found first; after the erase no row of
   the pack's, no table and no large bytes hold any of them. NOT PASSED: packs, maps (G3, G32), the mirror row (G7),
   the workdir (G38).
7. NOT PASSED: G7, G97, G16.
8. PART. `sentence_8_a_commit_the_vault_still_needs_stays_under_its_git_keep_row_after_its_ref_is_deleted`.
   NOT PASSED: the ask before a forced or deleting push of a protected ref, and its relaxed form (GITB-N1, G3);
   `code.read` with every git file deleted (G32: no git file exists yet).
9. PART. `sentence_9_after_git_origin_move_a_push_that_expects_the_old_number_is_refused_git_not_origin_here` and
   `sentence_9_a_ref_write_where_no_origin_is_set_answers_git_not_origin_here`. NOT PASSED: a ref write on a machine
   that is not the origin (GITB-N2: a body is not told its machine; G86).
The four every pack owes: installed and used with no step by hand (every test's set-up: `install`, no Grant by hand
for the Owner; a member's `git.refs` is given by name, as the brief says, with `give`); close, reopen and tick
(`close_reopen_and_tick_give_the_same_refs_once`); the second reader (sentence 5's test); the erase with the body
switched off (sentence 6's test).

## Old lines (brief section 3)
| piece | old lines it stands for | new |
| the declaration, the kinds, the origin's number (REWRITE) | `LF/mod.rs` 74, `origin/tables.rs` 139 (the list of what is NOT a kind) | `declaration.rs` 38, `lib.rs` names |
| a push as one commit, its ref rules (REWRITE, cases) | `SH/landing.rs` 461 (whole landing; a deletion needs no object; availability proved whole before any ref; a replay is a no-op: the Gate keeps the write's answer), `SH/push_admission.rs` 244 (FIX 6867: the batch expects the origin's number) | `ref_landing_rules.rs` 63, `body.rs` push 30 |
| who may push, the origin anchor (DROP, cases) | `federation/git_push/anchor.rs` 211 | `git.origin.move` 15 |
| large files on git's wire (PORT): the upload checked before it is published, one copy in the Store | `LF/store.rs` 435, `LF/upload.rs` 433 (the rest of them is the Store's and Secret's: DROP rows) | `body.rs` lfs 55 |
| the pure modules | PORTED.md (4,943 old lines, 2,039 new) | unchanged |
Not carried this run, and why: the publication journal (DROP rows); the landing's LFS pointer admission (G3); the
checkout lease's paths (`SH/push_paths.rs`: `workspace.form`, G1, G38).

## What stays after an erase, and why
Of the pack's rows and bytes: nothing (the erase test scans every stored row for the ref's name and the kept id, and
the large bytes for the file's content). The erase
mark and the receipt lines keep each erased row's key: a plain fingerprint of the ref's name or kept id (CODEH-N9:
a guesser can test a common name such as a default branch's).

## What is NOT done, each with its reason
- `git.fetch`, `git.lfs.batch` (its answer names the host's addresses: G16), `git.export`, `git.import`, the mirror's verbs, the jobs `git.mirror.sync` and
  `git.maintain`: named in `lib.rs`, not declared. Export and import write git objects through stock git, as the old
  `export.rs` did through `git_wire` (a child process): G32. The pack bytes and large files: G3. The mirror: G7, G97,
  G16. No Setting is declared: no code of this build reads one (the seven keys are named; ruling (a)'s two RISKY ones
  take `KeyDecl::risky()` when declared).
- The filled port `workspace.form` for a git checkout: G38, G32, G1.
- The ref "under the pusher's branch" and a push that becomes a change in the queue (CHOICE[GIT-3]): G3, `merge-queue`.

## Names others lean on
No pack leans on this one. The forms (`forms.rs`): `RefsArgs`, `RefsSeen`, `OriginRow`, `RefRow`, `KeepRow`, `PushArgs`
(with `RefUpdate`), `Pushed`, `OriginMoveArgs`, `OriginMoved`, `KeepArgs`, `Kept`, `LfsRow`, `LfsPutArgs`, `LfsPut`,
`LfsGetArgs`, `LfsBytes`, `LfsVerifyArgs`, `LfsVerified`.

