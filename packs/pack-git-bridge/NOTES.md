# pack-git-bridge: notes of the first build and its first mend (brief `git-bridge`)

THE THREE NUMBERS (on the builders' machine, shared with other builders): `cargo check -p pack-git-bridge` after a
one-line edit 0.59 s (median of 3, `tools/crate_seconds.sh`; the workspace's check after it 0.72 s); its tests 19.5 s
by `cargo test -p` and 66 tests in 11 to 38 s by `tools/test_change.py` (build 2 to 30 s, run about 9 s; the spread is
the machine's load); lines of Rust 3,768 in the crate (this run: 647 of code and 403 of tests, beside the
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
- `git.refs` (read), `git.push` (the creates of one push), `git.push.force` (any moves of one push: it asks),
  `git.origin.move` (the Owner's direct call only), `git.lfs.put`, `git.lfs.get` (read), `git.lfs.verify` (read).
  Their forms: NAMES below.
- CHOICE[GIT-10] (the mend of the reading's HIGH line): a rewrite or a delete goes through `git.push.force`, which
  declares the core's guarded effect `checkin.effect.protected_ref_move_or_delete`, so Check-in asks at EVERY call
  (the Owner is held for one confirm, everyone else asked) until the Owner relaxes
  `checkin.guard.protected_ref_move_or_delete`. Stricter than the brief, which asks only for a protected ref; never
  looser. `git.push` takes creates only and refuses any move that names an old id or no new id with
  `git.needs_push_force`, decided from the input before anything is read: this build holds no commit graph, so it
  cannot tell a fast-forward from a rewrite, and a "this is not a force" flag would be the caller's word. The relaxed
  form (only a protected ref asks) is GITB-N1. `git.push.force` declares the loss "data with no copy".
- CHOICE[GIT-4] a large file's bytes are the Store's: `git.lfs.put` checks the declared size, then the SHA-256
  (`check_lfs_digest`, ported), also for a file the repository holds already, and stages and binds new bytes to the row
  in one batch. The bytes travel in the verb's input until a host stages a large body (G3).
- CHOICE[GIT-1] a push's moves are one batch: it expects the origin row and every ref row as read, so a raced push or a
  moved origin lands nothing (the old landing's coordinator lock and compare-and-set for each ref, `SH/landing.rs`).
- CHOICE[GIT-2] the body the brief names is an organ; no host starts one (G32), so this build's body is compiled and
  runs no process.
- `git.origin.move` is the Owner's: the body refuses `git.not_the_owner` unless
  `cx.actor_is_owner(&core.owners()?) && !core.called_by_a_body()`; a member who holds the verb is held by the Gate,
  and after a yes still refused. Its undo is Unstated (the brief: ByVerb the same verb): a move back to the machine
  before is a number one above, not the number before, so a push that expected the old number stays refused. It
  becomes ByVerb when a call can restore the machine and the number before.
- A push refused for an origin number names no number: the number is `git.refs`' to tell.
- In THIS build "here" is "a ref tip of the repository or a kept id", and NO VERB WRITES A KEEP ROW: the first build's
  `git.keep` let a holder write any id as present (the reading's LOW line), so it is not declared. A keep row comes
  only with the objects it names (an export, G32; a push's pack, G3). Until then no ref can be created through the
  base host: a create needs its commit here. The push's rules stand as properties
  (`after_any_run_of_landed_pushes_every_ref_tip_is_a_kept_id`, the races, the grammar) and the doors prove their
  refusals; the landing of a ref waits for G32 or G3.

## The gate (brief section 6), sentence by sentence
1. NOT PASSED: G32 (no host starts the organ that runs `git http-backend`), G3, G16. The advertisement's rule (a ref
   is shown only when its objects and large files are here) is ported pure (`advertisement_rewrite`, its tests).
2. NOT PASSED: G3 (a push's pack in the verb's input), G32, G16; the queue's change waits for G3 (`merge-queue`).
3. PART. `sentence_3_a_large_file_up_and_down_a_body_that_does_not_match_its_sha256_answers_git_lfs_digest_differs_and_the_bytes_are_one_copy`:
   a wrong SHA-256 and a wrong size each answer `git.lfs_digest_differs` and leave no byte; a true body comes back
   whole and in a stretch; verify needs the id and the size; the same bytes in two repositories are one file of large
   bytes in the Store (`large_bytes_holding`). NOT PASSED: through git's wire with a stock client (G16, G32) and a
   body larger than an input (G3).
4. PART. Whole or none at the Gate: `sentence_4_part_a_push_with_a_move_whose_objects_are_not_here_lands_no_move`;
   a raced move and a second create of one name are the pure rules' properties (no ref can stand through the base
   host: G32, G3). NOT PASSED: the stop of a process between steps of a push with a pack (G3, G32), the
   workdir made again from rows (G38), `git.maintain` at a tick (G32, G38).
5. PART. `sentence_5_a_caller_without_git_refs_for_the_repository_gets_no_ref`: without `git.refs` the Gate refuses;
   a member of another world who holds it there is answered `git.not_there`; the member given it at home reads the
   origin first (no ref can stand: G32, G3). NOT PASSED: no object (`git.fetch`: G3, G32); the masked bytes (G97).
6. PART. `an_erase_of_the_repository_takes_its_origin_and_large_files_with_the_body_switched_off`: the origin and
   large-file rows and the file's bytes are found first; after the erase no row of the pack's, no table and no large
   bytes hold them. Refs and keep rows are written by the same `put` from the same row, but none can stand (G32, G3). NOT PASSED: packs, maps (G3, G32), the mirror row (G7),
   the workdir (G38).
7. NOT PASSED: G7, G97, G16.
8. PART. `sentence_8_a_members_force_of_the_protected_branch_is_held_for_an_ask_and_lands_nothing_until_the_yes`:
   the plain push refuses a delete naming `git.push.force`; the forcing push is held for the Owner's one confirm and a
   member's for an ask, nothing runs before the yes, and the act runs once after it. NOT PASSED: a kept commit that
   outlives its ref, and the landing after the yes of a standing branch (no keep row and no ref can be written: G32,
   G3); the relaxed form, only a protected ref asks (GITB-N1); `code.read` with every git file deleted (G32).
9. PART. `sentence_9_after_git_origin_move_a_push_that_expects_the_old_number_is_refused_git_not_origin_here`,
   `sentence_9_a_ref_write_where_no_origin_is_set_answers_git_not_origin_here`,
   `sentence_9_a_push_refused_for_a_stale_origin_names_no_origin_number` and
   `git_origin_move_by_a_member_who_holds_the_verb_is_refused_and_the_origin_stays`. NOT PASSED: a ref write on a machine
   that is not the origin (GITB-N2: a body is not told its machine; G86).
The four every pack owes: installed and used with no step by hand (every test's set-up: `install`, no Grant by hand
for the Owner; a member's `git.refs` is given by name, as the brief says, with `give`); close, reopen and tick
(`close_reopen_and_tick_give_the_same_origin_and_refs_once`); the second reader (sentence 5's test); the erase with the body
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
Of the pack's rows and bytes: nothing (the erase test scans every stored row and the large bytes for the file's
content; refs and keep rows cannot be written in this build). The erase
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
(with `RefUpdate`; also `git.push.force`'s), `Pushed`, `OriginMoveArgs`, `OriginMoved`, `LfsRow`, `LfsPutArgs`, `LfsPut`,
`LfsGetArgs`, `LfsBytes`, `LfsVerifyArgs`, `LfsVerified`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: Only the owner's own direct act runs a worktree as the host user; a seat's or agent's worktree runs confined. Guard: `worktree::tests::only_the_owners_own_direct_act_runs_a_worktree_as_the_host_user`. Break: in `src/worktree.rs`, `make`, `let owners = cx.actor_is_owner(&core.owners()?) && !core.called_by_a_body();` becomes `let owners = true;`.
- **sole-copy data lost**: A non-owner git.push takes creates only; every move of a standing ref goes through git.push.force and its guarded ask. Guard: `tests/owner_key_origin.rs::opening_signal_origin`. Break: in `src/body.rs`, `push`, `.any(|update| update.old_oid.is_some() || update.new_oid.is_none())` becomes `.any(|update| update.old_oid.is_some() && update.new_oid.is_none())`.
- **sole-copy data lost**: A push lands nothing when a ref name is outside git's grammar, proposed twice, or under refs/replace/. Guard: `tests::a_name_twice_under_refs_replace_or_outside_the_grammar_lands_nothing`. Break: in `src/ref_landing_rules.rs`, `check_ref_moves`, `if !reasons.is_empty() {` becomes `if false && !reasons.is_empty() {`.
