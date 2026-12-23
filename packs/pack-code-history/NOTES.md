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

After the run after the landing (0.2.0, on `rebuild` with the Gate's text door, J3): see "From 0.1.0 to 0.2.0"
below; the numbers of this run are in its hand-in.
After the second door run (0.2.0, the commit over documents; same machine, load 12 to 15): 97 tests (61 of the pure
parts and the declaration, 36 through the base host); the check after a one-line edit 0.55 s (one run); the tests by
`tools/test_change.py pack-code-history` 9.4 s with a 5.4 s build, 3.9 s the run; 6,856 lines of Rust, 2,660 of them
tests (`tools/check_budget.py`).

What the pack keeps today: a repository (an Entity), its commits and their trees (Records written from the repository),
the bytes of its files (rows by hash that use large bytes), its pointers (rows one writer moves), changes, conflicts
(Claims), and the symbols of the tree its green pointer names with the edges between them (Entities and Memory's
edges, made again by the job that hears the pointer). A FILE AS A DOCUMENT is begun since 0.2.0: the kind
`code.file` (an Entity with a text document, written from its repository) admits the pack `documents` by
`writer_admission`, `code.file.open` makes one with its first text, and the REAL `documents.edit` edits it through
the Gate's door (`document_door::a_code_files_kind_admits_the_documents_pack_...`). A commit pins file documents
(`TreePath::Document`: the file's entity and the version its read gave; bytes may stand beside them), `code.read`
reads each at its pin and live, and the file's erase takes its document, forks, symbols and edges
(`commit_over_documents`). No second store of file text.

## The gate, sentence by sentence (the brief's section 6)

| # | The sentence, short | State | The test (`tests/code_history/`) |
| --- | --- | --- | --- |
| 1 | Three files edited as documents, committed, edited again: the read at the commit and the live read differ | PASSED (the real `documents.edit`; `code.commit.record` over `TreeHanded::Documents` pins each file's version read with `read_many_at`; `code.read` at the commit reads each at its pin, `ReadWhat::Live` as it stands; the fold verifies; a diff reads both pins) | `commit_over_documents::a_commit_over_three_edited_file_documents_pins_their_versions_so_a_read_at_the_commit_gives_exactly_the_committed_texts_and_a_live_read_the_later_ones`; its doors: `commit_over_documents::a_tree_by_hashes_that_names_a_document_is_refused_and_a_file_of_another_repository_is_not_there` |
| 2 | Two advances from one old value: one lands naming both commits, the other answers `code.pointer_moved` and loses nothing; a repeat gets the first answer | PASSED IN PART (by the answer): the answer names both commits. The receipt half ("its receipt names both commits") is NOT PASSED: need CODEH-N3 (a receipt holds the keys of the rows that changed and the pack's word `code.advanced`, no id the pack names; the test asserts that it names no commit) | `gate::of_two_advances_from_one_old_value_one_lands_naming_both_commits_the_other_answers_pointer_moved_and_loses_nothing_and_a_repeat_gets_the_first_answer` |
| 3 | A revert: the head's tree is the old tree, every commit stays, `code.verify` folds the chain; one commit row changed below the Gate answers `code.fold_differs` | PASSED, on trees of bytes | `gate::after_a_revert_the_heads_tree_is_the_old_tree_every_commit_is_still_there_verify_folds_the_chain_and_a_commit_row_changed_below_the_gate_answers_fold_differs` |
| 4 | Closed after a commit and before its advance: the commit stands, the same advance lands once, the ingest owed for the newest green runs once | PASSED on one machine; across two machines NOT PASSED: G86 | `gate::closed_after_a_commit_and_before_its_advance_the_commit_stands_the_same_advance_lands_once_and_the_ingest_owed_for_the_newest_green_runs_once` |
| 5 | A file renamed while a fork of it is open; the blame names each actor for its own unit | PASSED IN PART: renamed (a commit names its ONE document at a new path) while a fork by the real `documents.fork` is open, the fork accepted by `documents.accept`: the edit is in the renamed file and `code.blame` follows the document across the rename. "Each actor for its own unit": NOT PASSED, DOCED-WRITER (`read_at` reaches no writer of an operation; the call that would end it: a read of a version's operations with each one's writer, as shown to the act's reader). The blame names the commit's recorder | `commit_over_documents::a_file_renamed_while_a_fork_of_it_is_open_takes_the_accepted_fork_and_its_blame_follows_the_document_across_the_rename` |
| 6 | A reader who may not read the project gets nothing from `code.read`, `code.diff`, `code.blame`, `code.verify` | PASSED (also `code.pointer.read`; in the project without the power, in another place with it) | `gate::a_reader_who_may_not_read_the_repositorys_project_gets_nothing_from_read_diff_blame_and_verify_no_path_no_symbol_no_commits_receipt` |
| 7 | Erase one file: its document, forks, symbols, edges and index entries go; a read at an older commit answers `code.version_missing` for that path | PASSED for the document, its fork, its symbols and their edges, with the body switched off, the store scanned at the erase's own commit (the tick whose receipt is the erase's; every table, then the large bytes, before any reopen) for a marker in the file's text, the fork's text, a symbol's name and BOTH PATHS the file had (a second commit renames it; as written and in hex), with a conflict and its resolution that copied those paths; each older commit answers `code.version_missing` for the path the caller names and serves the rest, and no answer of `code.read`, `code.blame` or `code.diff` at either commit names a marker (`commit_over_documents::an_erase_of_one_file_...`). A symbol is written from the file's entity, so Memory's erase takes it: no delete of the pack's. "Index entries": NOT PROVED with content, need CODEH-N6: the pack's kinds declare no index (the brief names `indexed: graph` for symbols and edges; declared, the ingest's batch is refused `gate.not_your_table` for Memory's own graph index rows), so Memory makes no entry to take; the test checks that no index row names them | `commit_over_documents::an_erase_of_one_file_takes_its_document_its_fork_its_symbols_and_their_edges_in_the_erases_own_commit_and_an_older_commit_answers_version_missing_for_that_path_and_serves_the_rest` |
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
of the port `artifacts.kind` through the pack `artifacts` itself (its forms are those of `forms-artifacts`).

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

- After the erase of a REPOSITORY: no row and no large bytes of the pack's (the scan above), its files' documents
  (`code.file`: path and text) with them since 0.2.0. The core's own rows keep
  ids, as for every pack.
- After the erase of ONE FILE's bytes (the row of the kind `code.blob`), since run 7 (the lead's ruling: a path is
  a name a person chose, whatever the file holds): the bytes, the symbols read from them, the edges of those
  symbols, EVERY PATH a commit's tree gave those bytes (their name rows, kind `code.path_name`, written from the
  bytes and from the repository) and every conflict claim and resolution that names such a path (written from those
  name rows: a claim's newer version may not name a plain table's row as a source, `memory.source_not_memory`) are
  gone in the erase's own commit: every table, as written and in hex, and the large bytes
  (`owed::an_erase_of_one_files_bytes_takes_...`). The commits that named the bytes keep their plain hash, their
  length and the id of the name row that is gone (`<mode> blob:<hash> <bytes> <name row>`): whoever holds the same
  bytes can tell that they were there. The tree hash binds the name row's id, so the tree still hashes to its commit.
  Bytes are kept once by their hash for every path of the repository that holds the same content: their erase takes
  every such path. A read of the path answers `code.version_missing`; a path never named answers the same word and
  the same why, which names no erase. A symbol is written from its repository and from the bytes it was read from.
- What stays of bytes named before run 7: a tree Record written before 0.2.0 named its bytes (a vault of 0.1.0)
  keeps each path of bytes in its line (`<mode> <hash> <bytes> <path>`), read and hashed as it was written; those
  paths go with the repository's erase, not with the bytes'. Bytes a commit names by hash before the vault holds them
  (a repository kept by pointer, `TreeHanded::Hashes`) are no row to write a name from: their name row is written from
  the repository alone, and a later capture cannot add the bytes as its source (need CODEH-N10).
- After an erase of ONE COMMIT's Record: its message and its link are gone. The Records that hold its tree (paths,
  hashes, lengths) and the rows of its files' bytes stay: another commit (a revert) may name the same tree, and they
  go with the repository or with an erase of their own. `code.verify` over a chain that passed through the erased
  commit answers `code.fold_differs` and names the commit that is gone. The erase of one FILE at every commit is
  sentence 7 (below).
- After the erase of ONE FILE's document (sentence 7): its document and every fork of it, the symbols read from it
  and their edges, EVERY PATH a commit's tree gave it (its name rows, kind `code.path_name`, written from the file)
  and every conflict claim and resolution whose paths name it (written from the file) are gone in the erase's own
  commit. The tree Records of every older commit that pinned it keep the file's entity id, the ids of the
  operations of the pinned version and the id of the name row that is gone (`<mode> doc:<file> <version> <name row>`):
  no word of its text and no path (the door's scan, as written and in hex). The tree hash binds the name row's id,
  never the path, so the tree still hashes to its commit and `code.verify` still folds. How a commit knows that an
  entry of its own lost its name: the entry stands with no name row; a path the caller names that matches no live
  name of a commit holding such an entry answers `code.version_missing` (its why names no erase), and the rest is served (the tree, the diff
  and the blame give the paths whose names stand). What `code.verify` no longer binds: the TEXT of a name row (it
  binds the row's id); a salted fingerprint that the erase makes unreadable needs a value no reader can guess, which
  a body cannot draw (need CODEH-N9), and an unsalted one would outlive the erase (the lead's ruling).
- OPEN LINE (the reading's MED at rows.rs:184, run 7): `code.verify` binds a name row's id, never its TEXT, so a name
  row changed below the Gate is served by `code.read` and the fold agrees. Binding the path needs a salt the erase
  takes (need CODEH-N9): an unsalted hash of the path would outlive the erase in the tree row and give the path back to
  whoever guesses it. No plain path is hashed into a row that outlives the erase.
- OPEN LINE (the reading's LOW at reads.rs:60, run 7): the lead asked that only a path the commit pinned answer
  `code.version_missing`. After the erase the commit holds no copy of that path (the erase took the name), so the
  pinned path cannot be told from a path never there without keeping something a guesser can test; sentence 7
  gives the erased path `code.version_missing`. Built: a path that matches no standing name of a commit with an
  unnamed entry answers `code.version_missing` whatever it is, and the why names no erase. The lead decides whether a
  path never there answers `code.version_missing` at EVERY commit (no answer would then change at an erase).
- OPEN LINE (the reading's LOW at writes.rs:352, run 7): a conflict claim is written from the files its paths name
  when it is recorded. A path no file has yet, given to a file by a later commit, is not a source of the claim: the
  file's erase leaves the path in the claim, in hex. No call adds a source to a row already written (need CODEH-N10).
- OPEN LINE (the reading's LOW at reads.rs:305): a version answered to `artifacts` whose commit pinned a document the
  erase took adds nothing for it to its bytes and carries no mark that it is short; the port's form has no such mark
  (CODEH-VERSION-WHOLE, a line for the lead: a mark on the published form of `artifacts`). Refusing would make every
  version unreadable after one erase.
- OPEN LINE (run 7's own reading): a symbol read from BYTES has an id made from its repository, its PATH, its kind,
  its name and its ordinal (unsalted, so that an edit above it keeps its id: old `code_symbol/keys.rs`, FIX 7809). The
  core keeps an erased row's key closed for good (`memory.row_erased`), so that key, a hash of the path, outlives the
  erase of the bytes: whoever guesses a path and a symbol's name can test the guess. A symbol of a file document
  hangs on the file's entity, not its path. Needs CODEH-N9 (a salt the erase takes).
- After the erase of an ACTOR: the stamp of every row they wrote keeps their id (the core's; need CODEH-N2).
  `code.blame`, `code.read` and the versions answered to `artifacts` name them no more: the versions' form holds an
  id, not an optional one, so a version whose writer the act is not shown names `reads::writer_withheld()` (an id
  made from the purpose `code.writer.withheld` alone, no person's). This ends the lead line CODEH-VERSIONS-WRITER.
- A write's kept answer holds ids and counts. A refusal's text holds a rule or the short form of an id, never a
  path, a message or a pointer's name. The ingest's row (`code.ingest`) holds an id and three counts.
- A row a body DELETED comes back from another machine at the next exchange (the guide's limit): the symbols and
  edges the ingest deletes when green moves are such rows. Not built around.

## What is NOT done, each with its reason

- A file as a document, beyond a commit over documents, a live read, a rename by a commit and the erase of one file
  (all built since 0.2.0): forks under a change (`documents.fork` under a `code.change`), blame and diff by operation
  (DOCED-WRITER), a path's mode and presence as operations, the file's own path after a rename (the entity keeps
  the path it was opened at: `code.file.open` at the new path makes a second document; the commit's name row holds
  the new path, but the core has no call that rewrites an Entity's label and fields: need CODEH-N7). A document past
  `code.file.document_bytes` is read whole before the ceiling is compared (the door gives a version's text, not its
  length: need CODEH-N8). A file's document is
  written from its repository, so the repository's erase takes it by Memory's lineage: its path and its text are
  in the scan of `owed::an_erase_of_the_repository_takes_...` (body switched off). The erase of ONE file is sentence 7. The key `code.file.document_bytes` is read (a file past it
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
  the versions of a repository. Since 0.2.0 the key declares NO work-refusal (its default refuses nothing, and the
  core's `RefusesWork` is said by a key whose default refuses work) and its strictest value is its default, 0: an
  unreadable Setting row reads as no ceiling, never as a ceiling of one commit. A call from a wider place than the repository's project reads that place's value of a key.
- With no ceiling a walk still ends: a revert's ancestor walk and the versions of a repository end at a commit they
  met before (rows changed below the Gate, or another machine's, can name each other as parents; no verb writes
  such rows), as the verify and the blame did. The door changes a commit's parent below the Gate and asks all four
  (`mends::with_no_ceiling_a_chain_whose_rows_name_a_cycle_ends_the_walk_...`). An advance's fold has no such guard
  of its own: a link of a cycle does not fold, and the fold refuses there.
- `code.repo.capture` checks a file's hash against the tree, not the length the tree names: a tree handed in by
  hashes may name another length, and such a file is then never read as text (a line for the lead).
- `code.change.open` with an id of the caller's (so that an inner call repeated after a failed outer batch opens the
  SAME change): NOT built. The body would have to find the change by its origin before the put, and the rule by which
  Memory makes a record's id from its origin is not offered to packs (it is for an entity: `entity_id`), and it is
  not copied: need CODEH-N5. What the core gives today is pinned: the same open asked twice opens a second change
  (`workspace_reads::codeh_n5_stands_...`, red the day it opens the same one).
- A stranded advance does not become a change by itself: the caller that was answered `code.pointer_moved` opens one.
- An ingest that Memory refuses for one repository leaves that repository as it was and is not tried again until its
  green pointer moves again (one refusal would stop the stretch for every other repository). Since 0.2.0 its word is
  KEPT: a row of `code.ingest` keyed `<the repository's stored id>/refused` (`IngestRefused`: the green commit and
  the word, no path), taken out by the next run that lands for that repository. No door makes Memory refuse inside
  the ingest today (the refusal that hid T1 is mended): the row is proved by the code path only.
- The evidence of a commit is kept, never judged (`CHOICE[CODEH-2]`).
- The three undo verbs stay as the brief names them (the lead's ruling). What each undo does NOT take back:
  `code.repo.archive` after a capture puts the repository out of reach and leaves the captured bytes in the vault;
  `code.change.open` after a withdrawal opens a NEW change and leaves the withdrawn one archived;
  `code.conflict.record` after a resolve records a NEW conflict and leaves the resolution believed.
- `PACK.md`, the text for models: the brief declares no file; none is shipped.
- No test on two machines. The door for a row changed below the Gate opens the closed Store itself (six lines of the
  test): the set-up has no helper for it.

## From 0.1.0 to 0.2.0 (the rule for every run on a landed pack)

0.1.0 landed in batch 119 (commit 8136a511a). 0.2.0 raises the MINOR number because a key changed meaning:
`code.chain.commits` reads an unreadable row as 0 (no ceiling) where 0.1.0 read it as 1, and it no longer declares a
work-refusal. It gains the kind `code.file`, the verb `code.file.open`, the receipt word `code.file_opened` (also in
the member's preset), the row of a refused ingest, the commit over documents (`TreePath::Document { file, version,
mode }`, `TreeHanded::Documents { files: Vec<FileNamed>, bytes: Vec<FileBytes> }` (documents and bytes in one tree),
`ReadWhat::Live { path }`, all variants appended; `TreePath` is no
longer `Copy`; a tree of bytes alone hashes as before, so 0.1.0's commits verify unchanged), `code.file.open`
answering the standing file of a path, and two reads of `code.read` asked for by `code-workspace` (variants
appended, so an older caller's bytes read as before): `ReadWhat::Commit` -> `ReadAnswer::Commit(CommitSeen)` (a commit
alone, no tree) and `ReadWhat::Change { change }` -> `ReadAnswer::Change(ChangeSeen { change, base, intent, withdrawn })`
(`workspace_reads::a_commit_is_read_alone_...`). Since the run of 6 Dec (still 0.2.0, the one rise since the landing): the kind `code.path_name` (a file
document's path at one commit, a Record written from the file); a document's line of a tree Record is
`<mode> doc:<file> <version> <name row's id>` and the tree hash keys a document by that id, never by its path (a
tree of bytes alone hashes as before); one file named under two paths of one tree is refused; a symbol read from a
file document takes its id from the file's entity (`doc:` and its stored id), not from its path, so a rename keeps
it (FIX 7809); a symbol of bytes keeps the path rule of 0.1.0. A tree Record of a document written by the run
before (its last part a path, not an id) does not read, and its commit answers `code.version_missing`; a symbol of a
document written by that run has the path rule's id, and the next ingest puts it under the file's id and deletes the
old one with its edges, once. No vault outside tests holds either. How a vault of 0.1.0 reads on after `pack.upgrade`:
- every row of 0.1.0 (repository, snapshots, commits, pointers, changes, conflicts, bytes, symbols, edges, the
  ingest's row `<id>/ingest`) is CARRIED OVER: its form is unchanged and reads as written;
- the chain's ceiling: a value the Owner set is carried over; no value reads as the default, no ceiling;
- the refused-ingest row and file documents are OFF until written: no row of them stands after the upgrade.
Proved by `upgrade::a_vault_holding_the_landed_version_is_offered_the_new_one_by_upgrade_runs_its_test_and_every_stored_row_of_the_old_form_reads_by_the_said_rule`
(the landed declaration rebuilt field for field in the test, its body today's code under the landed pin, so the
rows of the old form are written by today's writers, which this version did not change; the
vault reopened under a build of 0.2.0, then `pack.upgrade` and its test run). NOT PASSED in it: a vault
holding 0.1.0 run INTO 0.2.0's declaration (the candidate coming into force), need CODEH-N4; no upgrade step of the
pack's own is built. No step of the Gate calls `accept_upgrade` yet (the core's own TRIAL[join-T17-upgrade]), so the
pin in force stays 0.1.0's; a verb of 0.2.0 is still dispatched (the build's verb table) and its act is refused only
at its receipt word, `gate.receipt_word_not_declared`. Need CODEH-N4.

## Choices built and marked (the brief's section 9)

`CHOICE[CODEH-1]` a repository is a row in a project: every row of it sits at its own place. `CHOICE[CODEH-2]`
"tested" is evidence the caller hands in. `CHOICE[CODEH-4]` symbols are written from their repository and their file's bytes;
edges are made again at each ingest. `CHOICE[CODEH-8]` the job and its verb are one entry, `code.symbols.ingest`.
`CHOICE[CODEH-9]` the archive and the withdrawal are declared verbs (and `code.repo.restore` is added: the
archive's true undo). `CHOICE[CODEH-10]` bytes that are gone are a missing version of that path.

## The names other packs lean on

`src/forms.rs` holds every form; `src/lib.rs` every name. Other packs call `code.pointer.read` (head and green),
`code.commit.record`, `code.pointer.advance`, `code.revert`, `code.read`, `code.diff`, `code.conflict.record`,
`code.conflict.resolve`, `code.change.open`, `code.repo.register`, `code.repo.capture`, `code.file.open` (since
0.2.0: `FileOpenArgs { repository, path, text }` -> `FileOpened { file }`, the standing file again for the same path
and text, `code.invalid` for another text or a text past `code.file.document_bytes`; a commit over file documents:
`TreeHanded::Documents { files: vec![FileNamed { path, file, mode }], bytes: vec![FileBytes { .. }] }`; `ReadWhat::Live { path }`; the file's document is
`DocumentId::head(EntityId(file))`, edited by the pack `documents`, the one writer its kind admits); they hear the kind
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
The versions entry (`VersionSeen.writer`, the form of `artifacts`) holds `reads::writer_withheld()` in that case.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **sole-copy data lost**: A pointer advance naming a stale expected commit is refused and writes nothing. Guard: `tests/code_history/main.rs::gate::a_pointer_advance_with_a_stale_expected_commit_is_refused_and_writes_nothing`. Break: in `src/body/writes.rs`, `pointer_advance`, `if from != args.expected {` becomes `if false && from != args.expected {`.
- **sole-copy data lost**: A tree handed in by hashes names bytes only; a file document is handed by its entity and read in the act. Guard: `tests/code_history/main.rs::commit_over_documents::a_tree_handed_by_hashes_never_names_a_file_document_it_names_bytes_only`. Break: in `src/body/writes.rs`, `tree_handed`, `if hashes.values().any(|entry| matches!(entry, TreePath::Document { .. })) {` becomes `if false && hashes.values().any(|entry| matches!(entry, TreePath::Document { .. })) {`.
- **sole-copy data lost**: Capture copies into the vault exactly the bytes the commit's tree names for each path, or refuses. Guard: `tests/code_history/main.rs::gate::a_capture_handing_bytes_the_tree_does_not_name_for_the_path_is_refused`. Break: in `src/body/writes.rs`, `capture`, `if !matches!(tree.get(&file.path), Some(TreePath::Bytes { hash: named, .. }) if *named == hash) {` becomes `if false && !matches!(tree.get(&file.path), Some(TreePath::Bytes { hash: named, .. }) if *named == hash) {`.
