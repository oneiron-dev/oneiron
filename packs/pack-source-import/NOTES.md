# pack-source-import: notes after the run that makes the Corpus (track 2C, version 0.10.0)

## The run that cuts documents into chunks, feeds folders by deltas, routes, searches and binds a repository
It stands in for two programs that ran OUTSIDE the vault and wrote into it page by page (the memory mirror and the
delta ingest). Their tables are now rule sets of this pack (`src/route.rs`); the half only a host can do (reading a
folder) is `hosts/node/src/corpus_watch.rs`, which feeds `import.folder.delta`.
1. A CHUNK IS A ROW, AND ITS ID IS NOT MADE FROM ITS WORDS. The brief asked for chunk entities made by content
   hash. The core refuses that (`memory.id_from_content`: the origin of an erasable entity may not be its content
   nor a hash of it), rightly: such an id says what an erased text was. So a chunk's origin is
   `chunk/ ‖ item ‖ the batch it was born in ‖ its ordinal`, and the content address (`{hash}:{occurrence}`) is its
   `segment`, kept in the version's `LandedRow.chunks`. A new version puts a chunk whose segment stands AGAIN under
   the same origin: the same row, its lineage JOINED with the new document, so an erase of any version that held
   the words takes the chunk. Chunks no version holds any more are archived; undo and a return move them with
   their document. Fields: `import.document`, `import.source`, `import.item`, `import.segment`, `import.order`,
   `import.heading`, `import.tags`, `import.project`, `type`.
2. WHAT IS NOT CUT. Turns, a Lean corpus, and a page whose rule set names its kind in `no_chunk_kinds`. The
   document row is word-indexed as before, so such a page is still found (as a whole document: `chunk: None`).
   Documents landed before 0.10.0 are not cut until their source gives them again with new words (no backfill).
3. A SEARCH HIT IS OF THE VERSION THAT STANDS. `import.search` asks the core's index at the call's place, then
   keeps a chunk only where the item's current version holds it, and a whole document only where it has no chunks.
   The project and tag filters read the DOCUMENT's fields. With no embedder bound the search is by words alone.
4. THE TOMBSTONE. A retracted item keeps its row: `state: Retracted`, `retracted_at`, `gone_hash` (the SHA-256 its
   text had), also where its document was archived by a person before (then nothing moves: `kept`). `Keep` leaves
   the document and its chunks standing and readable; a return or an undo moves nothing for a kept row. An erased
   document gets no tombstone.
5. A DELTA. Incremental: a delta that changes nothing writes nothing (no batch row). An item with no bytes is
   "unchanged since the hash I name": known where the vault holds that hash, else left out (`NotRead`) and the host
   sends it whole. The bytes must hash to the SHA-256 named. Rolling drafts of one family are ONE item; the highest
   number stands; a lower one lands only where the standing one is named gone in the same complete delta, or is
   retracted already. A routing digest is part of the revision of a routed item: a changed tag or rule lands a new
   version though the bytes stand.
6. NO PATH OF A MACHINE. An id of a delta is a path inside its folder: absolute, `..`, `\`, a drive, a control
   character or `~` refuse the WHOLE delta, and the id is never said back. A repository is bound by name.
7. BESIDE THE BRIEF: an attach states its rules with its ADAPTER (`Adapter::Routed { format, route }`, a new
   variant at the end; the source is kept as `Shipped(format)` and the rules as its own), so `Attach` keeps its two
   fields and every caller written for it compiles and reads on; `SourceRow.preset` (which shipped rule set a
   source uses); `RouteSet.front_project` (both
   shipped sets ignore a page's own `project`, as the two programs did); the MEMBER role preset also holds
   `import.search` and `import.repo.list` (reads, cut to the caller's place); `import.okf.write` passes chunk rows
   over (its ceiling still counts them before it does).
   LEFT: `hosts/node/src/corpus_watch.rs` is a library (profiles, scan, plan, tick, unit text): no command of the
   program starts it yet (`program.rs` is not this run's to change).

# pack-source-import: notes after the run that mends the undo of a grow (core wave, run w3)

## Run w3: the two MED lines of the reading of run w2
1. THE GROW IS A FACT OF THE ROW. The undo told "this batch grew the document" from the row's shape (`before` naming
   the row's own document), and an undone retraction makes that shape too: land, retract, a run that brings the same
   words back, retract, undo that retraction; the undo of the run that brought it back then CUT the document to an
   earlier version (with a grow before it) or left it standing while marked undone. `ItemRow::grew` now says it,
   written by the batch that grows; `Earlier::grew` carries it through a retraction, a supersede and their undos, so
   a row given back to a batch that grew is again that batch's grow. Both absent when false (stored rows read as
   before). Test: undoing_a_batch_that_brought_a_grown_document_back_archives_it_and_cuts_nothing (seen red first:
   the undo answered `archived: 0` and cut the document).
2. THE UNDO OF A GROW NEVER OVERWRITES A PERSON'S LATER EDIT. `shrink` cuts a document only when it stands with the
   words it landed with (`as_landed`, the same test `grows` makes, now one helper for both); a document a person
   edited, archived or deleted since is left as he left it, its item stays the batch's, and the answer names it:
   `Undone::kept_edited: Vec<Id>` (at the END of `Undone`, always written: answers are positional). A refusal of the
   put now refuses the undo; nothing is passed over silently. Test:
   undoing_a_grow_leaves_a_document_a_person_edited_since_and_says_so (seen red first: the edit was replaced).
3. THE FOUND-CALL ROWS PAST THE CUT are now pruned on undo of a grow (LEFT by this run, mended after it): `shrink`
   deletes every `import.found_call` row of the document with `turn >= before.turns` (a turn the version it goes back to
   does not hold), in the undo's own commit. The rows of the turns that stay are not touched, and a document a person
   edited since keeps all of its rows. Tests: prune_cut_found_calls_undo_of_grow_deletes_only_found_calls_past_the_cut,
   prune_cut_found_calls_edited_grown_document_keeps_its_found_calls_on_undo.
   LEFT for a next run (the reading's LOW lines, unchanged): the undo of a grow cuts and archives nothing of the grown
   turns (gate sentence 7: a grow batch is CUT, not archived; the cut turns come back by importing the source again);
   `typed_command` in read.rs still judges every owner turn's text and shares its name with the Claude Code decoder's
   parser.

# pack-source-import: notes after the run that keeps a growing history one document (core wave, run w2)

## The run that keeps a growing history one document (TURN-AFTER-SUPERSEDE), and the mends of the reading of R2
Why: a session log that grew landed as a NEW document and the old one was archived; another pack cannot read an
archived document of this kind, so every exchange, quote or ruling that named a turn of the old one read no words after
the next import of a live session.
1. THE GROW. A run that finds an item changed asks first whether its turns only GREW: the document stands as it landed
   (no person edited it), the turns it holds are the first turns of the new read, each the same speaker, time and words
   (`StoredTurn` compared), and there are more. Then the SAME document is put again (`put_entity` under the origin of
   the batch that first landed it: the entity id stays), its original and text are the new turns, the side list is
   restated, and the row `import.landed` gains a version (`versions: Vec<VersionRow { batch, turns }>`, absent when
   empty, so a row written before reads as it was). Version N holds the first `turns` turns of every later one; a
   turn's segment id is the item and its place, so it stays. A turn rewritten or taken out (or a document, or an
   edited one) lands a new document beside the archived one, as before. `Ran::grown` (at the END of `Ran`) counts the
   grown items; they are ALSO counted in `counts.superseded`, so a reader of the earlier form reads the same counts,
   and `superseded - grown` is the rewritten ones: the answer says which.
2. THE UNDO of a batch that grew a document cuts it back to the version before (its first `turns` turns, put again
   under the same id) and gives the item's row back to the batch before. A document landed before versions were kept
   reads as one version (`batch: None`) and grows like the others (its first batch is found among the item's batches
   by the entity id it makes).
3. `Read::Versions { document }` -> `VersionsSeen { document, versions: Vec<VersionSeen { version, batch, turns }> }`.
4. THE PORT'S TURN FORM (the reading's MED): `ItemContent::Turns` holds `SourceTurn { speaker, at_ms, text }` again,
   the form the port had before run R2 (postcard is positional: a field added inside a Vec breaks every filler that
   mirrors the form). A filler that states models uses `ItemContent::TurnsAndModels { turns, models: Vec<(u32, String)> }`,
   the variant at the END. `Turn` (five fields) stays the form of `Read::Turns`.
5. THE READING'S LOW LINES: a run that brings a document back from the archive (after an undo or a retraction, or an
   earlier version) restates the models as a run that finds it standing does (one helper, `run::restated`); pairs pass
   over a slash command typed with arguments (`/model <name>`, a user turn by the decoder); the Codex decoder finds a
   reply's model with one cursor walked with the messages (it was a scan back from the end for each reply); PACK.md
   says an undo leaves the models a run stated. NOT done: the pre-existing line (an item erased here whose file
   CHANGED is counted known, with no word that new words were held back): its test asserts the count by name, and a
   new word of `LeftOutWhy` is a name for the lead first.
Tests (each red-capable; the restore test was seen red with its fix taken out): in the vault,
a_live_session_imported_three_times_keeps_one_document_and_gains_a_version_at_each_import,
a_reference_to_a_turn_of_version_1_reads_the_same_bytes_at_version_3, a_rewritten_history_still_lands_as_a_new_document_and_says_so,
undoing_the_batch_that_grew_a_document_cuts_it_back_to_the_version_before,
a_filler_that_encodes_the_ports_first_turn_form_lands_its_turns_and_one_that_states_models_hands_them_beside (the test
pack encodes the turns with a mirror of the first form, and a second item with the new variant),
the_pairs_take_the_last_reply_pass_over_a_typed_command_and_end_at_another_speaker,
a_history_brought_back_from_the_archive_by_a_run_that_states_its_models_reads_with_them,
the_erase_of_a_grown_document_takes_the_words_of_every_version (body switched off, as the guide's part 6 asks).
Measured on the builders' machine (JOBS=4, load 33 to 39): check after a one-line edit 1.0 s; tests 108 (54 in `src/`,
54 through the Gate in ONE binary), run 3.4 s. This run added 203 lines of code (21 taken out) and 209 of tests (3
taken out). Nothing ported: no old line stands for it.
What stays after an erase: unchanged. The versions are a field of `import.landed` under the document (batch ids and
counts alone, no word); the erase of the one document takes every version's words, its originals (each put bound
its bytes to the same row) and the row with the side list and the versions.

## The run that states a turn's model and reads the owner's exchanges (on the landed pack)
Why: a person's exchanges with the owner are evidence of their voice. Each must say which model wrote it (a silent
switch of the model under a person shortened its replies by a third in the study) and which of the owner's turns
came next (his approval or correction: the signal of a good example).
1. THE MODEL. `HistoryMessage` and `forms::Turn` gain `model: Option<String>`. Who states it: Claude Code, each
   assistant line's `message.model` (a `<synthetic>` line still never lands); Codex, the latest `turn_context` line's
   `payload.model` before the reply (the line is still counted as not landed, as before); ChatGPT, an assistant
   message's `metadata.model_slug`. Who does not: the Claude export (its messages carry a sender and no model), a
   Copilot or Cursor hook transcript (none that these decoders read), Slack, a dropped transcript, and the provider
   wires, whose `model` names the model a REQUEST asks, not the writer of the replies inside it (handing it on would
   be a wrong fact). Unit door: each_history_that_states_the_model_of_a_reply_hands_it_on_with_the_reply_and_a_switch_shows_on_the_turns_after_it.
2. THE SIDE LIST, NOT THE DOCUMENT. A document's original bytes keep the turn's form before the field (speaker, time,
   words: `body::adapters::StoredTurn`), byte for byte, whatever model a turn states (the property
   the_bytes_kept_beside_a_document_of_turns_read_back_as_the_same_turns now proves that). The models are a field of
   the row `import.landed` under the document: `models: Vec<(segment id, model)>`, absent when empty, so a row written
   before reads as it was. It is that row and not `import.item` because the item's row outlives an erase (ids and a
   state alone) and the side list must not. A run that finds an item known and its models changed (a history landed
   before this run, imported again) rewrites only that row: the document keeps its version and bytes.
3. THE SEGMENT ID of a turn: `docs_extraction_id("import", <item>, "turn/<n>")`, the same page as `Read::Document`'s
   ids, so it stays across versions of the item while turn n stays turn n (a growing log).
4. THE PAIRS: `Read::Pairs { document }` gives `Pair { asked, said, next, model }` by segment ids. `asked` is an owner's
   turn (speaker `user`), `said` the LAST `assistant` turn before the owner speaks again (the reply he reacted to),
   `next` his next turn, `None` at the end or when another speaker (a delegating agent, a member) came between;
   `model` is the reply's. A document whose speakers are neither (a meeting) gives none.
Tests (each red-capable, each a promise): in the vault, the_model_reads_back_per_turn_across_a_switch_of_the_model_mid_session,
a_history_landed_without_its_models_reads_with_none_and_a_reimport_that_states_them_keeps_the_documents_version_and_bytes,
the_pairs_of_a_session_with_a_correction_name_the_correction_as_the_next_turn, an_erased_turn_takes_its_side_list_entry;
one unit test above; the bytes property extended. The gate test of sentence 3 compares speaker, time and words.
Measured on the builders' machine (JOBS=4, load 27 to 66): check after a one-line edit 0.8 s; the tests this change
reaches 100 (54 in `src/`, 46 through the Gate in ONE binary), run 3.0 s; lines of Rust 13,265 (3,476 in test files);
this run added 142 lines of code (18 taken out) and 189 of tests (13 taken out). Nothing ported: no old line stands for it.
NOT done: a session id on a turn (the document is the session; the plan's `persona.exchange.session` can name the
document); the model of a Copilot CLI log (its events may state one; the shape was not verified here, so nothing reads
it); an undo of a batch does not take back models it stated (they are facts of the source, not words it landed).

# pack-source-import: notes after the fifth mend run

## The fifth mend run (on the landed pack, after the core's landing 87)
The merge of `rebuild` was a fast-forward (the pack had landed); it turned no test red (53 in `src/`, 41 through
the Gate). Each piece below was seen red first.
1. THE LINEAGE: a landed document is WRITTEN FROM its source's row (`written_from: vec![source_key(source)]`), so
   it is read where that row is read. Not from the file handed in: a run takes that by a plain delete, and a kept
   file is written from its documents (the other way would ring).
2. AN ERASE OF A SOURCE TAKES WHAT IT BROUGHT: the source's kind declares `erased_with` its items (keyed under
   it), its documents and its kept files; a kept file is written from its source (way 1) or from its source and
   its documents (way 2). Door: an_erase_of_a_source_with_the_body_switched_off_takes_every_document_item_and_
   kept_file_it_brought (red before: the document's words outlived the erase). Sentences 1 and 5 keep their
   states (PART; NOT PASSED on G120); their text now says the erase takes what the source brought.
3. SI-EDGE: not used. The design has no edge of a document to its source or to its conversation; its one edge, a
   note's link to another note, is not built in this run (see NOT done).
4. THE SLACK CUT keeps every shared entry a left-out conversation was read from (`users.json`, a list naming a
   left-out conversation), so the kept file decodes again (pure test a_kept_slack_export_is_cut_to_what_no_given_
   conversation_alone_was_read_from_and_decodes_again, red before: `users.json` and `channels.json` left the cut).
   PACK.md and the `Ran::upload_kept` doc say a Slack export is cut too.
5. SI-ENTITY-FROM-OWN-ROW is marked answered; SI-EDGE is marked landed and not yet used.
Measured on the builders' machine (JOBS=4, load 15 to 33): check after a one-line edit 5.8 s under load, 0.6 s
again; the tests this change reaches 95 (53 in `src/`, 42 through the Gate in ONE binary), run 2.0 s; lines of Rust
12,965 (3,299 of them in test files); this run added 53 lines of code (29 taken out) and 39 of tests (10 taken out).

## The fourth mend run (one piece: the Slack export's way (1))
The heavy line on `run.rs` (a kept file taken by the erase of any landed document) for the Slack export: the
decoder now returns the entries each conversation was read from and marks the woven day files, and a kept Slack
export is cut by entry (way 1) where no entry a given conversation was read from is woven; else it stays whole on
way (2) (see "Which way each format keeps a file" below). The reading's door with a LANDED channel ran red at its
premise (landed 0, left out 2: both conversations `ReadersNotKept`) and waits on G120. Measured on the builders'
machine (JOBS=4, load 29 to 41): check after a one-line edit 1.05 s, 1.15 s; the tests this change reaches 94 (53 in
`src/`, 41 through the Gate in ONE binary), run 3.2 s; lines of Rust 12,912 (3,270 of them in test files); this run
added 56 lines of code (7 taken out) and 75 of tests (2 taken out). No ported rule changed: the decoder's refusals
and bounds are as they were; it only records what it read.


## The third mend run (after the reading of the second: 1 heavy line, 2 light ones)
Measured on the builders' machine (JOBS=4, load 19 to 27): check after a one-line edit 1.29 s, 0.99 s; the tests
this change reaches 92 (52 in `src/`, 40 through the Gate in ONE binary), build 0.3 s warm and run 1.9 s; lines of
Rust 12,790 (3,197 of them in test files); this run added 66 lines of code (10 taken out) and 123 of tests (32
taken out). The merge of the core's landings 81 and 82 turned no test red.
- WHICH WAY EACH FORMAT KEEPS A FILE. Way (1), a format whose entries stand apart: the text-folder zip and the
  Slack export. A run that keeps one REPLACES it with a zip of the entries no given item was read from, copied as
  stored (`adapters::left_out_archive`; nothing is inflated): no landed document's words are in it, its row is
  written from no document (from its source alone), and an erase of a landed document reaches none of it
  (`Ran::upload_erased_with` is 0).
  An item erased here is not in it either, so such a file is kept, not refused. The upload row is deleted and put
  again in the same batch: a put again of a row keeps the large bytes it used. A text folder's item is the entry of
  its own name. A Slack conversation is read from several entries: the decoder returns them (`SlackWorkspace::
  read_from`, carried as `Gathered::read_from`): `users.json` (the names its words and members stand under), the
  list that names it (`channels.json`, `groups.json`, `mpims.json` or `dms.json`) and each day file that gave it a
  kept message. Since the fifth mend run an entry leaves the cut only when GIVEN conversations alone were read from
  it: `users.json` and a list that also names a left-out conversation STAY, so the kept file decodes again and
  gives every left-out conversation (the second reader's line: the cut dropped `users.json`, and the kept export
  no longer read). A day file of a given conversation and a list naming only given ones leave. What stays of a
  shared list is whole: a member's name a landed document also shows stays in it, as the left-out conversation's
  own, and the erase of that document does not reach it. A day file that gave a given conversation
  a kept message AND holds a message the decoder counted and did not keep (a join line, an attachment, a line that
  does not read) is woven (`SlackWorkspace::woven`): then the WHOLE file stays on way (2), since one kept row
  cannot hold that day's unlanded bytes apart from its landed ones (a second kept part would be a second upload
  row that the discard and the run's answer do not name: a form change, not made). Way (2), every other format:
  the kept file is written from every document landed from it, with the declared loss, `lose_unlanded` and
  `import.upload_cannot_be_kept` as before. The session logs, the conversation exports, the transcripts and the
  documents export are one file each, woven. IN THIS BUILD NO SLACK CONVERSATION LANDS: each names its readers and
  is left out `ReadersNotKept` until a door keeps them (G120), so a kept Slack export is written from no document
  and every entry stays whole; the cut above starts to drop entries when a conversation lands.
- THE OWNER'S EXCEPTION IS A CALL THE OWNER MADE: `theirs()` lets an Owner through only when no body called the
  verb (`!core.called_by_a_body()`); another pack's body calling `import.run` inside an Owner's act is refused
  `import.not_the_importers` for a person's source. The same fault stood in the pack's own-job exception (a filler
  calling back inside the job's act passes `is_own_act_of`): run and rescan now use `Act::own_job`, which asks the
  same. An importer's own call through another pack's body still reaches the importer's own things alone.
- THE CORE'S IMPORT ADMISSION (`<pack>.import.settles`, landing 58 item 4, needs CAL-N1 and MEET-N1) DOES NOT
  APPLY TO THIS PACK TODAY: it lets a connected account's imported CLAIMS land settled, and this pack lands
  documents and draws no claim (sentence 4 waits on extraction). Its documents have no settled or proposed state
  to admit, so nothing is declared. When sentence 4 is built, the admission is declared per source row and an
  undo still withdraws what was learnt, settled or not (sentence 7, G6).
- SI-ENTITY-FROM-OWN-ROW is answered (landing 87): a landed document is written from its source's row (the fifth
  mend run, below).
- Checked and left as written: one item's refused put still refuses the whole run (no refusal of one item's put
  could be produced through the base host).

The second mend run, measured on the builders' machine (JOBS=4, load 7 to 12): check after a one-line edit 0.89 s,
0.46 s, 0.47 s; the tests this change reaches 90 (52 in `src/`, 38 through the Gate in ONE binary), build 0.2 s
warm and run 2.2 s; lines of Rust 12,624 (2,878 of them in test files); this run added 106 lines of code (20 taken
out) and 188 of tests (45 taken out). The paragraph below is the first mend run's.

After it, one more door (no code changed): a kept file that a second source runs is written from the documents of
BOTH runs, so the erase of a document of the first run still takes it (a put again of a plain row replaces the
sources it had; the test went red with the earlier documents left out of the put). 91 tests (52 in `src/`, 39
through the Gate), run 2.0 s; the first build after the core's landings 98 s, once.

## The second mend run (after the reading of the first: 2 heavy lines and 4 middle ones)
- A KEPT FILE AND THE ERASE (the first rule: an erase leaves nothing). A file a run keeps is a plain row
  `import.upload` with the whole archive as large bytes, the words of the landed entries too. Its row is now put
  again WRITTEN FROM every document landed from it, in the run's batch (`put_table_row_in_batch`; the ids are kept
  on the row, `written_from`, and a later run of the same kept file names the earlier ones again with its own, as
  a put again replaces the sources a row had). The erase of ANY of those documents takes the file and its bytes in
  that commit, with the body switched off. The bytes of the file that never landed go with it: a loss with no
  copy, which the run's answer says before it happens (`Ran::upload_erased_with`, the count of those documents).
  EVERY format takes this way today. The better way for an archive that can be cut by entry (a folder of text
  files, a Slack export: keep a second archive of the left-out entries alone, so that no landed word is kept
  twice and the left-out entries outlive an erase) is NOT built: the ported archive check hands out no raw copy
  of an entry, and the minutes went to the doors. A format of one file (a history, a transcript, a documents
  export) cannot be cut and stays on this way.
- A RUN NEVER DELETES UNSEEN THE LAST COPY OF BYTES IT DID NOT LAND. The file is kept while an item was left out,
  the read was not complete, OR the decoder counted bytes it did not land (`Ran::not_landed`: a tool call's
  arguments, a result, thinking, a system part, an attachment). Where such a file cannot be kept (it also holds
  an item whose document an erase took here, or a document the core does not take as the file's source: one its
  owner archived) the run is refused `import.upload_cannot_be_kept` and writes nothing; it goes only on its
  caller's word `Run::lose_unlanded`, and the answer then says `upload_lost`. `import.run` declares the loss
  "data with no copy" (the brief's row). What that costs a plain run with nothing dropped: nothing was seen to
  change for an Owner's or a Member's run in the tests (the declared loss alone opened no ask on reversible work).
- WHO RUNS A SOURCE: the person who attached it, or an Owner (`import.not_the_importers` for anyone else, before
  anything is read or archived). The pack's own job runs every standing source another pack fills. The job's verb
  called by hand counts another importer's source as refused.
- A FILLER IS NOT TRUSTED ON ITS SILENCE: what a filler says at the attach (`Described::names_its_readers`) is
  kept on the source's row, and an item such a source hands with NO reader is left out
  (`LeftOutWhy::ReadersNotKept`) as an item with readers is. An item of the port names neither the place nor the
  rows it was built from: the need SI-PORT-PROVENANCE; nothing is built round it.
- `import.tools.land` (Bool, default on, normal): a tool call found in a history lands as a row
  (`import.found_call`) while it is on. Off, the call is counted in the run's answer and no row of it is written.
- ERASING A SOURCE ERASES WHAT IT BROUGHT (since the fifth mend run). A landed document is WRITTEN FROM its
  source's row (`import.source`, a row of the pack's own table at the same place): it is read where that row is
  read, and the source's erase takes it with its landed hash and its found calls (`erased_with`). The source's
  kind declares `erased_with` its items (keyed under it), its documents and its kept files; a kept file is written
  from its source as well (way (1)) or from its source and its documents (way (2)). Never from the file handed in:
  a run takes that by a plain delete, and a kept file is written from its documents (the other way would ring).
  A batch row (ids and counts, no word) is not taken.
- Checked and left as they are: every other put again of a row of the pack's (`import.landed`, `import.item`,
  `import.batch`, `import.source`) names no source and never did; the body makes no call that may be held.

Three numbers (by hand, JOBS=4, on the builders' machine shared with other builders; measured four times in the
mend run, three checks each time, the last on the last code commit): check after a one-line edit 0.48 to 0.58 s at
load 7 to 19 and 0.81 to 1.13 s at load 83 (the first check after a longer pause 1.1 to 1.7 s); tests, build and
run, 3.1 to 3.9 s at load 7 to 19 (run again 1.6 to 2.7 s) and 10.6 s at load 83 (run again 8.0 s); the first build
of the two packs the tests name as dev-dependencies (the mail pack, the task pack) 35 s, once; lines of Rust 12,395
(2,735 of them in test files). Of these the pure modules ported ahead of the first build are about 7,800 lines
(`PORTED.md` says which old file each stands for); the first build added 2,094 lines of code and 1,087 of tests;
the mend run added 393 lines of code (113 taken out) and 675 of tests (57 taken out). 86 tests: 52 in `src/` and 34
through the Gate in ONE binary (`tests/real_vault/`).

## The first mend run (after a second reader's 43 lines)
What changed, by the rule each mend carries:
- WHERE IT LANDS: a run's place is the place its SOURCE stands at, not the place of the call; an upload is taken
  only when it stands at that same place. A file handed in at a narrower place never becomes a row of a wider one.
- WHOSE IT IS: a Member holds `import.run` and `import.read` (the brief's presets; no other role has a preset). A
  detach, a discard, an undo and the taking of an upload are the row's own importer's or an Owner's
  (`import.not_the_importers` for anyone else, a holder of the verb included).
- THE SOURCE'S READERS: a conversation's own sharing and the `readers` a filler hands with an item are carried to
  the run; no door keeps them yet (the brief's G120), so such an item is left out (`LeftOutWhy::ReadersNotKept`),
  never landed for everyone at the place. A whole Slack export is therefore left out today, conversation by
  conversation, each with that reason.
- THE FILE HANDED IN: a run takes its upload only when everything in it landed and the read was complete; else it
  stays (`Ran::upload_kept`). The discard is declared a delete of items, one way, data with no copy. The kind
  `import.upload` stays on one machine.
- UNDO: an item's row keeps the chain of what its batches put away (`older`), so batches undone in order walk back
  one version at a time; a retraction remembers the batch that had landed the row; an undo leaves an item alone
  whose version an erase took (its fence) and brings back no version an erase took.
  The row says whether its batch grew the document (`grew`): only then does the undo cut it, and never a document
  a person changed since (`Undone::kept_edited`).
- A SOURCE THAT RETURNS to earlier words: the still-stored version comes back from the archive, no new document.
- KNOWN means everything the source gave is the same: the title and the original bytes with the text
  (`import.landed` keeps that digest beside the text's hash, which stays the baseline of a person's edit).
- A segment's id is made from the ITEM, not from the version's document.
- A batch's items are the items it wrote, whatever a later batch did (`ItemState::Superseded` in a read).
- Of two entries under one id the first given stands; a read answered under another id is left out as unreadable.
- A Slack list that does not read refuses the export; a day's file that does not read leaves the read incomplete
  (nothing is retracted) and is counted. What a history's decoder counts and does not land is in the run's answer
  (`Ran::not_landed`), and each tool call found in a history (a send, a run of a command) is one inert row under
  its document (`import.found_call`: the turn, the tool's name as the source states it, no argument; read with
  `Read::Found`). It goes with the document's erase; nothing hears it and no job is armed for it. The arguments
  and results of tool calls are still not landed (`CHOICE[tools-not-landed]`), whatever `import.tools.land` says.
- A link whose NAME leaves the archive is a link: the archive is unsafe.
- Every request of the port names the attached source (`source` at the end of the three request forms).
- A FILLER'S `read` IS A READ ENTRY. The Gate keeps a write's answer: a filler whose `read` is a write leaves the
  item's words in the Gate's own row of that call, where an erase of the document does not reach them (seen in a
  probe: the words stayed in `gate.call`). The test filler now fills the port with reads alone, and the erase of
  a document a filler brought is proved by a scan of every stored row. The pack cannot see how a filler declared
  its entry: this is a line of the port's contract (the names say it).

The pack is `import`. A file handed in (`import.upload.put`) or a source another pack fills (the port
`import.source`) is read by one run (`import.run`) into documents of the pack's own kind, once for each id the
source gave an item. `talk` has no names yet, so a history lands as one document for each thread, with its turns kept
(`// NAMES[talk]` in `src/body/adapters.rs`). Nothing lands through `notes`: its put form has no key to land once by,
and an inner act commits by itself.

## The gate (the brief, section 6)
| # | sentence | state | test, or the need |
|---|----------|-------|-------------------|
| 1 | a folder of text files is imported into a private place: each file is one row; a second run lands nothing | PART. Proved for a folder handed in as a zip archive: each file one row, a second run nothing, and as far as a PLACE makes it private (imported at the importer's own desk, a second member at another desk of the same study is given nothing; every stored row holding a word of it stands at that desk). Since the fifth mend run each document is written from its source's row, and an erase of the SOURCE takes every document, item and kept file it brought (an_erase_of_a_source_with_the_body_switched_off_takes_every_document_item_and_kept_file_it_brought). NOT proved: private to the importer among two members of ONE place (need SI-OWN-ROWS), and a folder on a disk (the brief's section 5, NEW). | a_folder_of_text_files_is_imported_into_a_private_place_each_file_is_one_row_and_a_second_run_lands_nothing, an_erase_of_a_source_with_the_body_switched_off_takes_every_document_item_and_kept_file_it_brought |
| 2 | one file changed, one removed, one made unreadable: one new version, one retraction, the unreadable one alone; the same after a close, a reopen and a tick; nothing twice | PART. Proved for a rescan by a second archive of the same standing source, at the store (the removed file's document: a read refused, its archive mark stored, its row still stored), before and after the close, the reopen and the ticks. The job's own rescan is proved for a source a test pack fills: one changed, one removed, one the filler can no longer read (left alone), the same after a close, a reopen and a firing (the_rescan_job_leaves_one_new_version_one_retraction_and_the_item_its_filler_can_no_longer_read_alone). NOT proved: a folder on a disk (the brief's NEW) | one_file_is_changed_one_removed_and_one_made_unreadable_the_rescan_leaves_one_new_version_one_retraction_and_the_unreadable_one_alone_and_after_a_close_a_reopen_and_a_tick_the_same_holds_and_nothing_landed_twice |
| 3 | a history with two speakers and old dates lands as turns that carry the stated speaker and time, while the stamp names the importer | PART. Proved into the pack's own document: its turns are read back with the source's speaker and time, the stamp names the importer and its moment is the moment of the run's receipt. NOT proved as turns of `talk` (rows with a stated speaker and time): `talk` is not built, and G51 | a_history_with_two_speakers_and_old_dates_lands_as_a_document_whose_turns_carry_the_stated_speaker_and_time_while_the_stamp_names_the_importer |
| 4 | extraction proposes from the batch: one answer accepts all, one receipt names them, a declined claim does not come back | NOT PASSED: G6 (one answer for a named list); `import.review.settle` is not declared; and `claim-extraction`'s sweep does not hear `import.document` yet | none |
| 5 | a source that names its readers: a mapped person reads, an unmapped one is a contact and reads nothing, a member who is neither reads no row | NOT PASSED: G120 (a place with a roster made from a mapping the owner confirmed). What holds today: an item whose source names its readers is left out with its reason and is never landed for everyone (an_item_whose_source_names_its_readers_is_left_out_with_its_reason_and_is_never_landed_for_everyone_at_the_place) Since the second mend run a filler that says it names its readers and hands an item with none has that item left out too (an_item_with_no_readers_from_a_filler_that_says_it_names_its_readers_is_left_out_and_none_lands_for_the_place); an erase of the source takes every document, item and kept file it brought (an_erase_of_a_source_with_the_body_switched_off_takes_every_document_item_and_kept_file_it_brought), and an item of the port names no place and no rows it came from (SI-PORT-PROVENANCE). | none |
| 6 | `import.audience.apply` by an agent asks the owner of the rows before any row is shown to more people | NOT PASSED: SI-CLASS (a class of the pack's own for Check-in) and G120; the verb is not declared | none |
| 7 | the batch is undone: its rows are archived, what was learnt is withdrawn, nothing is erased; an erase of one landed row removes its `import.item` but keeps the hash, so that it does not land again | PART. The undo, the archive and "nothing is erased" proved, over several batches too (an undo after an erase keeps the fence; batches undone in order walk back; an undone retraction: `tests/real_vault/history.rs`); "what was learnt is withdrawn" NOT PASSED (no claim is drawn from an import in this build: it waits with sentence 4); the erase is BUILT THE OTHER WAY ROUND and proved: the hash goes with the document and the item's row stays (see "What stays after an erase") The erase now also takes a kept file written from the erased document (way 2, a history: a_history_whose_tool_calls_did_not_land_keeps_its_file_and_an_erase_of_its_document_takes_the_file_and_every_byte_of_it); a folder's kept file is cut to its left-out entries and outlives the erase (a_kept_folder_holds_its_left_out_entries_alone_and_an_erase_of_a_landed_document_with_the_body_switched_off_leaves_every_byte_of_them). A Slack export is cut the same way by the entries each conversation was read from (a_kept_slack_export_is_cut_to_what_no_given_conversation_alone_was_read_from_and_decodes_again); through the base host none of its conversations lands yet (G120), and its kept file outlives an erase at its place (a_kept_slack_export_whose_conversations_name_their_readers_is_written_from_no_document_and_an_erase_at_its_place_leaves_every_byte_of_it). | the_batch_is_undone_its_rows_are_archived_and_nothing_is_erased_and_after_an_erase_of_one_landed_row_its_item_does_not_land_again |
| 8 | an archive with a link entry is refused with `import.unsafe_archive` and nothing is written outside the import's own folder | PASSED, for an enclosed link and for a link whose name leaves the archive (the pack writes no file at all: an archive is read in memory, entry by entry, after the check) | an_archive_with_a_link_entry_is_refused_with_import_unsafe_archive_and_nothing_is_written |
| 9 | a task and a send found in an imported history are rows and nothing else: no job is armed and nothing leaves | PASSED. The task is words of a turn in the document's row; the send (a tool call) is ONE inert row of the import's own (`import.found_call`: the turn and the tool's name, no argument), counted in the run's answer, gone with its document's erase. With the task pack and the mail pack installed beside the import: no task is made, no job of the task pack is armed, no act of the mail pack but its own fetch follows, and no row of a kind of theirs holds a word of the history. The pack declares no work, no request, nothing it hears and no operation that leaves. Limit: no mail service stands behind the mail pack in that test; a send would show as an act of the mail pack, and none follows THE SENTENCE'S WORDS MEAN THE DEFAULT, `import.tools.land` OFF: the send is counted and is no row at all, no job is armed and nothing leaves (with_import_tools_land_off_a_send_found_in_an_imported_history_is_counted_and_is_no_row_no_job_is_armed_and_nothing_leaves). With the key ON the send is one inert row: the two tests named here set it on. | a_task_and_a_send_found_in_an_imported_history_are_rows_and_nothing_else_no_job_is_armed_and_nothing_leaves; with_a_task_pack_and_a_mail_pack_installed_a_task_and_a_send_found_in_a_history_make_no_task_arm_no_job_and_send_nothing |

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
source
(a_second_member_who_holds_the_run_and_the_handing_in_cannot_run_another_importers_standing_source_and_nothing_is_archived:
refused, and a source the member attached lands under the member's stamp);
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
  land again only from a NEW source (line L7 of the first run's notes). The core does not force this shape: the
  first rule does. A row that stays after an erase holds no word and nothing made from one, and the hash of the
  erased text is made from it; the item's row (keyed by a fingerprint of the source and the source's own id, never
  of the content) is the fence instead, and it also keeps the item out when the source gives it with NEW words,
  which a kept hash would not.
- An upload nobody runs or discards keeps its bytes: `import.upload.discard` (declared: a delete of items, one
  way, data with no copy) or the Owner's erase of the row removes them. A run takes its upload in the same commit
  only when everything in it landed. A folder's kept file is cut to its left-out entries (way 1): an erase of a
  landed document leaves it, and no word of that document is in it (proved with the body switched off). Any other
  file a run KEEPS is written from every document landed from it: the erase of any of them takes the file and
  every byte of it (proved with the body switched off for a history, by a search of every stored row and of the
  large bytes). A file handed in AGAIN after an erase holds the erased words until its run or its discard: a run
  cuts it (way 1) or never keeps it (way 2).
- An erase of a SOURCE's row takes what it brought (since the fifth mend run): every document landed from it
  (written from it) with its landed row and its found calls, every item row (keyed under it) and every file a run
  kept from it (written from it). The batch rows stay: ids, counts and moments. Proved with the body switched off
  (an_erase_of_a_source_with_the_body_switched_off_takes_every_document_item_and_kept_file_it_brought).
- ON TWO MACHINES: the kind `import.upload` stays on the machine the file was handed to (a run's taking of it and
  a discard are plain deletes, which do not travel), so no other machine holds its bytes or gives them back after
  an erase of the document it became. Proved on two machines
  (a_file_handed_in_stays_on_the_machine_it_was_handed_to_and_after_an_erase_of_the_document_it_became_no_machine_gives_it_back).
  The price: a run of an upload is made on the machine the file was handed to.
- A found call's row (`import.found_call`, keyed `<document id>/call/<n>`) holds a tool's name, which is the
  source's word: the document's kind names it in `erased_with`, and the erase takes it (proved in sentence 9's
  test by a scan of every stored row).
- The row under a document (`import.landed`) now also holds the digest of everything the source gave (title, text,
  original); it goes with the document's erase as before. The item's row keeps the chain of its earlier versions:
  ids of documents and batches alone.
- A write answers ids, counts and states: a left-out item is named by its fingerprint and its place in the source's
  order, never by its path. A refusal never quotes the material.

## Ceilings in code (each refuses with `import.over_ceiling` and says which) and bounds that are keys
- One upload: 1 GiB. A path in an archive: 64 folders deep, 1,024 bytes. The files read from one archive, inflated,
  in sum: 4 GiB. The items of one export, and of one filler's list: 1,048,576. The pages of a filler's list in one
  run: 4,096. The rows of one table of Memory's in one OKF bundle: 100,000. An item a filler hands over past a `note_bytes` (a document) or `record_bytes` (turns)
  that is set is left out.
- Keys that hold no number until the Owner sets one: `import.parse.bounds` (`note_bytes`: a text file and a page;
  `record_bytes`: a record of a history, a JSON file of a Slack export; `hook_log_bytes`; `title_bytes`) and
  `import.archive.entries_ask` (checked before the archive's list of entries is read; the count is always held to
  what the archive's own bytes can hold). The old numbers (1,048,576, 134,217,728, 67,108,864, 256) bind only while
  the row of `import.parse.bounds` cannot be read. The 4 GiB an archive inflates to in sum hold inside one entry too.
- `import.rescan.every` keeps the old number (every 300,000 ms: the old folder worker's 300 seconds; a trigger value,
  where the brief names `import.rescan.every_s`).
- An archive is checked by `archive_precheck` before a byte of it is inflated; a link, a device, a pipe or a socket
  makes it unsafe as a whole (the brief; the old check skipped and listed them, which the ported module still does:
  the body refuses on its list). An entry whose path leaves the archive is skipped and counted as left out.

## The order of keys in an export (ruled: it stands as ported; the two cases)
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
  `import.audience.apply`, the key `import.audience`: G120 and SI-CLASS. What a source says of an ITEM's readers
  (`ItemRead::readers`, Slack's sharing) now decides: such an item is left out. `Described::names_its_readers` is
  what `describe` tells the person who attaches; no decision reads it (the item's own `readers` do; since the second mend run the source's row keeps it and an item with no reader
  from such a source is left out). A dry run of
  a filler's source does not read items, so it counts such an item as one that would land.
- Private to the importer among members of one place: SI-OWN-ROWS.
- One refused item must not hold up its siblings (old `N/folder_source/reconcile.rs`). On the READ side this
  holds now: a filler's own refusal of one item's read leaves that item out as unreadable and the others land. On
  the WRITE side a put that Memory refuses for a reason other than an erased or hidden key still refuses the whole
  run: no refusal of ONE item's put could be produced through the base host to prove a mend (Memory took an
  untitled document), so that side was not changed. Not reached in the second mend run either, for the same reason.
- A kept Slack export with a WOVEN day (a given conversation's day file that also holds a message counted and
  not kept) stays whole on way (2): a second kept part for the woven days was not built (see the ways above). The
  door with a LANDED channel whose erase leaves a left-out direct message waits on G120 (no Slack conversation
  lands yet); the cut it needs is proved on the adapters' values.
- A kept file and a document its owner archived himself: the core takes no row the act is not shown as a source,
  so such a file cannot be kept under the first rule; its run is refused unless the caller gives up the bytes.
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
  that the view gives would be in it too, and the body reads nothing past the view (line L16 of the first run's notes). A record's
  concept and an edge's link are built and have no door of their own (no pack in this build's tests writes one).
- The old registry's second path, fifteen sources through the export layouts (`normalized::exports`): six of them
  are read here by the history decoders, which keep more (threads, branches, skips). The other nine (an activity
  takeout, a character log, memory directories, a markdown file, a knowledge file, an agent, a session and a memory
  archive) are not wired: the knowledge file and the character log state claims beside their messages, and a claim
  of an import needs the review of its batch; the remaining layouts were not read against the old registry in this
  run, so none is landed in part.
- An adapter written in the vault (through `skills` and `sandbox-runner`): not built in this run.
- A note's links as links: the core's move landed (87, SI-EDGE) and is NOT USED in this build (the fifth mend run
  had no time for it). The brief's design has no edge of a document to its source (a source is a plain row, no
  entity, and the lineage already ties them) or to its conversation (a conversation is one document); its one
  edge is a note's `[[link]]` to another note of the same folder (old `S/present_links.rs`).
- "Above `import.archive.entries_ask` the import asks and then goes on": a body cannot ask in the middle of its act;
  the run refuses and names the key.
- A run in pages as owed work with a try: a run is one act and one batch, bounded by the upload's ceiling.
- The keys `import.unpack.inside_own_folder`, `import.rows.inert`, `import.documents.deep`: not declared, because
  no code would read them: nothing is unpacked to a folder, nothing found in an import is armed, resumed or sent,
  and no claim is drawn here. (`import.tools.land` is declared since the second mend run.) A build that
  adds one of those paths adds its key.
- The brief's default place ("the importer's own private place"): the Gate names no private place of a person; a
  run lands where its source stands, and the caller attaches the source where the import should be read.
- Two machines: the upload's side is proved (above). The job is for the home machine.

## What a second reader will ask, answered
- The wall: only this folder and `Cargo.lock` changed.
- A declared class or undo: every write but one is reversible work. `import.upload.discard` is a delete of items,
  one way, with the loss "data with no copy" (a member's discard asks first). `import.run` names
  `import.batch.undo`; the undo does not bring the upload back. `import.source.detach`, `import.batch.undo` and the
  job's verb name no undo. The job asks nobody: its fills run
  inside its own act (the test filler's entries are reads; a filler's entry that is a write is no longer tried).
- A reader: every row of the pack's own tables is cut to the act's place; a document is given by the view; an item
  names its document only while the reader's view gives it. A source, an upload and a batch are also checked for
  WHOSE they are before a detach, a discard, an undo or the taking of an upload.
- Nothing leaves the vault: no request is declared, every operation of the port has its reach inside.
- The stand-in: the test pack `drive-stand-in` (in `tests/real_vault/source_filler.rs`) fills the port as a
  connector pack would; it is no stand-in of an outside service, and none is reached.

## Names others lean on (the forms are in `src/forms.rs`)
- Changed in the run that keeps a growing history one document (each at the END of its form): `ItemContent::Turns`
  holds `SourceTurn { speaker, at_ms, text }` (the port's form before R2); `ItemContent` gains
  `TurnsAndModels { turns, models: Vec<(u32, String)> }`; `Read` gains `Versions { document }` and `ReadAnswer` gains
  `Versions(VersionsSeen)`; new forms `VersionsSeen { document, versions }` and `VersionSeen { version, batch: Option<Id>, turns }`;
  `Ran` gains `grown: u32`. No new kind, verb, Setting or port.
- Changed in the run that states a turn's model (each at the END of its form): `Turn` gains `model: Option<String>`
  and `segment: String`; `Read` gains `Pairs { document }` and `ReadAnswer` gains `Pairs(PairsSeen)`; new forms
  `PairsSeen { document, pairs }` and `Pair { asked, said, next, model }`. No new kind, verb, Setting or port.
- Verbs: `import.upload.put`, `import.upload.discard`, `import.source.attach`, `import.source.detach`, `import.run`,
  `import.plan`, `import.batch.undo`, `import.read`, `import.okf.write`, `import.archive.check`; the job and its verb
  `import.rescan`.
- `meetings` reads a transcript's turns with `import.read` and `Read::Turns { document }`; `mail` may check a Takeout
  archive with `import.archive.check`; a drive connector fills the port `import.source` (`describe`, `list`, `read`)
  and is named at the attach as `Adapter::Filler(<its pack's name>)`.
- The kind another pack hears: `import.document` (an Entity with a text document; its field `import.form` says
  `turns` or `document`, its field `import.item` is the fingerprint of the item it is a version of).
- Changed in the mend run (each at the END of its form): `Read` gains `Found { document }` and `ReadAnswer`
  gains `Found(Vec<FoundCall>)`; a new kind `import.found_call`; `Ran` gains `upload_kept` and `not_landed`;
  `LeftOutWhy` gains `ReadersNotKept`; `ItemState` gains `Superseded`; the port's requests `DescribeAsked`,
  `ListAsked` and `ReadAsked` gain `source`; a new refusal `import.not_the_importers`; the role presets are a
  Member's `import.run` and `import.read` alone; `import.upload.discard` is a delete of items.
- Changed in the second mend run (each at the END of its form): `Run` gains `lose_unlanded: bool`; `Ran` gains
  `upload_erased_with: u32` and `upload_lost: bool`; a new refusal `import.upload_cannot_be_kept`; a new Setting
  `import.tools.land` (Bool, normal; its default was off then and is on now); `import.run` declares the loss "data with no copy"; a source is
  run by its importer or an Owner (`import.not_the_importers`); an item with no reader from a filler that says it
  names its readers is left out.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: an item whose source names its readers, or with no reader from a source that says it names its readers, is left out and never landed for everyone at the place. Guard: `tests/real_vault/main.rs::uploads::a_kept_slack_export_whose_conversations_name_their_readers_is_written_from_no_document_and_an_erase_at_its_place_leaves_every_byte_of_it`. Break: in `src/body/run.rs`, `keep_readers`, `.partition(|given| !named.contains(&given.own_id));` becomes `.partition(|given| true);`.
- **sole-copy data lost**: An erased document does not land again from its source, with the same words or with new ones. Guard: `tests/real_vault/main.rs::history::an_erased_document_does_not_land_again_from_its_source_with_the_same_words_or_new_ones`. Break: in `src/body/run.rs`, `run_at`, `Some((_, None)) => {` becomes `Some((_, None)) if false => {`.
- **sole-copy data lost**: An upload with unlanded bytes that cannot be kept is refused unless the caller declares lose_unlanded. Guard: `tests/real_vault/main.rs::uploads::a_run_with_unlanded_bytes_that_cannot_be_kept_is_refused_unless_the_caller_declares_the_loss`. Break: in `src/body/run.rs`, `run_at`, `if holds_unlanded && !args.lose_unlanded {` becomes `if false && holds_unlanded && !args.lose_unlanded {`.
- **secret leaves**: A folder delta that names a path of the machine is refused whole, and no row keeps a file's path. Guard: `tests/real_vault/main.rs::corpus::a_delta_that_names_a_path_of_the_machine_is_refused_whole_and_no_row_holds_a_files_path`. Break: in `src/body/delta.rs`, `folder_delta`, `if let Some(why) = route::not_a_relative_id(id) {` becomes `if let Some(why) = route::not_a_relative_id(id).filter(|_| false) {`.
- **secret leaves**: A repository is bound to a project by its name alone; a name that is a path of a machine is refused and nothing is kept. Guard: `tests/real_vault/main.rs::corpus::a_projects_repository_is_bound_by_name_at_the_projects_place_and_no_path_of_a_machine_is_ever_kept`. Break: in `src/body/corpus.rs`, `repo_bind`, `let repo_name = route::repo_name(&args.repo_name)` becomes `let repo_name = Ok::<String, &'static str>(args.repo_name.clone())`.
- **sole-copy data lost**: A folder delta that did not read its whole folder retracts nothing. Guard: `tests/real_vault/main.rs::corpus::a_folder_delta_lands_supersedes_skips_and_retracts_and_a_delta_that_changes_nothing_writes_nothing`. Break: in `src/body/run.rs`, `missing`, `let retracts = complete && source.standing;` becomes `let retracts = source.standing;`.
