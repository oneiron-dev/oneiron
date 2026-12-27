# pack-artifacts: notes of the first build

The three numbers, measured on the builders' machine (three runs each, load about 7 of 30 threads):
`cargo check -p pack-artifacts` after a one-line edit 0.36 to 0.37 s; `cargo test -p pack-artifacts` after a one-line
edit (build and run) 1.7 to 1.9 s, with 93 of today's 97 tests (a hand-in run of 95 took 1.1 s at a load of 37 and
5.2 s at a load of 50); 2,943 lines of Rust, tests apart (1,720 written in this build, 1,223 in the pure modules
ported ahead of it), and 1,651 lines of tests.

After the first mend (below): 103 tests (77 in the crate, 26 through the base host); `cargo check -p pack-artifacts`
after a one-line edit 0.31 to 0.48 s and `cargo test -p pack-artifacts` 1.7 s, on the builders' machine at a load of
about 4 of 32 threads; the mend added 56 lines of Rust in `src/` (and took out 29) and 136 lines of tests; the crate holds 2,778 lines
of Rust up to each file's test module, and 1,993 lines of tests.

What it is: the brief's section 1. An artifact is the row of its own kind; this pack gives every kind numbered
versions (for plain files), threads of review, an export and a published pointer, and asks the kind's own pack for
everything that needs the kind's body, through the port `artifacts.kind`.

## The gate, sentence by sentence

Every test is in `tests/artifacts/` (one binary), through the base host and the real Gate, with the set-up of
`proofs-host`: install, call, tick; no Grant given by hand to the pack and no hold lifted by hand.

| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | upload writes a file and version 1; a second is 2; after an archive of 2 a third is 3 | PASSED | `gate::an_upload_writes_one_file_and_version_1_...` |
| 2 | the port with two fillers; a third kind answers `artifacts.no_filler` | PASSED | `gate::an_export_of_a_plain_file_and_of_a_test_kind_each_reach_their_own_filler_...` (this pack for a plain file, the test pack `sketches` for a test kind) |
| 3 | a comment carried at version 2, detached at 3 with its text and its task | PASSED | `gate::a_comment_on_a_unit_at_version_1_is_carried_at_2_...`, and `gate::a_detached_thread_is_offered_the_places_...`, `gate::a_restore_of_an_earlier_versions_bytes_...` |
| 4 | publish to one named reader: held until admitted, served, unpublished | PASSED FOR A NAMED PERSON of the vault; NOT PASSED for a contact (a caller from outside): G16, G8. "Unpublished": PASSED ON ONE MACHINE, NOT PASSED ON TWO (ART-N5): after an exchange with a paired machine the deleted pointer stands again, and the serve, the tree read and `artifacts.admits` all admit the tier's readers again (marker `trees::marker_art_n5_...`) | `gate::a_publish_to_one_named_person_is_held_as_an_outbound_send_...` |
| 5 | the link tier | NOT PASSED: G8, G16. The tier answers `artifacts.tier_not_built` | (`owed::a_publish_to_a_links_holder_or_to_anyone_is_refused_as_not_built_...` proves the refusal, not the sentence) |
| 6 | after a close, a reopen and a tick the pointer names the same version; a repoint that expects the old value lands once | PASSED | `gate::after_a_close_a_reopen_and_a_tick_...` |
| 7 | a reader who may not read the place gets nothing; a private pointer is its owner's | PASSED. The owner is the proved actor of the serve: a member who names the publisher as the one the act is for is not served | `gate::a_reader_who_may_not_read_the_artifacts_place_...`, `gate::a_member_who_names_the_publisher_as_the_one_the_act_is_for_is_not_served_the_private_pointer` |
| 8 | an erase takes versions, threads, comments, pointers and bytes | PASSED, body switched off, by a scan of every stored row and of the large bytes. "In the erase's commit" is not told apart from "by the erase's ticks": the test looks after the ticks | `owed::an_erase_of_the_artifact_takes_...`, `owed::an_erase_of_another_kinds_artifact_...`, `owed::an_erase_of_one_version_...` |
| 9 | a secret leaving; data with no copy | PART. PASSED: an unpublish and an archive remove no bytes (`owed::an_unpublish_and_an_archive_remove_no_bytes_...`). NOT PASSED: the public tier and its ask of a human (G8, G16; the key `artifacts.public.needs_a_person` is not declared, no code would read it); a key marked by Secret masked for a reader from outside (G16, and request ART-N1) | |

The four every pack owes: installed and used with no step by hand (every test); close, reopen and tick (sentence 6);
a second reader who must not see (sentence 7: a person with no Grant, and a member of another place with the pack's
powers there); an erase with the body switched off (sentence 8).

Also proved through the base host: a version changed between the ask and the Owner's yes is not published under
that yes (`owed::a_version_changed_between_the_ask_and_the_yes_...`; the call names the version's row in
`ActInput::binds`); a member's reads survive a source written again (`owed::a_member_still_reads_...`); a thread's
briefing within its bound (`gate::a_threads_briefing_...`); a fork keeps the head it replaced
(`owed::a_version_forked_from_an_older_one_...`); the list's pages and ceiling, and a copy's `made_from`
(`owed::the_list_answers_in_pages_...`); a publish refused when the file a filler made is not the one it pins
(`owed::a_publish_is_refused_and_writes_no_pointer_...`, with a test filler that lies); a thread reopened, and the
refusals for a thread that is not there (`owed::a_resolved_thread_is_reopened_...`).

## What the proving showed (read these before trusting the table)

1. THE GATE NARROWS A PUBLISH TO WHAT ITS AUDIENCE MAY SEE. A person whose scope does not admit the artifact cannot
   be named: the publish is held, its ask shows each named row as a row not there, and after the yes the narrowed act
   is not shown the artifact and ends `artifacts.no_such_artifact`, writing no pointer (the Gate's chain of c-gate-17
   took the word `gate.named_row_not_seen` away). So the tier `Named` reaches only people who could already
   read the artifact's place, and a pointer is read only inside the act's place, by every tier. A reader outside the
   place (a contact, a link's holder, anyone) waits for G8 and G16. The first build of the serve let a named reader
   through from another place; that was wrong against the Gate and is gone.
2. AN ACT UNDER A GRANT BY NAME IS ASKED. `artifacts.publish`, `repoint` and `unpublish` are given by name, not by a
   role: a member's unpublish under such a Grant is held for the Owner too under the default policy. The test lets
   the Owner confirm it.
3. THE CARRY'S RULE KEEPS A SPAN THROUGH A SMALL REWRITE. The ported rule (old `anchored_annotation/anchor_text.rs`,
   `words_survive`) keeps a span while at least one of its words is kept and the kept words are at least as many as
   the replaced ones. Two test inputs of mine that I took for "the unit is gone" were small rewrites by that rule and
   were carried: a line with one word of six rewritten in place, and a line rewritten whole that shared the word
   "the". The rule is the old code's, line for line, and is kept; the tests now remove the line or share no word.
   Whether "one shared word" is proof or a guess is a question for a reader of the rule.
4. A FILLER'S ENTRY IS SHOWN NO ROW OF MEMORY'S UNLESS ITS PACK ASKS `memory.read` FOR ITSELF. The pack does, for its
   five entries. The brief's "the Grant it asks for itself: none" could not hold.
5. A ROW WRITTEN FROM A ROW OF THE PACK'S OWN TABLE is put with `put_table_row_in_batch` (with an empty batch when
   the source stands): `put_table_row` answers `memory.source_not_memory` for such a source.

## Readings built and marked

`CHOICE[ART-2]` no wrapper row; `CHOICE[ART-3]` publishing is a pointer, serving is a host's; `CHOICE[ART-4]` a thread
records a task the caller made; `CHOICE[ART-6]` a thread is carried by `artifacts.thread.carry`, by no job (and NOT
when it is read: `artifacts.threads` answers what is stored); `CHOICE[ART-7]` every publish is judged by the Gate.

Differences from the brief's section 2, each for a reason:
- The port is `artifacts.kind`, not `artifact.kind`: a declared name sits under the pack's own.
- A filler is named per kind in the Setting `artifacts.kind.fillers` (a Map at the vault). The brief's
  `CHOICE[ART-G1]` (one input form, a filler reached by `call_verb`) is not built: the core's port has operations.
  The key is RISKY: the filler answers `pin` and `file`, so the key decides which bytes a publish sends out; the
  Owner changes it, or a Grant of his that names it (`gate::the_setting_that_names_a_kinds_filler_is_risky_...`).
  It stands only until the core's catalogue of fillers (G1) can choose the filler of a kind: then the catalogue
  chooses and this key goes.
- Three keys are limits the brief's section 2 does not list. None is set by default, so nothing is cut or refused for
  its length until the Owner sets one: `artifacts.briefing.max_bytes` (the most text a task is handed as its
  briefing), `artifacts.export.name_max_bytes` and `artifacts.export.media_type_max_bytes` (a file's name and media
  type; an empty one is still refused). `artifacts.carry.offers` is not set either: every place is offered.
- `artifacts.version`, `artifacts.thread`, `artifacts.comment` and `artifacts.pointer` are rows of the pack's own
  tables, read by the readers of the row they were written from, not a Record and an Entity of Memory's: they are
  keyed under the row they hang on and go with it. A comment's words are therefore not in the core's word index.
  A sixth kind, `artifacts.numbering`, holds the greatest number ever given to a version of a file.
- Three verbs more than the brief's seventeen: `artifacts.threads` and `artifacts.units` (reads the sentences need:
  no verb read a thread, and no verb called the port's units operation) and `artifacts.thread.brief` (the ported
  briefing, with its bound as the key `artifacts.briefing.max_bytes`, not set by default).
- `artifacts.publish` and `artifacts.repoint` have one class, `checkin.class.outbound_send`, whatever the tier: a
  verb declares one class, so "reversible work when the tier is private" is not built.
- `artifacts.comment.remove` keeps the comment's row under a removed mark, and `artifacts.comment.restore` (a verb
  the brief does not name) is its declared undo. The old comments (`anchored_annotation`) were append-only and had no
  remove: no act but an erase destroyed a person's words, and that rule is kept. A removed comment is shown to no
  read and is in no briefing; an erase takes its row with its thread. Left: a row written again carries the stamp
  of who wrote it last, so a comment that was removed and restored by another person is answered with that person
  as its `writer`.
- Not declared, because no code reads or ends in them yet: the key `artifacts.public.needs_a_person` (the public
  tier), the error word `artifacts.link_unknown` and the purpose `artifacts.link_token` (the link tier), the
  receipt word `served` (a read's receipt carries no word).

## From the old code

Old paths are relative to the old repository at commit fc850abbb26. The pure modules were ported ahead of this
build; `PORTED.md` lists each with its old lines and what it did not keep. Lines of Rust, tests apart.

| Piece (the brief's section 3) | Old lines | New | New lines |
| --- | --- | --- | --- |
| The published and the preview pointer (PORT) | 1,338 | `body/pointers.rs`, half of `serve_check.rs` | 296 |
| The check at each serve (PORT) | 993 | half of `serve_check.rs` (the serve itself is in `body/pointers.rs`) | 114 |
| Numbered versions and the family of kinds (PORT) | 1,492 | `body/files.rs`, `version_numbering.rs` | 402 |
| Threads and the recovery of a detached comment (PORT) | 3,040, and 425 of `anchor_text` | `body/threads.rs`, `thread_text.rs`, `reattach_rules.rs`, `restored_anchor.rs`, `anchor_text.rs`, `anchor_text/text.rs`, `block_pairing.rs` | 1,130 |
| The declaration, the rows and the verbs (REWRITE) | 4,645 | `lib.rs`, `declaration.rs`, `forms.rs`, `body/mod.rs` | 1,001 |
| All | 11,933 | | 2,943 |

Changed in a ported module by this build: `serve_check::export_presentation_well_formed` takes its two bounds as
values (they are Setting keys now); `serve_check::LINK_TOKEN_PURPOSE` is `purposes::LINK_TOKEN` of `lib.rs`.

Joined by this build: `version_numbering` (the upload), `anchor_text` (this pack's own carry, units and search for a
plain text), `reattach_rules` (the offers and the pick), `restored_anchor` (a carry onto a version that holds an
earlier version's bytes), `thread_text` (the comment's rule, the briefing), `serve_check` (the tier, the path, the
export's presentation).

Ported and called by nothing here (`PORTED.md`, "Waiting", names `block_pairing` and the link token as waiting; their
lines are NOT counted as ported: 172 new lines for 184 old of `block_pairing`, and 22 new lines of the link token):
- `block_pairing` (pairing the blocks of two versions of a Word or HTML body): the rule is the office kinds' carry,
  and a filler's crate cannot name this one. It should move to the pack that fills the port for those kinds.
- `serve_check`'s link token (`link_token_digest`, `link_tier_from_secret`, `link_token_matches`): the link tier
  (G8, G16). Its taint rule (`publish_taint_stamp`, `serve_passes_taint`): request ART-N1.
- `serve_check::pointer_served` and `pointers_looked_at` (a serve by a pinned version, looked for under both
  pointers): `artifacts.serve` names one pointer; a serve by version is not built.
- `thread_text::comment_order`: the comments' keys are the moment, then the id, so the scan gives that order.
- `reattach_rules::any_words_kept`: the search for offers runs in the kind's filler, once per carry.

## What stays after an erase, and why

After the Owner's erase of an artifact (a file of this pack or another kind's row) no row of this pack's tables and
no row of its kinds is left, and no large bytes only its rows used: proved by a scan of every stored row for the
words of the file, of the comment and the file's name, and of the large bytes. After an erase of ONE version of a
plain file, the pointer that pinned it, the export made from it and a detached thread that kept its words (with that
thread's comments) are gone; the file, its other versions and the numbering row stay, so the erased number is not
given again. The numbering row holds one number and no content.
What an erase does not reach: the answer the Gate keeps of a write (ids, numbers and hashes only: no verb of this
pack answers words from a write); a thread that is only ATTACHED at an erased version stays, with its locator (no
words of the version) and its comments, and its next carry is refused `artifacts.no_such_version`.
An export's file is an Entity whose label is the export's name; it is written from the artifact, so it goes with
the artifact's erase, and stays (with its other versions) after the erase of one version.

## NOT done, each with its reason

- Sentence 5, the public half of sentence 9, a contact as the reader of sentence 4: G8, G16.
- `artifacts.bytes_not_here` (ART-I1) is declared and the serve ends in it when the core answers
  `gate.no_such_large_bytes` for a pointer that stands; NO test reaches it: on one machine a pointer never stands
  without its bytes (G108).
- A masked reader: what a reader from outside is shown of a file with secret marks, and a pick judged on shown words
  only (requests ART-N1, ART-N2).
- ~~A pointer to a tree of files~~: built in the core wave (below, "A pinned tree is read").
- A serve by a pinned version, and a read of which pointers an artifact has: no verb of the brief names them.
- The binding of a thread to a turn of a conversation (old `anchored_annotation/conversation.rs`): the old
  conversation store is replaced and no brief names its successor's row.
- The discard of a detached thread (old `recovery.rs`, FIX 14534): the brief names no verb for it; a thread goes
  with its artifact.
- Paged reads of threads and comments: `artifacts.threads` answers every thread of the artifact; the design adds no
  cap, and a page is not built.
- Lineage read from the source's side (G205), a Grant narrowed to one artifact (G20), a pointer's merge rule on two
  machines (G86): as the brief says, they can wait.
- On a vault with two machines a row a body deletes comes back from the other machine (the guide, mistake 17): an
  unpublish is a plain delete (a removed comment keeps its row since the first mend). Nothing is built round it (no
  tombstone of the pack's own, no second row that hides the first); sentence 4's "unpublished" is PASSED ON ONE MACHINE,
  NOT PASSED ON TWO: request ART-N5, and the marker test
  `trees::marker_art_n5_an_unpublished_pointer_comes_back_from_a_second_machine_at_the_exchange_until_the_core_gives_a_delete_that_travels`
  shows the serve, the tree read and `artifacts.admits` admitting the tier's readers again after the exchange. It turns
  round the day the core gives a delete that travels.
- A file's level: every file is written at the level `private`. A copy of a more restricted artifact is still read
  only by readers of its source (its rows name the source), but its file's name is at that level.
- The film lines of the brief's last section, and the "breaking comment" Setting: not built, as ordered.

## The names other packs lean on

The port `artifacts.kind` with its five operations and their forms; the verbs with their forms; how a filler is
named. They are in `src/lib.rs` and `src/forms.rs`; the page published to the other builders says each field by
field. The two that matter most to a caller:
- A FILLER declares one read verb per operation with `.filling(port, operation)`, lists the port in `ports_filled`,
  and asks `memory.read` beside its entries' powers. Its `pin` answers the hash and length of exactly the bytes its
  `file` answers for the same version: a publish checks both.
- A CALLER OF `artifacts.publish` or `artifacts.repoint` that may be held names in `ActInput::binds` every row the
  publish is made from (for a plain file `version_key(file, version)`), and in `ActInput::audience` the people of
  the tier `Named`; a repoint names exactly the people the pointer is served to, and names the pointer's row too
  (`pointer_key(artifact, pointer)`).

## The first mend, after the second reading

The reading's lines, in its order:
1. The serve read its reader from who the call says it is for. MENDED: the serve and the publish read the proved
   actor (`gate::a_member_who_names_the_publisher_as_the_one_the_act_is_for_...`).
2. `artifacts.comment.remove` destroyed words with no loss and no undo. MENDED: the row stays under a removed mark
   and `artifacts.comment.restore` undoes it (`gate::a_removed_comment_is_shown_to_no_read_...`).
3. `Upload.made_from` taken on the caller's word. PART NOT A FAULT: an artifact or a version of a plain file the act
   is not shown never became a source, the core's memory refused the write (`memory.source_not_shown`). MENDED for
   the rest: the upload checks before anything is staged that the artifact is shown at the act's place and that the
   version stands by its kind's filler, and refuses with the pack's own words; for another kind's artifact the
   version was not checked at all before (`gate::an_upload_made_from_an_artifact_its_writer_may_not_read_...`).
4. The key `artifacts.kind.fillers` unmarked. MENDED: risky (above).
5. `artifacts.public.needs_a_person` is a name nothing declares. NOT DONE in this run: it waits with the public
   tier (G8, G16), as "Not declared" above says.
6. A read of another kind's artifact answered a hash it did not check. MENDED: it answers the hash of the file it
   hands out (`owed::a_read_of_another_kinds_artifact_answers_the_hash_of_the_bytes_it_hands_out`).
7. `block_pairing` is called by nothing, 8. the link token functions are called by nothing: named as waiting in
   `PORTED.md`, their lines not counted as ported.
9. Three keys that are bounds: listed above as new limits, for the lead to rule on.

Calls that may be held, and the rows each names in `ActInput::binds` (the cover names its rows):
- `artifacts.publish` (an outbound send): the version's row, `version_key(file, version)` for a plain file. For
  another kind's artifact the rows are its filler's: this pack cannot name them, the CALLER owes the artifact's row
  and the rows its filler reads for that version. Proved: a version archived between the ask and the yes is not
  published under that yes (`owed::a_version_changed_between_the_ask_and_the_yes_...`).
- `artifacts.repoint` (an outbound send): the new version's row and the pointer's row, `pointer_key(artifact,
  pointer)`: the pointer's tier and readers go on to the new version. Proved: a private pointer published to the
  place's members between the ask and the yes is not moved under that yes
  (`gate::a_pointer_published_again_between_the_ask_and_the_yes_...`; the Gate took the named row of this pack's
  own table from a member's call). Before the mend the call named the version alone and the repoint was applied.
- A fill of `pin` or `file` by another pack is a read under the publish that asked it: it is not held by itself.
- OWED by a caller, and not checked by this pack: a call that names no row is still held and applied under the yes
  as its rows then stand (the Gate does not fold the rows a held verb reads into its ask). The body's own guards
  stay: the pointer must still name the version expected, and the pointer's row must be the one read.

## A pinned tree is read, and the tier answers another pack (the core wave, Sat 5 Dec 2026)

The chief's item ARTIFACTS-PINNED-TREE: the pack `app-runtime` reads an app's handler and manifest from the
artifact's pinned tree and admits a caller as the pointer's tier says. Every published verb and form stays byte for
byte; what was added is new verbs, a sixth operation of the port, a kind and a word.

- `artifacts.publish` and `artifacts.repoint` of a version whose filler pins `Pinned::Tree` now write the pointer:
  each path is judged as the old route judged a path (`check_artifact_path`: relative, normalized; and at most
  `PINNED_PATH_MAX_BYTES`, the old 4,096, since the path is stored; a read keeps `PATH_BYTES_CEILING`) and named once; each entry's bytes are asked of the filler with the new operation
  `artifacts.kind.entry`, staged, and must be exactly the bytes the tree names (`artifacts.filler_unreadable`, and
  nothing written, otherwise). The entries live in a row of the new kind `artifacts.pointer_tree` at the pointer's
  key then `/t`, which uses every entry's bytes, is written from the same row as its pointer and goes with it (an
  erase of that row, an unpublish, a repoint to a file). The entries are stored SORTED BY PATH: the old route sorts a
  snapshot's files by path and refuses a manifest whose paths are not "sorted and unique" (OLD
  crates/oneiron-store/src/code_snapshot/snapshot.rs, the sort after the walk and the manifest check); that was the
  rule looked for, and no rule of the old route reads the filler's own order, so it is asked in and dropped. The
  pointer's own row names the tree by the hash of the tree row's body AS STORED (its stored form) and the entries'
  summed length, with no name or media type, and uses no bytes. A tree row is read only when its body hashes to that
  `hash`, its paths stand strictly sorted, and the pointer has no name (one hash and one decode of the row per read,
  where there were two of each and a scan; the entry is found by a binary search). The cost that stays: each read
  still hashes and decodes the whole row, O(n), so reading every entry of a tree of n entries is O(n²) in that work;
  storing one row per entry (the kind is not landed) would end it: a row a delete left on another machine and
  the exchange brought back (packs/GUIDE.md part 9, item 17) is no tree to the serve, the read or `admits`.
- A repoint (tree to tree, file to tree, file to file) rewrites the pointer's rows with a Put, and a body's Batch
  cannot drop the byte uses of the row it rewrites: the old bytes stay held until an unpublish or an erase (request
  ART-N4). Nothing is lost; the bytes outlive their last reader.
- `artifacts.tree.read`: one entry by its path, from the bytes a pointer pinned, for a reader its tier lets through
  now: at a named pointer, or at a version by its number under the first of the published pointer and the preview
  that pins exactly that version and lets the reader through (the old route's pinned selector, `pointers_looked_at`
  in `serve_check.rs`, now used by the body). A version no pointer pins is read by no one; the filler is never asked
  at a read. The path is judged first. Every miss is the one word `artifacts.no_tree_entry`. No verb lists a tree.
- `artifacts.admits`: whether the pointer's stored tier lets the proved actor through; `false` for a pointer that is
  not there or not let through. The serve and both new verbs share one judgement (`lets_through`).
- `artifacts.serve` of a pointer to a tree, for a reader the tier lets through, is refused `artifacts.form_refused`
  and names `artifacts.tree.read`; every other reader gets `artifacts.not_published`, as before.

| Sentence of the item | Test |
|---|---|
| an entry of a pinned tree read by its owner | `an_entry_of_a_pinned_tree_is_read_by_its_owner_at_the_pointer_and_at_the_version_with_the_hash_and_length_of_the_whole_entry` |
| a member under each of the three tiers; without the power at the place; with it at another place | `a_member_reads_an_entry_of_a_pinned_tree_only_as_its_tier_says_and_neither_without_the_power_nor_with_it_at_another_place` |
| one answer for "not there" | `a_path_not_in_the_tree_a_tree_the_caller_may_not_read_and_an_artifact_that_is_not_there_are_one_answer` |
| the tier's read for the same callers | `the_tiers_answer_for_another_pack_admits_exactly_the_callers_its_tier_lets_through_and_tells_nothing_more` |
| after a close and a reopen, the same answers | `after_a_close_and_a_reopen_a_pinned_trees_entries_and_the_tiers_answers_are_the_same` |
| an erase takes the tree's bytes (scan) | `an_erase_of_the_artifact_takes_the_pinned_trees_row_and_every_entrys_bytes_with_the_body_switched_off` |
| a second pack's body asks `artifacts.admits`: the nested act's actor is the outer caller | `another_packs_body_asks_admits_for_its_outer_caller_and_the_proved_actor_of_the_nested_act_is_that_caller_never_the_calling_pack` |
| the first, a middle and the last path of a tree of some hundred entries | `a_tree_of_three_hundred_entries_named_out_of_order_is_read_at_its_first_a_middle_and_its_last_path` |
| `TREE_ENTRIES_MAX`: 100,001 entries refused before any entry is asked | `a_tree_that_names_one_hundred_thousand_and_one_entries_is_refused_over_ceiling_before_any_entry_is_asked` |
| an unpublish on two machines (today's fault, ART-N5) | `marker_art_n5_an_unpublished_pointer_comes_back_from_a_second_machine_at_the_exchange_until_the_core_gives_a_delete_that_travels` |

Numbers on the builders' machine: Rust added 229 lines of code and took 19 (src), added 231 lines of tests and took 4; `test_change.py pack-artifacts`
109 passed (cold: build 85.5 s, run 2.6 s; warm after a one-line edit: build 7.4 s, run 12.1 s, under a shared load). Not built, with the reason: the `Link` and
`Public` tiers (G8, G16; a publish still refuses them `artifacts.tier_not_built`).
A tree names at most `TREE_ENTRIES_MAX` (100,000) entries, refused `artifacts.over_ceiling` before any entry is asked. The old
snapshot asked the Owner past 100,000 files and never refused (FIX 8678, OLD crates/oneiron-store/src/code_snapshot/snapshot.rs);
here one act makes one port call and one stage per entry, so the act is bounded before it starts.

## A copy kept at another place (Thu 24 Dec 2026, row a-turn-carries-a-file-part-named-by-its-pin-read-in-ranges)

- `artifacts.copy` (`VersionAsked` to `Uploaded`) keeps a NEW file at the call's place from one version of a plain file the
  caller is shown at any place, in one act: how a poster lets a room read a file that is kept elsewhere. A member holds it, as
  the upload. It asks no filler: another kind's version is exported first.
- The copy names no original (`made_from` is none): a version made from another is read by the original's readers alone and
  goes with its erase, and this one is there to be read by others. So AN ERASE OF THE ORIGINAL DOES NOT REACH IT.
- `VersionRow` and `version_key` moved to the crate `forms-artifacts`, for a pack that hears `artifacts.version`.
- CHOICE[turn-file-names]: the row that asked for it gives the verb no name; this one stands in until one is ruled.

## Five-Loss Guard List (break-to-prove)

- **secret leaves**: Place membership alone never admits a reader to a private pointer. Guard: `serve_check::tests::a_private_pointer_serves_only_the_owner_proved_in_this_call`. Break: in `src/serve_check.rs`, `tier_admits`, `ServeTier::Private => reader.owner_proved,` becomes `ServeTier::Private => reader.owner_proved || reader.place_member,`.
- **read/write beyond grant**: A reader asking for a pinned version cannot be served a different version under an accessible pointer. Guard: `serve_check::tests::a_pinned_version_is_served_only_under_a_pointer_that_pins_it`. Break: in `src/serve_check.rs`, `pointer_admitted`, `&& *asked != pinned` becomes `&& false && *asked != pinned`.
