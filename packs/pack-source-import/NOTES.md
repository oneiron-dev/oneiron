# pack-source-import: notes after the first build

Three numbers (by hand as `tools/crate_seconds.sh` measures them, JOBS=4, on the builders' machine shared with other
builders, load 7 to 22; measured three times over the run, the last on the last code commit): check after a one-line
edit 0.54 to 0.59 s (nine runs); tests, build and run, 2.62, 3.01 and 4.45 s; lines of Rust 11,497 (2,322 of them
tests, by `tools/check_budget.py`). Of these the pure modules ported ahead of this build are 7,777 lines (1,083 of
them tests; `PORTED.md` says which old file each stands for); this build added 2,094 lines of code and 1,087 of
tests. 68 tests: 51 in `src/` (38 of the ported modules; 13 of this build: the declaration, six cases of the
adapters, among them one door for every wired format of a history or a transcript, three properties of the adapters,
two cases and a property of the OKF form) and 17 through the Gate in ONE binary (`tests/real_vault/`).

The pack is `import`. A file handed in (`import.upload.put`) or a source another pack fills (the port
`import.source`) is read by one run (`import.run`) into documents of the pack's own kind, once for each id the
source gave an item. `talk` has no names yet, so a history lands as one document for each thread, with its turns kept
(`// NAMES[talk]` in `src/body/adapters.rs`). Nothing lands through `notes`: its put form has no key to land once by,
and an inner act commits by itself.

## The gate (the brief, section 6)
| # | sentence | state | test, or the need |
|---|----------|-------|-------------------|
| 1 | a folder of text files is imported into a private place: each file is one row; a second run lands nothing | PASSED for a folder handed in as a zip archive; for a folder on a disk NOT PASSED: the base host's listing of a folder and bounded readers of its files (the brief's section 5, NEW) | a_folder_of_text_files_is_imported_into_a_private_place_each_file_is_one_row_and_a_second_run_lands_nothing |
| 2 | one file changed, one removed, one made unreadable: one new version, one retraction, the unreadable one alone; the same after a close, a reopen and a tick; nothing twice | PASSED for a rescan by a second archive of the same standing source, and for a source a pack fills by the job; a folder on a disk NOT PASSED, as 1 | one_file_is_changed_one_removed_and_one_made_unreadable_the_rescan_leaves_one_new_version_one_retraction_and_the_unreadable_one_alone_and_after_a_close_a_reopen_and_a_tick_the_same_holds_and_nothing_landed_twice |
| 3 | a history with two speakers and old dates lands as turns that carry the stated speaker and time, while the stamp names the importer | PASSED into the pack's own document (its turns are read back with the source's speaker and time; the stamp is the importer's); as turns of `talk` NOT PASSED: `talk` is not built, and G51 | a_history_with_two_speakers_and_old_dates_lands_as_a_document_whose_turns_carry_the_stated_speaker_and_time_while_the_stamp_names_the_importer |
| 4 | extraction proposes from the batch: one answer accepts all, one receipt names them, a declined claim does not come back | NOT PASSED: G6 (one answer for a named list); `import.review.settle` is not declared; and `claim-extraction`'s sweep does not hear `import.document` yet | none |
| 5 | a source that names its readers: a mapped person reads, an unmapped one is a contact and reads nothing, a member who is neither reads no row | NOT PASSED: G120 (a place with a roster made from a mapping the owner confirmed). What holds today: every row lands at the run's place and a member of another place is given nothing of it (the second reader's test below) | none |
| 6 | `import.audience.apply` by an agent asks the owner of the rows before any row is shown to more people | NOT PASSED: SI-CLASS (a class of the pack's own for Check-in) and G120; the verb is not declared | none |
| 7 | the batch is undone: its rows are archived, what was learnt is withdrawn, nothing is erased; an erase of one landed row removes its `import.item` but keeps the hash, so that it does not land again | the undo, the archive and "nothing is erased" PASSED; "what was learnt is withdrawn" NOT PASSED (no claim is drawn from an import in this build: it waits with sentence 4); the erase is BUILT THE OTHER WAY ROUND and proved: the hash goes with the document and the item's row stays (see "What stays after an erase") | the_batch_is_undone_its_rows_are_archived_and_nothing_is_erased_and_after_an_erase_of_one_landed_row_its_item_does_not_land_again |
| 8 | an archive with a link entry is refused with `import.unsafe_archive` and nothing is written outside the import's own folder | PASSED (the pack writes no file at all: an archive is read in memory, entry by entry, after the check) | an_archive_with_a_link_entry_is_refused_with_import_unsafe_archive_and_nothing_is_written |
| 9 | a task and a send found in an imported history are rows and nothing else: no job is armed and nothing leaves | PASSED | a_task_and_a_send_found_in_an_imported_history_are_rows_and_nothing_else_no_job_is_armed_and_nothing_leaves |

The four every pack owes. Installed and used with no step by hand: every test installs with the core's verb and one
tick. Close, reopen and tick with the same result once: sentence 2's test. A second reader who must not see:
a_reader_with_no_grant_is_refused_a_member_of_another_place_is_given_nothing_of_the_import_and_a_member_of_its_place_reads_it
(no Grant; a member of another place with the powers there, by reads, a run and an undo). An erase with the body
switched off:
an_erase_of_a_landed_document_reaches_its_text_its_title_its_original_bytes_and_the_hash_of_its_words_with_the_body_switched_off_and_its_item_keeps_ids_alone,
by a scan of every stored row and of the large bytes, after asserting where the words and the hash sat.

Other doors proved through the base host: the port filled by a test pack, described at the attach, listed in pages
and read, an item with a known listed hash not read again
(a_source_another_pack_fills_is_described_listed_and_read_through_the_port_and_an_item_whose_listed_hash_is_known_is_not_read_again);
the job (the_rescan_job_follows_a_standing_source_another_pack_fills_with_no_call_by_hand_and_passes_over_a_detached_one);
the dry run (a_dry_run_says_what_a_run_would_land_supersede_and_retract_and_writes_nothing); a person's edit
(a_persons_edit_of_a_landed_document_stands_and_the_sources_change_becomes_a_version_beside_it); a person's own archive
(a_document_its_owner_archived_himself_stays_as_he_left_it_when_its_file_goes_and_comes_back); another member's run
of the same source (a_member_of_the_place_who_runs_the_owners_source_again_supersedes_his_version_and_does_not_double_it);
a transcript and the refusal of a PDF; a discarded upload, a source attached for one run and a detached source. Inside
the port's two tests: only a complete read retracts, an item past the bound in force is left out, a source that cannot
stay attached is refused as standing, and the job's verb called by hand reaches the sources of the call's place alone.

## Old lines (paths in the old repository; `I/` is `crates/oneiron/src/ingest/`, `S/` is `crates/oneiron-server/src/files_intake/`, `N/` is `crates/oneiron/src/note/`)
| piece | old files (lines) | new lines | what is kept, what is not |
|-------|-------------------|-----------|---------------------------|
| the declaration, the kinds, the port (REWRITE) | `I/mod.rs` 148, `I/registry.rs` 772, `I/types.rs` 158, `I/tables.rs` 71, `I/fingerprint.rs` 9, `crates/oneiron-verb-wire/src/ingest/` 214: 1,372 | `src/lib.rs` 175, `declaration.rs` 112, `forms.rs` 409, `body/adapters.rs` 326 | the list of sources typed by hand is one function for each format and what a filler's `describe` answers; fourteen formats are wired (a fifteenth, the PDF, is refused), the old registry's export layouts and the screen capture are not |
| the run of an import as work (REWRITE) | `I/history/hosted.rs` 794, `hosted_verbs.rs` 168, `hook_transcript.rs` 529, `S/worker.rs` 238, `S/mod.rs` 98, `crates/oneiron-server/src/calendar_host/transcript_drain.rs` 74: 1,901 | `body/mod.rs` 339, the job in `body/run.rs` | job rows, a timer and a worker's claims are an upload, a batch and the job `import.rescan`; no cursor to resume from: a run is one act and one batch |
| landing once for each id of the source (PORT) | `I/history/ledger.rs` 372, `land.rs` 690, `land/` 556, `plan.rs` 265: 1,883 | `body/run.rs` 412 | the key, known by the hash, changed supersedes, a dry run, a failure writes nothing; at the ITEM's grain (a thread, a file), not the message's: see "NOT done" |
| the attached folder: supersede and retract (PORT) | `N/folder_source/` 1,448 of the row's 5,648 | `body/run.rs` (the same lines) | new lands, changed supersedes, missing retracts only after a complete read of a standing source, a person's edit stands, a person's own archive stands, the original bytes are kept; the walk of the disk and a note's links are not built |
| the reads | none of its own | `body/read.rs` 121 (about 40 of them the OKF verb) | |
| the OKF file written out (PORT) | `crates/oneiron-store/src/serialize/okf_bundle.rs` 406, `crates/oneiron/src/serialize/okf_bundle.rs` 172: 578 | `src/okf_form.rs` 253 (the form, pure; 53 of them its tests) and `okf_write` in `body/read.rs` | kept: the front matter's keys and order, titles and descriptions and their cuts, links for exported ids, an index for each kind, the root index with what the bundle drops, one zip. Not kept: the readers of the old stored body codecs (old FIX 10097, 10101 guard those; the new rows are typed), the old type byte (the kind's name stands there), and the order of the zip's members (here by path; the old wrote the concepts, then each kind's index, then the root index last) |
| the pure modules | `PORTED.md`, about 7,200 old lines | 6,694 and 1,083 of tests | called by this build: the history decoders (seven), the provider and transcript normalisers, the documents export and its segments, the dropped transcript, a note's front matter, the archive check. Not called yet: `normalized::exports`, `normalized::ag_ui`, `speech_steps`, `note_markdown::wikilinks`, Slack's member map |

One signature of the ported modules changed: `archive_precheck::EntryReader` gained `Text` (no first bytes to check;
the read is bounded all the same), for an entry that is a note or a document.

Rules of old files this build keeps that the brief does not spell: a document its owner archived or deleted himself
stays as he left it (`N/folder_source/reconcile.rs`, `retract_missing_file`); a documents export with a blank page or
a page id twice is refused whole (`I/docs.rs`); the ledger keeps nothing made from erased words (`I/history/ledger.rs`:
its list of erased messages holds ids, "never a hash of their words"); two runs of one source at one moment do not
land an item twice (the old 60 seconds of trying again: here every item's row is written expecting what the act read,
and the second run is refused stale by the core).

Rules of old files this build does NOT keep, each with its reason: the old folder import archived a note whose file
became unreadable until its text came back; the brief's sentence 2 leaves the unreadable one alone, and that is built.
The old history ledger was keyed by the MESSAGE (a message two conversations carry landed once; an older text carried
again was no new revision; an erased message's words did not land again in another copy): here an item is a thread,
so a resumed session's log lands the copied lines again inside its own document. It comes back with `talk`.

## What stays after an erase, and why
- An erase of a document takes its text, its title, its fields, its index entries, its original (the row's large
  bytes) and the row `import.landed` keyed under it (`<id>/landed`), which holds the hash of the landed text and the
  hash a filler listed: the core takes it, with the body switched off too.
- What stays: the item's row (`import.item`: ids of its documents and of their batches, a state), the batch's row
  (counts, who, when), the source's row. Ids, counts, states and moments; no word and nothing made from one. By the item's row
  an erased item does not land again FROM THAT SOURCE, with the same words or with new ones.
- This turns sentence 7's "keeps the hash" round. Memory's rule on ids ("never the content, a part of it, or a hash
  of it": the erase mark would be a fingerprint of the erased content) and the old ledger both keep a hash of erased
  words out; a plain hash in a row of the pack's own table would be the same fingerprint. The price: the same words
  land again only from a NEW source. One line for the lead (L7).
- An upload nobody runs or discards keeps its bytes: `import.upload.discard` (or the Owner's erase of the row)
  removes them. A run takes its upload in the same commit.
- ON TWO MACHINES, a limit of the core this build does not build around and did not test: a row a body deletes
  comes back from the other machine (an erase travels, a plain delete does not yet), and a run takes its upload by a
  delete. An upload that reached a second machine before its run can come back with its bytes at the next exchange;
  it then stands until `import.upload.discard` or the Owner's erase of that row, and the erase of a document made
  from it does not reach it.
- A write answers ids, counts and states: a left-out item is named by its fingerprint and its place in the source's
  order, never by its path. A refusal never quotes the material.

## Ceilings in code (each refuses with `import.over_ceiling` and says which) and bounds that are keys
- One upload: 1 GiB. A path in an archive: 64 folders deep, 1,024 bytes. The files read from one archive, inflated,
  in sum: 4 GiB. The items of one export, and of one filler's list: 1,048,576. The pages of a filler's list in one
  run: 4,096. The rows of one table of Memory's in one OKF bundle: 100,000. An item a filler hands over past `note_bytes` (a document) or `record_bytes` (turns) is left out.
- Keys with the old numbers: `import.parse.bounds` (`note_bytes` 1,048,576: a text file and a page; `record_bytes`
  134,217,728: a record of a history, a JSON file of a Slack export; `hook_log_bytes` 67,108,864; `title_bytes` 256),
  `import.archive.entries_ask` 262,144 (checked before the archive's list of entries is read), `import.rescan.every`
  (every 300,000 ms: the old folder worker's 300 seconds; a trigger value, where the brief names `import.rescan.every_s`).
- An archive is checked by `archive_precheck` before a byte of it is inflated; a link, a device, a pipe or a socket
  makes it unsafe as a whole (the brief; the old check skipped and listed them, which the ported module still does:
  the body refuses on its list). An entry whose path leaves the archive is skipped and counted as left out.

## The order of keys in an export (the lead's ruling: it stands as ported; the two cases)
The workspace reads JSON objects with their keys in sorted order (`serde_json` without `preserve_order`). Two places
differ from the old engine for it: (1) in a ChatGPT export, a tie of sibling order between nodes that have no place in
their parent's `children`, and between several roots, falls to the key's order, not the export's; (2) an id the old
export layouts made by hashing a revision or a message that has no id of its own is a hash of the value with its keys
sorted, so such an id is not the old engine's. Neither is reached by a format this build wires except (1).

## NOT done, each with its reason
- A folder on a disk (sentences 1 and 2 as written), the walk that does not leave the named folder through a link
  (`S/source.rs`, `S/reader.rs`, `S/files.rs`, `S/confined.rs`): the base host hands a body no listing of a folder
  (the brief's NEW). The job therefore rescans the sources a PACK fills; a source a shipped adapter reads is rescanned
  by handing its material in again.
- Landing through `talk` (turns as rows, the stated speaker and time on the stamp's basis: G51) and the message's
  grain of the ledger; a transcript upload that waits for its caller's open session (old FIX 9654): sessions are
  `talk`'s.
- The one review of a batch (`I/bulk_review.rs`, `I/history/review.rs`, `I/admission.rs`), `import.topic`,
  `import.review.settle`: G6, and proposals are `claim-extraction`'s. The withdraw of what was learnt at an undo waits
  with it.
- The source's own readers (`I/history/sharing.rs`, `members.rs`, `speakers.rs`, `I/audience.rs`),
  `import.audience.apply`, the key `import.audience`: G120 and SI-CLASS. The forms carry what a source says
  (`Described::names_its_readers`, `ItemRead::readers`; Slack's sharing is decoded) and nothing applies it.
- The speech steps (`I/meeting_audio/`): they are calls of `model-routing` (a paid call: MW-1) and of
  `speaker-recognition`; the ported arithmetic (`speech_steps`) is not called and `import.speech.pack_ms` is not
  declared.
- A PDF: refused by `import.pdf_not_carried`. The old reader used a patched copy of a PDF crate with a bound on each
  decoded stream; the sentence waits for a PDF leaf with such a bound (the chief's ruling; nothing filed).
- Pictures and their own date (`I/image.rs`), the documents batch with the owner's approval (`I/docs_import.rs`),
  the screen capture's rows (`I/ag_ui/`): not reached in this run.
- `import.okf.write`: what the bundle holds is what the Gate's view gives this pack's body for the caller at the
  call's place. Proved for the pack's own documents and for a claim of the core's own kind about one of them (its
  link to its subject, its citation of the row it was written from); rows of another PACK's kind in Memory's tables
  that the view gives would be in it too, and the body reads nothing past the view (L16 for the lead). A record's
  concept and an edge's link are built and have no door of their own (no pack in this build's tests writes one).
- The old registry's second path, fifteen sources through the export layouts (`normalized::exports`): six of them
  are read here by the history decoders, which keep more (threads, branches, skips). The other nine (an activity
  takeout, a character log, memory directories, a markdown file, a knowledge file, an agent, a session and a memory
  archive) are not wired: the knowledge file and the character log state claims beside their messages, and a claim
  of an import needs the review of its batch; the remaining layouts were not read against the old registry in this
  run, so none is landed in part.
- An adapter written in the vault (through `skills` and `sandbox-runner`): not built in this run.
- A note's links as links: SI-EDGE.
- "Above `import.archive.entries_ask` the import asks and then goes on": a body cannot ask in the middle of its act;
  the run refuses and names the key.
- A run in pages as owed work with a try: a run is one act and one batch, bounded by the upload's ceiling.
- The keys `import.unpack.inside_own_folder`, `import.rows.inert`, `import.tools.land`, `import.documents.deep`: not
  declared, because no code would read them: nothing is unpacked to a folder, nothing found in an import is armed,
  resumed or sent, tool calls are counted by the decoders and not landed, and no claim is drawn here. A build that
  adds one of those paths adds its key.
- The brief's default place ("the importer's own private place"): every verb acts at the call's place; the caller
  runs the import where it should be read.
- Two machines: not tested. The job is for the home machine; an upload's bytes are on the machine that took them.

## What a second reader will ask, answered
- The wall: only this folder and `Cargo.lock` changed.
- A declared class or undo: every write is reversible work. `import.run` names `import.batch.undo`; the undo does not
  bring the upload back (a run takes it; the material is the caller's to hand in again). `import.upload.discard`,
  `import.source.detach`, `import.batch.undo` and the job's verb name no undo. The job asks nobody: its fills run
  inside its own act (proved: a filler's entry that is a write of its own ran with no ask).
- A reader: every row of the pack's own tables is cut to the act's place; a document is given by the view; an item
  names its document only while the reader's view gives it.
- Nothing leaves the vault: no request is declared, every operation of the port has its reach inside.
- The stand-in: the test pack `drive-stand-in` (in `tests/real_vault/source_filler.rs`) fills the port as a
  connector pack would; it is no stand-in of an outside service, and none is reached.

## Names others lean on (the forms are in `src/forms.rs`)
- Verbs: `import.upload.put`, `import.upload.discard`, `import.source.attach`, `import.source.detach`, `import.run`,
  `import.plan`, `import.batch.undo`, `import.read`, `import.okf.write`, `import.archive.check`; the job and its verb
  `import.rescan`.
- `meetings` reads a transcript's turns with `import.read` and `Read::Turns { document }`; `mail` may check a Takeout
  archive with `import.archive.check`; a drive connector fills the port `import.source` (`describe`, `list`, `read`)
  and is named at the attach as `Adapter::Filler(<its pack's name>)`.
- The kind another pack hears: `import.document` (an Entity with a text document; its field `import.form` says
  `turns` or `document`).
