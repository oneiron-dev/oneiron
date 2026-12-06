# pack-git-bridge: notes of the first build (brief `git-bridge`)

THE THREE NUMBERS (on the builders' machine, loaded, 8 builders): lines of Rust 3,212 in the crate (code 2,524, tests
apart: this run added about 460 of code and 300 of tests to the 2,039 + 682 of the pure modules, PORTED.md); `cargo
check -p pack-git-bridge` after a one-line edit: see "Seconds" below; `tools/test_change.py pack-git-bridge`: 65
tests in 11.5 s (build 4.3 s, run 7.5 s).

## What this build is
The pure modules ported ahead (PORTED.md, unchanged here except that `RefUpdate` is also the form of a push's move)
and the first declared part of the pack, on the core as it is:
- kinds `git.origin`, `git.ref`, `git.keep`, each a table with `ReaderRule::ReadersOfSources`, written FROM the
  repository's Entity row `code.repository`, so a reader not shown the repository is shown none and its erase takes
  them. A ref or keep row's key is the repository's stored id, `/`, then a FINGERPRINT of the name (`git.ref.key`,
  `git.keep.key`): the erase mark and the receipt lines keep a row's key past its erase (found by the erase test).
- `git.refs` (read), `git.push` (the ref moves of one push), `git.origin.move`, `git.keep`. Their forms: NAMES below.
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
3. NOT PASSED: G3, G16. The digest check is ported pure (`lfs_batch_wire::check_lfs_digest`, its tests).
4. PART. Whole or none at the Gate: `sentence_4_a_push_lands_whole_or_not_at_all` (a raced move and a missing object
   each land no move of two). NOT PASSED: the stop of a process between steps of a push with a pack (G3, G32), the
   workdir made again from rows (G38), `git.maintain` at a tick (G32, G38).
5. PART. `sentence_5_a_caller_without_git_refs_for_the_repository_gets_no_ref`: without `git.refs` the Gate refuses;
   a member of another world who holds it there is answered `git.not_there`; the member given it at home reads the
   ref first. NOT PASSED: no object (`git.fetch`: G3, G32); the masked bytes (G97).
6. PART. `an_erase_of_the_repository_takes_its_origin_refs_and_keep_rows_with_the_body_switched_off`: the three
   rows, the ref's name and the kept id are found in stored rows first; after the erase no row of the pack's and no
   table holds either. NOT PASSED: packs, maps, large-file rows (G3), the mirror row (G7), the workdir (G38).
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
| the pure modules | PORTED.md (4,943 old lines, 2,039 new) | unchanged |
Not carried this run, and why: the publication journal (DROP rows); the landing's LFS pointer admission (G3); the
checkout lease's paths (`SH/push_paths.rs`: `workspace.form`, G1, G38).

## What stays after an erase, and why
Of the pack's rows: nothing (the erase test scans every stored row for the ref's name and the kept id). The erase
mark and the receipt lines keep each erased row's key: a plain fingerprint of the ref's name or kept id (CODEH-N9:
a guesser can test a common name such as a default branch's).

## What is NOT done, each with its reason
- `git.fetch`, `git.lfs.*`, `git.export`, `git.import`, the mirror's verbs, the jobs `git.mirror.sync` and
  `git.maintain`: named in `lib.rs`, not declared. Export and import write git objects through stock git, as the old
  `export.rs` did through `git_wire` (a child process): G32. The pack bytes and large files: G3. The mirror: G7, G97,
  G16. No Setting is declared: no code of this build reads one (the seven keys are named; ruling (a)'s two RISKY ones
  take `KeyDecl::risky()` when declared).
- The filled port `workspace.form` for a git checkout: G38, G32, G1.
- The ref "under the pusher's branch" and a push that becomes a change in the queue (CHOICE[GIT-3]): G3, `merge-queue`.

## Names others lean on
No pack leans on this one. The forms are NAMES.md of the job (`forms.rs`): `RefsArgs`, `RefsSeen`, `OriginRow`,
`RefRow`, `KeepRow`, `PushArgs` (with `RefUpdate`), `Pushed`, `OriginMoveArgs`, `OriginMoved`, `KeepArgs`, `Kept`.

## Seconds
See the hand-in of this run for `tools/crate_seconds.sh pack-git-bridge`.
