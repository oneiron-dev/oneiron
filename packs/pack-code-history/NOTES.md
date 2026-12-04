# pack-code-history (the pack `code`): notes of its first build

The three numbers, on the builders' machine while other builds ran (load 19 to 77): `cargo check -p pack-code-history`
after a one-line edit 0.67 s (the median of three, one run of `tools/crate_seconds.sh`; the whole workspace's check after
such an edit 4.04 s); the tests 2.42 s by the same tool, and 1.9 to 8.9 s over more than twenty runs after an edit of
`tools/test_change.py pack-code-history` (71 tests: 54 of the pure parts and the declaration, 17 through the base host);
5,272 lines of Rust. Of them 1,572 are the spine built here (declaration, forms, stored forms, body), 2,132 the pure
parts ported before it (`PORTED.md`) and 1,568 tests (856 of them this build's). The COLD check is over 10 s because of
the two grammars: 36.1 s right after a merge of the core (one run), and by the earlier measurement 12.8 s with the Rust
grammar alone and about 51 s with the CommonJS one; nothing is behind a feature.

What the pack keeps today: a repository (an Entity), its commits and their trees (Records written from the repository),
the bytes of its files (rows by hash that use large bytes), its pointers (rows one writer moves), changes, conflicts
(Claims), and the symbols of the tree its green pointer names with the edges between them (Entities and Memory's
edges, made again by the job that hears the pointer). A FILE AS A DOCUMENT is not built: it waits for the core's
document handles (G37), and the code says where it joins (`NEED[G37]`). No second store of file text was made.

## The gate, sentence by sentence (the brief's section 6)

| # | The sentence, short | State | The test (`tests/code_history/`) |
| --- | --- | --- | --- |
| 1 | Three files edited as documents, committed, edited again: the read at the commit and the live read differ | NOT PASSED: G37 | none |
| 2 | Two advances from one old value: one lands naming both commits, the other answers `code.pointer_moved` and loses nothing; a repeat gets the first answer | PASSED | `gate::of_two_advances_from_one_old_value_one_lands_naming_both_commits_the_other_answers_pointer_moved_and_loses_nothing_and_a_repeat_gets_the_first_answer` |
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
- A write's kept answer holds ids and counts. A refusal's text holds a rule or the short form of an id, never a
  path, a message or a pointer's name. The ingest's row (`code.ingest`) holds an id and three counts.
- A row a body DELETED comes back from another machine at the next exchange (the guide's limit): the symbols and
  edges the ingest deletes when green moves are such rows. Not built around.

## What is NOT done, each with its reason

- A file as a document: the kind `code.file`, a live read, forks under a change, blame and diff by operation, a
  path's mode and presence as operations, the keys `code.file.document_bytes` and `code.index.at`. G37 (and G192).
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
- An advance computes ONE link again (the commit's tree hash and its fold from its parent's stored fold);
  `code.verify` computes the whole chain.
- A stranded advance does not become a change by itself: the caller that was answered `code.pointer_moved` opens one.
- An ingest that Memory refuses for one repository leaves that repository as it was and is not tried again until its
  green pointer moves again (one refusal would stop the stretch for every other repository).
- The trees of a conflict claim are 40-hex object ids (the ported rule); the vault's own tree hash is 32 bytes.
- The evidence of a commit is kept, never judged (`CHOICE[CODEH-2]`). The undo verbs of capture, withdraw and
  resolve are the brief's and are doubted (a line for the lead).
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
`code.pointer`; `artifacts` calls the entry `code.artifact.versions` once the Owner names this pack as the filler
of the kind `code.repository`. A pointer's row: table `code.pointer`, key the repository's stored id, `/`, the name.
A power is its verb's own name. A member's preset holds the reads and the writes of code (the design's `code.read`
and `code.write`). Given by name, not by a role: `code.pointer.advance` (the design's `code.head.advance`) and
`code.repo.register`, `code.repo.capture`, `code.repo.archive`, `code.repo.restore` (its `code.admin`).
