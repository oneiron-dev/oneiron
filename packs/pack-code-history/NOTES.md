# pack-code-history (the pack `code`): notes of its first build

The three numbers, on the builders' machine while other builds ran (load 19 to 77): `cargo check -p pack-code-history`
after a one-line edit 0.67 s (the median of three, one run of `tools/crate_seconds.sh`; the whole workspace's check after
such an edit 4.04 s); the tests 2.42 s by the same tool, and 1.9 to 8.9 s over more than twenty runs after an edit of
`tools/test_change.py pack-code-history` (71 tests: 54 of the pure parts and the declaration, 17 through the base host);
5,272 lines of Rust. Of them 1,572 are the spine built here (declaration, forms, stored forms, body), 2,132 the pure
parts ported before it (`PORTED.md`) and 1,568 tests (856 of them this build's). The COLD check is over 10 s because of
the two grammars: 36.1 s right after a merge of the core (one run), and by the earlier measurement 12.8 s with the Rust
grammar alone and about 51 s with the CommonJS one; nothing is behind a feature.
After the mend run of the second reading (same machine): 81 tests (59 of the pure parts and the declaration, 22
through the base host; 82 with the erased actor's door); the check after a one-line edit 0.43 s (three runs, load about 6); the tests by
`tools/test_change.py pack-code-history` 2.4 s at a load of 7, 45.8 s at a load of 180; 5,762 lines of Rust (4,838
under `src/` with the modules' own tests, 924 under `tests/`).
After the mend run of the third reading (same machine, load 10 to 15): 87 tests (61 of the pure parts and the
declaration, 26 through the base host); the check after a one-line edit 0.43 s (two of three runs; the first after
the edits 5.3 s); the tests by `tools/test_change.py pack-code-history` 9.1 s with an 8.0 s build, 1.1 s the run;
6,054 lines of Rust (4,996 under `src/` with the modules' own tests, 1,058 under `tests/`).

What the pack keeps today: a repository (an Entity), its commits and their trees (Records written from the repository),
the bytes of its files (rows by hash that use large bytes), its pointers (rows one writer moves), changes, conflicts
(Claims), and the symbols of the tree its green pointer names with the edges between them (Entities and Memory's
edges, made again by the job that hears the pointer). A FILE AS A DOCUMENT is not built: it waits for the core's
document handles (G37), and the code says where it joins (`NEED[G37]`). No second store of file text was made.

## The gate, sentence by sentence (the brief's section 6)

| # | The sentence, short | State | The test (`tests/code_history/`) |
| --- | --- | --- | --- |
| 1 | Three files edited as documents, committed, edited again: the read at the commit and the live read differ | NOT PASSED: G37 | none |
| 2 | Two advances from one old value: one lands naming both commits, the other answers `code.pointer_moved` and loses nothing; a repeat gets the first answer | PASSED IN PART (by the answer): the answer names both commits. The receipt half ("its receipt names both commits") is NOT PASSED: need CODEH-N3 (a receipt holds the keys of the rows that changed and the pack's word `code.advanced`, no id the pack names; the test asserts that it names no commit) | `gate::of_two_advances_from_one_old_value_one_lands_naming_both_commits_the_other_answers_pointer_moved_and_loses_nothing_and_a_repeat_gets_the_first_answer` |
| 3 | A revert: the head's tree is the old tree, every commit stays, `code.verify` folds the chain; one commit row changed below the Gate answers `code.fold_differs` | PASSED, on trees of bytes | `gate::after_a_revert_the_heads_tree_is_the_old_tree_every_commit_is_still_there_verify_folds_the_chain_and_a_commit_row_changed_below_the_gate_answers_fold_differs` |
| 4 | Closed after a commit and before its advance: the commit stands, the same advance lands once, the ingest owed for the newest green runs once | PASSED on one machine; across two machines NOT PASSED: G86 | `gate::closed_after_a_commit_and_before_its_advance_the_commit_stands_the_same_advance_lands_once_and_the_ingest_owed_for_the_newest_green_runs_once` |
| 5 | A file renamed while a fork of it is open; the blame names each actor for its own unit | NOT PASSED: G37. Built without it: the blame by unit over commits (`owed::a_blame_names_for_each_unit_the_commit_that_last_changed_it_and_who_recorded_it`) | none |
| 6 | A reader who may not read the project gets nothing from `code.read`, `code.diff`, `code.blame`, `code.verify` | PASSED (also `code.pointer.read`; in the project without the power, in another place with it) | `gate::a_reader_who_may_not_read_the_repositorys_project_gets_nothing_from_read_diff_blame_and_verify_no_path_no_symbol_no_commits_receipt` |
| 7 | Erase one file: its document, forks, symbols, edges and index entries go; a read at an older commit answers `code.version_missing` for that path | NOT PASSED: G37. Its edge part needs no second act: G45 is met by Memory's edge move. Built without it: the erase of a whole repository (below), and the erase of one file's BYTES with the symbols read from them and their edges (`owed::an_erase_of_one_files_bytes_takes_the_symbols_read_from_them_and_their_edges_and_a_read_of_that_path_answers_version_missing_while_the_rest_is_served`) | none |
| 8 | A repository kept by pointer says so in its row; after `code.repo.capture` every path is read from the vault. No paid call, nothing sends | PASSED | `gate::a_repository_kept_by_pointer_says_so_in_its_row_and_after_a_capture_every_path_of_its_snapshot_is_read_from_the_vault`, and `tests::no_verb_moves_money_calls_a_port_or_sends_and_no_key_is_risky` |
| 9 | A conflict recorded; an edit of a conflicted path still lands; a resolve writes a newer claim and the first stays readable | PASSED (the evidence is rows the act is shown; a row it is not shown is refused) | `gate::a_conflict_is_recorded_over_evidence_the_act_is_shown_an_edit_of_a_conflicted_path_still_lands_and_resolve_writes_a_newer_claim_while_the_first_stays_readable` |

What every pack owes: installed and used with no step by hand (every test's first lines); close, reopen and tick
(sentence 4's test); the second reader (sentence 6's test); the erase with the body switched off
(`owed::an_erase_of_the_repository_takes_its_commits_trees_pointers_changes_conflicts_and_bytes_with_the_body_switched_off`:
every stored row and the large bytes are scanned for the repository's name, its folder, a message, a path, an
intent and a symbol, after asserting where they sit before).

Doors of the second reading (`tests/code_history/mends.rs`, `src/unit_blame.rs`, `src/tests.rs`): a file past
`code.file.document_bytes`, or whose tree names a huge length, is one unit and no byte of it is read; a restore of a
repository that is not archived answers `code.not_there`; the one-pass blame against its plain definition (a
property that also counts the files read).

Doors of the third reading: an advance folds every link back to the nearest commit a pointer of the repository
stands on, and a parent row changed below the Gate stops it; a walk is refused only past a ceiling the Owner set,
and 0 is no ceiling; a pack that lists `code.blob` and `code.ingest` in `hears` is told nothing of either; after
the erase of an actor `code.blame` and `code.read` name them no more and the versions entry still does; a project
member is told a commit and its message and no writer; a symbol with more edges than one read asks for loses every
edge its tree no longer gives; the rows a read of a repository's edges is handed (`body/writes.rs`); the keys'
places and the declared bound (`src/tests.rs`); one spelling of a vault tree's hash (`conflict_claim.rs`).

Doors beside the gate: the symbols and edges in the ingest's one act, and their delete when green moves; CommonJS
files; a symbol's id (two repositories share none, an edit above moves none); the key `code.snapshot.files`; the
archive, restore and withdrawal; a commit recorded from a wider place is kept at the repository's project; the
diff, a stretch of a file and the trees that are refused; the member's preset; one call
of the port `artifacts.kind` through the pack `artifacts` itself, the forms compared byte for byte.

## The old lines each piece stands for

Old paths as in `PORTED.md` (`CD/`, `CR/`, `CS/`, `SN/`). Lines of this build are code lines, tests apart.

| Piece | Old lines | Here |
| --- | --- | --- |
| The declaration, the kinds and the forms (`CD/types.rs`, `codec.rs`, `mod.rs`; `CR/types.rs`, `mod.rs`, `codec.rs`, `tree_codec.rs`; `CS/mod.rs`) | 451 | 610 (`lib.rs` 151, `declaration.rs` 95, `forms.rs` 364: the forms of 18 verbs are published here for four packs) |
| Commit, pointer and revert (`CR/storage.rs`, `forks.rs`, `graph.rs`, `commit_metadata.rs`, `queue.rs`, `queue_root.rs`) | 1,537 | about 330 (`rows.rs` 145, the commit, revert, pointer and verify parts of the body) |
| The advance that gave way (`CR/proposals.rs`) | 261 | about 25 (`code.pointer_moved`; `code.change.open` and `withdraw`) |
| Symbols as entities, edges in Memory's graph (`CS/codec.rs`, `keys.rs`, `storage.rs`, `manifest_reads.rs`, `types.rs`, `relations.rs`, `validate.rs`) | 2,443 | about 130 (the ingest, `symbols`, the read of symbols) |
| A repository kept by pointer, and its snapshot (`SN/snapshot.rs`, `repo_ref.rs`) | 908 | about 110 (register, capture, the tree handed in, its text form) |
| Blame and diff (`CD/blame.rs`, `verbs.rs`, `review_views.rs`, the rest of `CS/document_view.rs`) | 1,232 | about 75, over commits; by operation waits for G37 |
| A file as a document (`CD/storage.rs`, `session.rs`, `storage/view_fork.rs`), a path's mode and presence (`CD/file_metadata.rs`) | 1,174 | 0: G37 |
| The pure parts ported before this build | see `PORTED.md` | 2,132 |
| The body's frame (dispatch, the act, reads of rows) | new | 187 (`body.rs`) |

## What stays after an erase, and why

- After the erase of a REPOSITORY: no row and no large bytes of the pack's (the scan above). The core's own rows keep
  ids, as for every pack.
- After the erase of ONE FILE's bytes (the row of the kind `code.blob`): the bytes, the symbols read from them and
  the edges of those symbols are gone, and a read of that path answers `code.version_missing`. The commits that
  named the file still name its path, the plain hash of its bytes and their length: whoever holds the same bytes
  can tell that they were there. A symbol is written from its repository and from the bytes it was read from.
- After an erase of ONE COMMIT's Record: its message and its link are gone. The Records that hold its tree (paths,
  hashes, lengths) and the rows of its files' bytes stay: another commit (a revert) may name the same tree, and they
  go with the repository or with an erase of their own. `code.verify` over a chain that passed through the erased
  commit answers `code.fold_differs` and names the commit that is gone. The erase of one FILE at every commit is
  sentence 7 and waits for G37.
- After the erase of an ACTOR: the stamp of every row they wrote keeps their id (the core's; need CODEH-N2).
  `code.blame` and `code.read` name them no more; the versions answered to `artifacts` still do (its form holds an
  id: the lead line CODEH-VERSIONS-WRITER).
- A write's kept answer holds ids and counts. A refusal's text holds a rule or the short form of an id, never a
  path, a message or a pointer's name. The ingest's row (`code.ingest`) holds an id and three counts.
- A row a body DELETED comes back from another machine at the next exchange (the guide's limit): the symbols and
  edges the ingest deletes when green moves are such rows. Not built around.

## What is NOT done, each with its reason

- A file as a document: the kind `code.file`, a live read, forks under a change, blame and diff by operation, a
  path's mode and presence as operations. G37 (and G192). The key `code.file.document_bytes` is read (a file past it
  is not read as text by the ingest, the diff and the blame, and nothing is refused) and is offered at the vault
  ALONE: the ingest is a job that hears at the vault and reads the values of its one act.
- The brief's key `code.index.at` is NOT declared until G37: no code would read it (the ingest reads the tree green
  names), and a pack declares nothing that no code reads.
- A pointer moved on two machines. G86. The design's way until then (one machine writes a repository's pointers and
  the move is refused elsewhere) is NOT built either: a body is not told which machine it runs on. Two machines that
  move one pointer while apart meet by the core's rule for a plain row, and the write that gives way is not kept.
- A Grant narrowed to a repository with paths. G20: one project for each repository.
- The port `artifacts.kind`: ONE operation is filled (`versions`). `units`, `carry`, `file` and `pin` are not: the
  locator's rebind is ported (`code_locator`) and not wired; a tree as one exported file has no form yet.
- The ingest parses EVERY Rust and CommonJS file of the tree again when one of them changed (correct, not narrow),
  and hands Memory's edge move the growing batch once per edge: not measured on a large tree. A symbol's id hangs on
  its path (a renamed file gets new ids until the id can hang on the file's document), its place is lines, not a cursor.
- The ingest runs on the HOME machine (the form of a job that hears), not on every machine as the brief words it:
  symbols and edges are Memory's rows and go where Memory's rows go. `CHOICE[CODEH-4]`'s second half (edges made
  again on each machine) is not built.
- A repository's row keeps how it was registered: after a capture it still says `pointer`. `Captured.left_outside`
  and `code.read` say what the vault holds.
- An advance computes again every link from its target back to the nearest commit that a pointer of the repository
  stands on (the moved pointer or another: head, green, a branch), and back to the root where none does. What it
  does NOT see: a row changed below a commit a pointer stands on, and the commit a revert names when that one lies
  below it (its stored fold is taken as it stands). `code.verify` computes the whole chain and finds both. The read
  of the repository's pointers is under its own key prefix: as many rows as it has pointers.
- AFTER THE ERASE OF AN ACTOR, exactly: `code.blame` and `code.read` (a commit's read) name them no more: these
  two carry a writer's id only while the act's view still shows that person's row (`writer` is `None` otherwise).
  ONE answer cannot withhold them: the entry that answers the pack `artifacts` its versions. That form is the other
  pack's, holds an id with no empty case, and a version cannot be left out (its number is its place in the chain):
  the lead line CODEH-VERSIONS-WRITER. Both halves are proved by
  `mends::after_the_erase_of_an_actor_blame_and_a_commits_read_name_them_no_more_and_the_versions_entry_whose_form_holds_an_id_still_does`.
  The STORED stamp of the commit's row is the core's and still names them: "no row names them" (the old cases FIX
  6258, 6868, 7348, 7390) is NOT PASSED, need CODEH-N2.
- WHO IS TOLD A WRITER: a body cannot tell "erased" from "not shown", so the rule stays on the safe side, and today
  a project member's view shows no person's row, not even their own. The writer is answered only to a caller who is
  shown that person; until CODEH-N2 that is the Owner. A member who reads the repository is told the commit and its
  message and NO writer (`mends::a_project_member_who_reads_the_repository_is_told_the_commit_and_its_message_and_no_writer_...`).
- The ingest reads the symbols of the whole project once for a stretch (not once for each repository that moved):
  one repository's symbols alone need a read that filters on a field, need CODEH-N1. It reads the EDGES that leave
  each symbol of its repository by the key's prefix in pages of 32, never with no limit: a repository's own edges and
  at most one page more for each of its symbols, whatever else the table holds (the unit test in `body/writes.rs`
  counts the rows a read is handed for repositories of unlike size).
- An edge that stands is not put again (Memory refuses a second row under one key). Before the third mend run a
  second ingest of a tree that KEPT any edge was refused by Memory and the repository left as it was: no test had a
  kept edge. The door `gate::a_symbol_with_more_edges_than_one_read_asks_for_...` holds both.
- A walk of a chain is refused only past a ceiling the OWNER set: `code.chain.commits` is 0, no ceiling, by default
  (the old rule: never refused past a step count). With a value over 0 a longer walk answers `code.chain_too_long`
  and names the key: a verify, an advance's fold, a blame that is still following a unit, a revert's ancestor rule,
  the versions of a repository. The key is declared as a bound that refuses work (a count; its carrier is the walk's
  own bound). A call from a wider place than the repository's project reads that place's value of a key.
- With no ceiling a walk still ends: a revert's ancestor walk and the versions of a repository end at a commit they
  met before (rows changed below the Gate, or another machine's, can name each other as parents; no verb writes
  such rows), as the verify and the blame did. The door changes a commit's parent below the Gate and asks all four
  (`mends::with_no_ceiling_a_chain_whose_rows_name_a_cycle_ends_the_walk_...`). An advance's fold has no such guard
  of its own: a link of a cycle does not fold, and the fold refuses there.
- `code.repo.capture` checks a file's hash against the tree, not the length the tree names: a tree handed in by
  hashes may name another length, and such a file is then never read as text (a line for the lead).
- A stranded advance does not become a change by itself: the caller that was answered `code.pointer_moved` opens one.
- An ingest that Memory refuses for one repository leaves that repository as it was and is not tried again until its
  green pointer moves again (one refusal would stop the stretch for every other repository).
- The evidence of a commit is kept, never judged (`CHOICE[CODEH-2]`).
- The three undo verbs stay as the brief names them (the lead's ruling). What each undo does NOT take back:
  `code.repo.archive` after a capture puts the repository out of reach and leaves the captured bytes in the vault;
  `code.change.open` after a withdrawal opens a NEW change and leaves the withdrawn one archived;
  `code.conflict.record` after a resolve records a NEW conflict and leaves the resolution believed.
- `PACK.md`, the text for models: the brief declares no file; none is shipped.
- No test on two machines. The door for a row changed below the Gate opens the closed Store itself (six lines of the
  test): the set-up has no helper for it.

## Choices built and marked (the brief's section 9)

`CHOICE[CODEH-1]` a repository is a row in a project: every row of it sits at its own place. `CHOICE[CODEH-2]`
"tested" is evidence the caller hands in. `CHOICE[CODEH-4]` symbols are written from their repository and their file's bytes;
edges are made again at each ingest. `CHOICE[CODEH-8]` the job and its verb are one entry, `code.symbols.ingest`.
`CHOICE[CODEH-9]` the archive and the withdrawal are declared verbs (and `code.repo.restore` is added: the
archive's true undo). `CHOICE[CODEH-10]` bytes that are gone are a missing version of that path.

## The names other packs lean on

`src/forms.rs` holds every form; `src/lib.rs` every name. Other packs call `code.pointer.read` (head and green),
`code.commit.record`, `code.pointer.advance`, `code.revert`, `code.read`, `code.diff`, `code.conflict.record`,
`code.conflict.resolve`, `code.change.open`, `code.repo.register`, `code.repo.capture`; they hear the kind
`code.pointer`, the ONE kind with a reader rule (`code.blob` and `code.ingest` declare none: a pack that lists them
in `hears` is told nothing); `artifacts` calls the entry `code.artifact.versions` once the Owner names this pack as the filler
of the kind `code.repository`. A pointer's row: table `code.pointer`, key the repository's stored id, `/`, the name.
A power is its verb's own name. A member's preset holds the reads and the writes of code (the design's `code.read`
and `code.write`). Given by name, not by a role: `code.pointer.advance` (the design's `code.head.advance`) and
`code.repo.register`, `code.repo.capture`, `code.repo.archive`, `code.repo.restore` (its `code.admin`).
A conflict's three trees, its resolved tree and a code locator's commit are named by Git's 40-hex id or by a vault
tree's hash (64 hex characters in LOWER case only, in a conflict as in a locator: one constant,
`rows::VAULT_TREE_HASH_HEX_LEN`), each by its exact length. Keys: `code.snapshot.files` and `code.chain.commits`
(at the vault and at a project), `code.file.document_bytes` (at the vault alone). The error word
`code.chain_too_long` joined. THE WRITER of a commit (`CommitSeen.writer`, `UnitBlame.writer`) is answered only to a
caller whose view shows that person's row; until need CODEH-N2 that is the Owner: a project member is told `None`.
