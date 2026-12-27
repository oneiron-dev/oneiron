# Notes of the context board (`pack-context-board`, pack name `board`)

THE THREE NUMBERS, on the builders' machine while other builds ran (`tools/crate_seconds.sh pack-context-board`,
once at the end of the third mend run, load 14 to 22): `cargo check -p pack-context-board` after a one-line edit
0.44 s; `cargo test -p pack-context-board` 2.12 s (59 tests: 30 unit tests and properties, 29 through the base
host); lines of Rust 4,107 (2,589 of code, 1,518 of tests, as `tools/check_budget.py` counts them).

First build, a mend run after a second reading (part 9), then a second, short mend run (part 10). What it is: the pack builds what an agent sees of the vault's present state before a model
call (typed lines in sections, and their rendered text), and keeps a record of that frame. It names `core-pack-api` and
no other crate of the core.

## 1. The gate, sentence by sentence (the pack brief, section 6)

| # | Sentence (short) | State | Test, or the need |
| --- | --- | --- | --- |
| 1 | A build of the state part returns typed sections and their text, makes no ranked search, keeps its row before the model call; nothing to read gives `board.none` and no row | PASSED | `gate::a_build_of_the_state_part_returns_typed_sections_and_their_text_and_keeps_its_row_and_a_caller_with_nothing_to_read_gets_board_none_and_no_row`. The place is a world (a room is another pack's row); the pack calls no ranked search anywhere yet; `board.none` is the flag `Frame::none` of the answer (see board-8) |
| 2 | Two readers with different Grants at one place: no line, label or count from a world only the other may read | PASSED | `gate::two_readers_with_different_grants_at_one_place_get_no_line_no_label_and_no_count_from_a_world_only_the_other_may_read` (each first sees her own world's pinned row; and the other's kept frame reads as gone). For a row pinned in a room that one member may not read: `pins::a_reader_who_may_not_read_a_pinned_row_gets_no_line_no_word_and_no_count_of_it` |
| 3 | The query part renders the reply of the ranked search with the stamp the core holds; a fake heading or a closing fence changes no structure | NOT PASSED | waits for the pack that ranks (no forms published). The second half is proved for a row of another pack's section: `gate::a_row_whose_text_holds_a_fake_heading_a_closing_fence_or_a_new_line_changes_no_structure_of_the_frame`, and for a pinned text: `pins::a_pinned_text_with_a_fake_heading_a_closing_fence_or_a_new_line_changes_no_structure` |
| 4 | With the total at 200 the frame fits: rows below each pinned floor are cut, last rendered first, no pinned row is cut, the frame names the cut, no frame is refused | PASSED | `gate::with_the_total_budget_at_200_the_frame_fits_rows_below_the_pinned_floor_are_cut_last_rendered_first_no_pinned_row_is_cut_the_frame_names_the_cut_and_no_frame_is_refused`. On the board's own count of tokens: BOARD-N1 is filed. Of pins whose words are more than the cap: `pins::pins_with_more_words_than_the_cap_keep_their_lines_the_longest_as_passages_that_open_whole` (part 13) |
| 5 | After a close, a reopen and a tick a read of an earlier step returns the same lines at the served versions; a repeat returns the first frame; one row for each step | PASSED | `gate::after_a_close_a_reopen_and_a_tick_a_read_of_an_earlier_step_returns_the_same_lines_and_a_repeat_returns_the_first_frame_and_one_row_stands_for_each_step`, and for a step that builds both parts `gate::a_query_build_of_a_step_keeps_a_row_of_its_own_and_a_repeat_of_the_state_build_answers_the_first_state_frame`: the part is in a frame's id, so ONE ROW STANDS FOR EACH PART OF A STEP. The lines are kept as the bytes served; a source EDITED since is G28 |
| 6 | An erase of one source seals the frame row in the same commit and the read refuses the whole frame; after a fold the read refuses with `board.beyond_fold` | first half PASSED as TAKEN; second half NOT PASSED: G10 | First half: `gate::an_erase_of_one_source_takes_the_frame_row_in_the_same_commit_and_the_read_answers_board_frame_gone`. The core TAKES a row that names an erased source; it does not seal it. The lead's ruling: taken stands (a row that is gone is stricter than a sealed one), so ruling (e), the Owner opens a sealed frame, has nothing to open here. Second half: `gate::a_fold_called_by_a_pack_from_its_own_job_is_held_for_the_owner_and_the_frame_is_not_folded` runs the fold on the path of its real caller and states the hold as it stands (see part 5, "the fold waits for a person"). The fold itself is proved on the Owner's own confirmed call: `gate::after_a_fold_the_frame_row_holds_no_served_word_and_the_read_and_a_repeat_of_the_build_refuse_board_beyond_fold_and_write_nothing` |
| 7 | A staged layout edit applies on the first keeping build of the next turn; a peek writes no row and applies none; an absent or refused filler leaves its section out | PASSED | `gate::a_staged_layout_edit_applies_on_the_first_keeping_build_of_the_next_turn_a_peek_writes_no_row_and_applies_none_and_an_absent_or_refused_filler_leaves_its_section_out` |
| 8 | A frame for an agent whose model runs outside holds no row its route does not admit; the fence's key is changed by the Owner only and the change stands in the list of changes | NOT PASSED | G94 (the route). The second half is proved: `owed::the_fence_of_outside_text_is_changed_by_the_owner_only_and_the_change_stands_in_a_stored_row` (a member who may set a NORMAL key of the pack is refused the risky one with `setting.risky_needs_owner`; the Owner's change is a row of `setting.change`) |
| 9 | A build whose ranked search would need a paid stage with an ask is still built, nothing spent; a drop, a fold and a pin dropped change rows of the pack's three kinds only | NOT PASSED | the first half waits for the pack that ranks. Second half, `gate::a_drop_a_fold_and_a_pin_dropped_change_rows_of_the_packs_three_kinds_only`: the drop and the pin dropped are proved; the fold is proved WHERE IT RUNS, on the Owner's own confirmed call (the stored row after it holds no served text and no key of a served row, and keeps its turn and its hash; that it keeps its token counts is the unit test `a_folded_frame_keeps_its_id_its_hash_its_turn_and_its_token_counts_and_nothing_else`). On the path of its real caller, a pack's own job, the fold is held: that part is NOT PASSED, G10 (sentence 6's test states the hold) |

The four every pack owes: installed and used with no step by hand, and once after a close, a reopen and a tick
(`owed::the_pack_is_installed_...`, `owed::after_a_close_a_reopen_and_a_tick_...`); a second reader who must not see
(`owed::a_reader_without_the_power_and_a_member_of_another_place_...`, `owed::a_member_pins_at_one_place_...`); an
erase that reaches everything with the body switched off, of a source (`owed::with_the_body_switched_off_an_erase_of_a_source_...`)
and of a reader (`owed::with_the_body_switched_off_an_erase_of_a_member_...`).
Other doors proved through the base host: the query part in a part of its own, the delta and the expand, the check of
a filler's verbs, the Owner's two layouts, the ceilings of what a caller hands in, the preview of a long text cell
and the count rows of a section with a row over the ceiling, the drop as the build's undo, and a frame built for an
audience (a turn that is spoken: `board.frame.build` and `board.frame.peek` show to the people and contacts the frame
of the call names). WHAT NARROWS THE WORLDS SECTION BY THE AUDIENCE is the scope the Gate made for the act: the
section is drawn from `cx.scope.sights`, and for a spoken turn the Gate hands a scope that holds only what every one
of the audience may see. Proved with a member who is shown two worlds building for a member of one: no row, no label
(the world's short id) and no count of the other world
(`gate::a_frame_built_for_an_audience_holds_no_row_no_label_and_no_count_of_a_world_one_of_the_audience_may_not_read`).

## 2. What the board does today with ONE filler named per call (need G66)

- The port `board.section` has one operation, `board.section.fill`, inside the vault. The core calls ONE pack per call
  of an operation, and the caller names it; it has no call of every filler and no place where a filler declares its
  section. Nothing is built here in the core's place: the board keeps no list of fillers.
- The caller of `board.frame.build` or `board.frame.peek` names ONE pack in `BuildArgs::filler`. The board calls that
  pack's entry once for the state part, and once more for the query part when the build is for the query part. With no
  filler named, a frame holds the board's own sections alone.
- The section's key is the filler's pack name; its heading is that name in upper case. A layout, the shares and the
  rows of a section name it by that key. The answer names no section, so a filler cannot fill another's.
- The board checks every answer before it renders a line: at most `rows_max` rows are kept; a row has at most 16
  cells and 8 verbs; a label is a token; a verb sits under the filler's own pack name; an answer is at most 1 MiB.
  One broken rule leaves the whole section out, and the frame says which.
- THE ROW CEILING HIDES NO SECTION (the old frame's two rules, `crates/oneiron/src/context_board/frame.rs` lines 39
  to 49 and 570 to 596): a text cell longer than the ceiling less a kibibyte is drawn as a preview, cut at a
  character boundary and ended with an ellipsis; a section with a row still over the ceiling (two such cells) shows
  its count rows in the rows' place, its view is `Counts`, and the frame names the rows as cut. The rows were read
  for the frame, so they are sources of the kept row.
  That a verb is DECLARED by the filler is not checked: the catalogue is not open to a body (part of G66).
- Each typed row is read again through the board's own view of the caller's act: a row that view does not give has no
  line, and the version served is the core's, never a cell's. A filler whose rows sit in a plain table of its own
  must declare a reader rule on that kind, or the board is given none of them.
- A filler that is absent, switched off, held or refusing leaves its section out; the frame is still built.
- THE BOARD'S OWN GRANT names the core's read and, since the row a-leg-is-any-read-a-step-is-a-program, Code Mode's read
  `codemode.view`: a recall that is asked through the board runs the program of its plan as everybody on the way, and the
  board is one of them. (A block that is itself a program is read as the reader, never under this Grant.) The update that
  asks for it waits for the Owner's yes; while the board does not hold it the effort's own plan answers such a recall, and
  its reply names `grant.missing_power`.

## 3. What is built, against the old lines it stands for

Old paths are in the old repository at commit fc850abbb26; lines are `wc -l`.

| New file | Lines | Old code it stands for | Old lines | Mark |
| --- | --- | --- | --- | --- |
| `src/frame.rs` | 716 | `crates/oneiron/src/context_board/frame.rs` without the tasks section's assembly; the one-line fence of `mod.rs`; the quoted leaf of `plugin/render.rs` | 1,098 | PORT (a second builder's, merged) |
| `src/layout.rs` | 354 | `crates/oneiron/src/context_board/layout.rs`, `crates/oneiron-verb-wire/src/context_board/layout.rs` | 627 | PORT |
| `src/delta.rs` | 67 | `crates/oneiron/src/context_board/stream/frames.rs`: making a keyframe or a delta against a named base (the reader's side and the carrier's buffer are a host's) | 188 | PORT in part |
| `src/body/assembly.rs` | 389 | the assembly of a frame for a turn (`crates/oneiron-server/src/api/context_board/board.rs`, `split.rs`, `standing.rs`, `session.rs`, `source_rows.rs`: the state part first, then the query part); the worlds section (`context_board/worlds.rs`); the check of a filler's rows (`plugin/validate.rs`, `plugin/manifest.rs`, `plugin/render.rs`) | 1,445 + 245 + 725 | PORT in part, REWRITE |
| `src/body/kept.rs` | 152 | the kept frame and its replay (`context_board/history/`, `api/context_board/history.rs`, `chat_emit.rs`) | 2,946 | REWRITE |
| `src/body/layout_rows.rs` | 136 | the layout's rows (`context_board/layout_store.rs`, `api/context_board/layout.rs`) | 579 | REWRITE |
| `src/body/pins.rs` | 55 | pins (`context_board/memory_pins.rs`) | 349 | PORT in part |
| `src/body/pin_lines.rs` | 208 | what a pin's line shows (part 13); no old file was read for it | none | NEW |
| `src/fork_layout.rs` | 42 | the layout a dispatch child starts with (part 12); no old file was read for it | none | NEW |
| `src/lib.rs`, `src/declaration.rs`, `src/forms.rs`, `src/body/mod.rs` | 678 | the declaration (`context_board/setting_keys.rs`, `tables.rs`) | 179 | REWRITE |

Lines of Rust: 2,589 of code and 1,508 of tests (548 of unit tests and properties, 960 through the base host). The
old lines the built pieces stand for: about 8,400, of which the kept frame's 2,946 and the port's check's 725 are
rewritten, not carried.

Rules of the old files that changed on the way, each on purpose:
- THE HINTS STEP OF THE LADDER DIFFERS FROM THE OLD FILE. The old step rebuilt the full view, less its hint rows, of
  every section that has hint rows, also of one an earlier step had already collapsed to its counts. In the old
  fixed order no step came before it that could collapse such a section, so it never showed. The order is a Setting
  now: with another order a collapsed section would grow back to its full view. The new step takes the hints only of
  a section still in its full view (`frame::tests`, the test of the hints step).
- The cut below the pinned floors is new (the intent of an open pull request, and the gate's sentence 4): after the
  ladder, rows below each section's pinned floor are cut from the end, last rendered first, never a pinned or held
  row. The renderer reports it; the assembly names it in one line under the legend and renders again with that line
  until the line says what the render did, so the line is counted inside the cap.
- The cap no longer refuses a frame. `board.budget.total` (1200) is how much a frame shows unasked and no limit: while
  nobody set it a caller that asks for more tokens has them, and a view says a total of its own. Where somebody set it
  the smaller of it and the caller's own cap holds. The one limit, `board.context.ceiling`, is not set by default.
- `board.rows.section` (16, tasks 100) is how many rows a section shows first and no limit: a reader's own layout that
  gives the section a share is served that many rows (`worlds` too), the frame says how many there are, and the
  pack behind the section lists them all. No constant stands above it. `board.fold.attention_rows` (3) is how many
  rows a fold line names; `+N` and the open command stand beside them.
- The collapse order is a Setting (`board.collapse_order`); the old fixed order is its default.
- The open command of a fold line names the new verb: `open: board.layout.set({unfold: "<key>"})`.
- A filter of a layout (whose rows, which states) is handed to the section's filler; the board filters no rows itself.
- The carrier's buffer of the old stream file and the read set of a connection are a host's and are not here.

The seven cases of the old `crates/oneiron/src/context_board/surfaces_tests.rs`: the row ceiling of a restored
checkpoint is the renderer's and is with it. The worlds filter before the projection and the count is the board's:
in the test of sentence 2 each of two members is shown the label of her own second world and counts her own two
worlds, and a world only the other reads has no line, label or count. A pack's row that names no row is
the board's: a line names the typed key its filler gave and nothing its text seems to name (the test of the fake
heading). The other four belong to "what changed since the last frame", a piece of this pack that is not started: a
refused later write that never answers for a settled proposal and an outcome past a full watch (the Gate's
receipts), a retraction of an agent's definition its reader cannot read (the pack `agent-definitions`), and a
retraction of a claim its reader cannot read (Memory's claims).

Ported and not yet called by the body: `Section::with_hint_rows`, `with_held_rows` and `from_guest`, and the
one-part `render` (see part 5, "cut until a caller exists").

## 4. What stays after an erase, and why

- A `board.pin` row names the pinned row as its source, and a `board.frame` row names EVERY row its build was served
  (shown in the end, or folded, collapsed or cut) and the step's turn, by Memory's move for a table row with sources.
  An erase of any one source takes the row in the same commit, with the served lines and the pin's reason. Proved for
  both, with the body switched off, by a scan of every stored row for the note's words and the pin's reason. The words of
  a pinned row are among the served lines: `pins::an_erase_of_a_pinned_row_takes_its_line_and_every_kept_frame_that_holds_a_word_of_it`;
  what a frame with a page's words names beside the page is in part 13.
- A `board.layout` row holds shares, section keys, state tokens (short lower-case tokens), the keys of the rows a fold
  keeps open, and the views its reader made with the words of their blocks. It goes with its reader's erase (below).
  The first view a dispatch child makes has in it what its start changed of the view: its document and the row name
  the rows those words came from as their sources, so an erase of one takes both in the same commit, and every frame
  drawn from that view (`tests/fork_layout/context.rs`). A fold's NOTE is the agent's own words and is still refused:
  with the row now going with its agent a next run can keep it (see part 5).
- THE LAYOUT A DISPATCH CHILD STARTS WITH is not a row of this pack: the Gate keeps it (`gate.run_layout`, keyed by the
  child's run). It holds what a `board.layout` row holds, and it goes in the same commit as the erase of the child's
  agent or of whoever it was made from (`tests/fork_layout.rs`, `a_childs_start_goes_with_the_erase_...`). It names no
  other source. Once a child's row has let go of the state it began with (`EARLIER_MAX` edits in one run), whoever
  that child opens is given the view it made itself, and an erase of what the words of that view came from does not
  reach this copy yet. A child's own `board.layout` row starts with its agent's id, so it goes with that agent as the
  rows below do.
- After a fold a frame row keeps the fingerprint of the rendered text, its turn and its token counts, and NOTHING
  ELSE (`// CHOICE[BOARD-7]`): no line, no text, no name of a section, no key of a served row. The ROW holds no served key; MEMORY'S LINEAGE
  ROW OF IT STILL NAMES EVERY SERVED ROW, because the fold's put again NAMES them (and the turn) as its sources: a put
  again of a row replaces its sources (the core's need CHID-N8), and the hash and token counts the folded row keeps
  are made from their words. So a folded
  frame is still read only by a reader of every row its build was served, and the erase of any one of them still
  takes it, hash and all: the stricter side, and it stands. Proved in the fold's test: a scan of every stored row
  for a served line after the fold, then the erase of a served row that is not the turn takes the folded row.
- A frame row whose build applied waiting layout edits also holds the reader's layout row as it stood before, for the
  drop to put back. An erase of a source takes the frame row whole; a fold drops that copy.
- A sealed frame: none exists. The core takes a frame row with an erased source, so ruling (e) (the Owner opens a
  sealed frame) has nothing to open here.
- A `board.layout` row and a `board.pin` row GO WITH THEIR READER: both kinds declare `goes_with` the kind
  `people.person` and both keys start with the reader's id, so the erase or the delete of that person or agent takes
  them in the same commit (`owed::a_members_pin_and_layout_row_go_with_the_erase_of_that_member_and_another_readers_stand`).
  The lead's ruling (g) had this as open "until the core gives the reader's own row": the core's `goes_with` gives
  it. Still open: a layout's `WhoFilter::Actor(id)` and the keys a fold keeps open name OTHER rows, which they
  outlive (ids, no content).
- A `board.frame` row GOES WITH ITS READER too (the second mend run): its key starts with the reader's id and the
  kind declares `goes_with` the kind `people.person`. Proved with the body off: after the erase of a member no row
  of the pack's three tables and no lineage row of one holds her id, no stored row holds a word only she was
  served, and the Owner's own frame stands
  (`owed::with_the_body_switched_off_an_erase_of_a_member_takes_every_frame_she_was_served_and_no_row_of_the_packs_holds_her_id`).
- WHAT STILL HOLDS THE ERASED READER'S ID, and is not the pack's to take: Memory's own mark of an erase
  (`memory.mark`) is keyed by the key of each row the erase took, and a key of a pin or a frame starts with the
  reader's id. One mark for each of her rows stays, with her id in its key and no content (need BOARD-N3).
- A DROP LEAVES A LINEAGE ROW: `board.frame.drop` and `board.pin.drop` delete their row, and Memory's lineage row of
  the deleted row stays (measured: two lineage rows of frames and one of a pin before a drop of each, the same
  after). It holds the dropped row's key (the reader's id, the run, the frame's id or the pinned row's key) and the
  keys of its sources: no content. A pack has no move that takes it (need BOARD-N4). Not established: whether such
  a left row goes with the reader's erase.
- The Gate keeps the answer of a write: `board.layout.set` answers a count, `board.pin.put` and `board.pin.drop` the
  pinned row's key, `board.frame.fold` a count, `board.frame.drop` an id and a flag. `board.frame.build` answers the
  frame's text and says `answer_not_kept`; a repeat reads the kept row.
- The keys of rows that were erased can stay in a layout's `keep` list: an id, no content.

## 5. What is NOT done, each with its reason

- The MEMORIES section over `recall.ask` (old: `memories.rs`, `memories_frame.rs`, `memories_projection.rs`,
  `memory_writers.rs`, `explain.rs`, and the server's `memories.rs`, `replay.rs`: 1,583 lines): the pack that ranks has
  published no forms yet. `// NAMES[recall-ranking]` stands where the call goes. Sentences 3 and 9 (first half) wait.
- What changed since the last frame (931 old lines), the self brief with the agent's forks (1,334) and the roster of
  people with the stored `about` line (700): not started. The old "what changed" leans on a connection's read set,
  which is a host's now, and on claims' lifecycle; each is a run of its own.
- THE WORLDS SECTION IS A PART. It is drawn from the sights of the scope the Gate hands the act: a member with Grants
  at two worlds is shown both and counts two (proved in sentence 2's test), and nothing the scope does not hold has a
  line or a count. Left: a world's label is its short id, because no row names a world; the old counts for each world
  (its rows by sort) are not drawn; and the Owner is shown the call's own world alone, because his reach is not a list
  of sights.
- Calling every filler for one frame, and the place where a filler declares its section: G66.
- The route of a frame handed to an agent whose model runs outside: G94. Sentence 8, first half.
- A preview of a long text cell can be up to 15 KiB, far over the default cap of 1,200 tokens: the ladder then
  collapses the section to its counts and the frame says so. The old bound is carried as it was; no new cap is added.
- A count of tokens: the board counts four bytes to a token. The old engine counted with an outside tokenizer; one
  count for every pack is asked of the core (BOARD-N1). The cap holds on the board's count only.
- The push floor for recalled lines (`board.recall.push_floor`): a key of the brief that no code reads until the
  memories section is built, so it is not declared.
- A fold's note is still refused. The reason it was refused is gone (a layout row now goes with its agent's erase,
  the brief's "erased with: the agent"): keeping the note is a small piece for a next run, with its erase proof.
- A fork starts from its parent's LAYOUT (part 12), and from nothing else of it: no frame, no pin, no waiting edit and
  no count of a fold comes along, and the board is still not told which run the parent is (G83, closed for the
  layout only).
- `board.expand` answers the kept line; "in full" beyond the served line needs a row at an earlier version (G28). A pin
  that was served as a passage is opened with all of its row's words as they are NOW (part 13).
- A peek does not show the waiting layout edits; it renders under the layout in force and applies none.
- The frame's id on a step's receipt (G114): the caller keeps the id it is answered.
- The epoch of a frame is a constant: the old counter with a frontier for each owner is gone, and a delta is made
  against the frame the caller names.
- A cursor into a section (`SectionRequest::after`) is in the port's form; no verb of the board hands one in yet.
- THE FOLD WAITS FOR A PERSON (need G10; sentence 6, second half, NOT PASSED). `board.frame.fold` is one-way,
  which is true: it drops lines and keys for good. Its real caller is a pack's own job, and a one-way act of a
  pack's own job does not go on silence: the Gate holds it. Proved as it stands with a stand-in pack whose own job
  calls the fold: nothing is folded, and the Owner has one open ask of the class `checkin.class.reversible_work`.
  WHAT THE OWNER WOULD BE ASKED AT EVERY FOLD: "may the folding pack fold the kept frames of these turns: their
  lines and the keys of what they showed go for good, their hashes stay", once for every epoch that every agent's
  log folds. Until a pack's own one-way work may go under a row of the Owner's, no frame is folded without him.
- A fold by a pack that reads less than the frame's reader is refused by Memory (BOARD-N2).
- WHAT EACH VERB READS OF THE KEPT FRAMES. A frame row's key is the reader, the run, the frame's id and the
  fingerprint of the step's turn (nothing for a step without one); for a frame built in a dispatch child, then `/` and
  the child's run, and an act of that child finds its own frames alone. Read, drop, expand, a repeat of a build and a
  delta's base read the one row under the prefix that ends with the frame's id. `board.frame.fold` names the reader
  (none: the reader the call is for) and the run in `FoldArgs`: it reads the rows under that one prefix and DECODES
  only those whose key names one of the turns. Expand's "an older frame" reads the stamps of one reader's run and
  decodes none; staging a layout reads one reader's frames at the place and decodes the last (in a dispatch child the
  last of that child, elsewhere the last of no child). The rows of a prefix
  still arrive whole (the view's scan hands rows, not keys).
- A FOLDED FRAME IS NOT DROPPED: `board.frame.drop` of it refuses `board.beyond_fold`. The folded row is the step's
  record; with it gone a repeat of the build would build the step again at today's rows.
- CUT UNTIL A CALLER EXISTS (the lead's ruling on the second reading), each with the old code a later run brings
  back: the turn opener and its grammar text (`crates/oneiron/src/context_board/turn_opener.rs`, all 119 lines; its
  text for models named verbs of the old engine, and the crate `chrono` left with it); the reader's side of a delta,
  the state a reader holds and what applying a frame did (`crates/oneiron/src/context_board/stream/frames.rs`, the
  `apply` at line 72 and its two types); the filter of a section's rows by key (`frame.rs`, `narrowed` at line 469:
  a layout's filter is handed to the section's filler instead).
- NOT CUT, and why: `Section::with_hint_rows`, `with_held_rows` and `from_guest` are the only setters of three
  fields that the ladder's hints step (a step of `board.collapse_order`'s default), the cut below the floors and the
  order of guest sections read; cutting the setters alone leaves those branches dead, and cutting the branches
  changes rules of the ported renderer and a Setting's default. The one-part `render` is the entry of twelve of the
  renderer's tests. Each is a cut for the run that decides the hints, the pin-held rows and the guest vault's
  sections (old `frame.rs` lines 380 to 470).
- `board.budget.section` defaults to an empty map, which IS today's shares: the old code names no share for a section
  until an agent's own layout sets one (`crates/oneiron/src/context_board/layout.rs`, `share_tok` answers none).
- `board.outside_text.fenced_as_data`, the RISKY key, is set at the vault only (the brief: vault, agent, source): no
  code reads it at another place yet.
- Waiting layout edits apply at the first keeping build of a turn other than the one they were staged in; a keeping
  build that names NO turn applies them too (a caller with no turns has no "next turn" to wait for).
- A limit of the core this pack meets: a frame that shows a row and a second row derived from an OLDER version of
  that row is read by nobody after it is kept (the core's own note on derived rows); its read answers
  `board.frame_gone`.

## 6. The names other packs lean on

All in `src/lib.rs` (names) and `src/forms.rs` (forms, postcard, fields in the order written):
- the port `board.section`, operation `board.section.fill`: `SectionRequest`, `SectionAnswer`, `TypedRow`, `Cell`,
  `CellValue`, `Count`, `SectionLayoutState`, `WhoFilter`;
- the verbs `board.frame.build`, `board.frame.peek` (`BuildArgs` to `Frame`), `board.frame.read`, `board.frame.drop`
  (`FrameRef { run, frame }`: CHANGED in the mend run, the run comes first), `board.expand` (`ExpandArgs { run, frame,
  row }`: CHANGED the same way), `board.frame.fold` (`FoldArgs { reader: Option<Id>, run, turns }` to `Folded`: CHANGED in the second mend run, it
  names the reader, none for the reader the call is for, and the run; the pack that folds the log calls it under its own Grant),
  `board.layout.set` (`LayoutEdits`), `board.pin.put`, `board.pin.drop`;
- the kinds `board.frame`, `board.layout`, `board.pin`; the receipt word `board.none` (an empty build's receipt
  ends in it), the error words `board.frame_gone`,
  `board.source_hidden`, `board.stale_frame`, `board.beyond_fold`, `board.layout_refused`.

## 7. Requests to the core

Known by their ids (not filed again): G66, G94, G28, G161, G83, G114, G82, and G10 (a pack's own one-way work without
an ask: sentence 6, second half). The brief's two unnamed
needs are met by the core as it stands: a table row names its sources, and a key carries its mark. Filed in
`CORE-CHANGE-REQUESTS.md`: BOARD-N1 (a count of tokens), BOARD-N2 (a fold by a narrower reader), BOARD-N3 (the
mark of an erase keeps the erased reader's id), BOARD-N4 (a delete of a table row leaves its lineage row).

## 8. Points (`id | kind | weight | one line`)

board-1 | CONTRACT-GAP | medium | A body cannot ask whether a verb is declared by another pack: the check of a filler's verbs stops at the pack's name.
board-2 | SILENT | medium | A kept frame is found by reader, run and step, all read from the input until the context names the run and the step (G83). In a dispatch child also by the child, which the Gate proves (part 12).
board-3 | SILENT | light | A repeat of a build answers the kept frame only while today's view still gives its row; a reader who lost a source builds a new frame.
board-4 | DOCS-DIFFER | light | The brief has every verb read its place from the input; the verbs act at the call's place, which is where the Gate judged the act.
board-6 | CONTRACT-GAP | medium | "One's own frames" is the frame row's key (it starts with the reader the call is for) on read, drop, expand and a repeat, until a power can be bound to the rows the caller made (G82).
board-7 | MENDED | light | A build declares `board.frame.drop` as its undo, and the drop now takes back both: the frame row, and the layout edits that build made the layout in force (they wait again), unless a later build applied more. The layout is taken back at the frame row's own place, also when the drop is called at a wider one.
board-8 | MENDED | medium | The receipt word `board.none` is declared and said: an empty build's receipt ends in it (`Answer::ending_in`), beside the flag `Frame::none` of the answer.
board-5 | TYPE-GAP | light | The writer of a frame or a pin is told to Memory as an agent, whoever calls: a body cannot tell a person from an agent and must not try.

## 9. The mend run after the second reading

What changed, by the reading's lines: the part is in a frame's id and a frame row's key is its reader, its run and
its id (one get for read, drop, expand and a repeat; `FrameRef` and `ExpandArgs` name the run); a repeat for a folded
step refuses `board.beyond_fold`; a fold drops the served keys, the text and the cut; the drop is the build's true
undo; a long text cell is a preview and a row over the ceiling gives its section's counts; an empty build's receipt
ends in `board.none`; the legend says "a row names its own verbs"; the turn opener, `chrono`, the applied state and
`Section::narrowed` are cut. Tests: sentence 6 is two tests named as what happens, and its fold half runs on the path
of a pack's own job (held today: G10); the audience test builds as a member shown two worlds; sentence 8 proves the
mark; sentence 9 compares every stored row outside the pack's tables (the Gate's record of acts and the lineage rows
of the pack's own rows apart).

## 10. The second mend run (after the second reading of the mended pack)

Short, and it brings nothing new. A kept frame goes with its reader's erase (part 4). The notes now say what a fold
leaves on Memory's side: the folded row's lineage still names every served row, so their erase still takes it
(part 4; since the third mend run the fold's put names them, part 11). Sentence 9's test reads the fold's own effect from the stored row, on the path where the fold runs; the
fold by a pack's own job stays NOT PASSED with G10 (part 1). A frame row's key ends with its turn and `FoldArgs`
names the reader and the run: the fold reads one reader's run and decodes only the frames of the named turns
(part 5). A drop of a folded frame is refused. Two things found on the way are the core's: BOARD-N3 and BOARD-N4
(part 4). NOT DONE of the reading's LOW lines: the preview of a cell that is mostly quotes (`text_leaf`), the
class named by the hold's ask, the ceiling of waiting edits after a take-back, and the four items reached by tests
only (`with_hint_rows`, `with_held_rows`, `from_guest`, the one-part `render`).

## 11. The third mend run (a put again replaces its sources, need CHID-N8 of the core)

Short. Under the core's rule that a put again of a plain row REPLACES the sources it had, the fold's put of a frame
row named only the turn, and the erase of a row the frame was served no longer took the folded row (the fold's test,
left 1, right 0). The fold's put now names every row the build was served and the turn (`kept::sources`, taken from
the frame as built), as the first put does: the folded row holds their summary (the hash and the token counts). No
assert of the test changed. Every other row the pack writes more than once was checked: a repeat of a build writes
nothing (one row stands for each part of a step); a pin put again at its key names its one row every time; a
`board.layout` row is put plainly, names no source and holds no word of content (keys, shares, counts, state tokens),
so no put again of it drops one.

## 12. The layout of a dispatch child (closes G83 for the layout)

- WHAT A CHILD STARTS WITH. When `dispatch.spawn` opens a child the Gate binds one start to it, in the commit that opens
  it: the layout APPLIED at that place, at that moment, for whoever opened it. Opened from inside a child that is that
  child's own applied layout, or its own start when it has applied none; opened by anyone else it is their ordinary
  layout there; with neither it is the Owner's default (`board.layout.default`) as it stood. Shares, folds, the rows a
  fold keeps open and filters come along; a fold's counts do not (`Layout::fork_seed`), so a fold shows no "since"
  until an edit of the child's own applies. The Gate copies no fold's note either: no stored layout holds one today
  (part 4), and one is its writer's own words. A repeated spawn binds nothing again.
- WHO THE CHILD IS comes from the Gate (`CoreCalls::child_layout`, answered to the board alone, from the run the act
  was proved to be made in), never from `BuildArgs::run`, which stays the caller's own word.
- A LAYOUT OF ITS OWN. A child's `board.layout` row is keyed by its agent, the place and the child's run
  (`core_pack_api::body::board_layout_key`, one function for the Gate that reads the row and the board that writes
  it). Staging, rendering, applying, the turn an edit waits for, and the drop of a build all use that key. A session
  that is no child keeps the key it had. Nothing is written until the child stages an edit: a peek writes no row.
- OTHER WORK that an act of a child starts is a run of its own and no child: the board gives an act made there the
  ordinary layout of the one it is for, and a child opened from there starts on its starter's ordinary layout.
- THE OWNER'S OVERRIDE is not in a start: it is laid over every render as before, and comes and goes for a child too.
- WITH NO BOARD in force when the child is opened nothing is bound and the spawn goes on. Such a child, a child that was
  open before this change, and a child that is shown the board at ANOTHER place than it was opened at have the
  Owner's default in force there, and lay their own edits over it.
- A row a fold keeps open goes along by key and is named to a section's filler only when the child's own view gives it.
- The tests are `tests/fork_layout.rs`: children opened by the real `dispatch.spawn`, in a real vault, with a stand-in seat.
## 13. What a pin shows

A person pins a note so that the agent sees the note.
- THE LINE is `<handle> text="<the row's words>" reason="<why it was pinned>"`. The words are read at the build through
  the reader's own view, as every served row is: the text of a record, a message or a turn, the predicate and the value
  of a claim, the label of an entity and after it the document. A link and a row of a pack's own table have no words the
  board can read: a pin on one keeps the line without them. The words are a stranger's: one quoted leaf on one physical
  line, escaped inside the fence. A line break in a note is a space in its line. A frame made at a room's place has only
  what everyone in the room may read, the Gate's rule for an audience: there a pin on another row has no line, for the
  one who pinned it too.
- HOW MANY WORDS is the Setting `board.pins.text_bytes`, in bytes, at the vault, a project or a person. Nobody has set
  it: all of them. 0: none are read, and the frame is byte for byte the one there was before pins had words
  (`pins::how_many_words_a_pin_shows_is_set_at_a_vault_a_project_or_a_person_and_0_shows_none`).
- WORDS THAT ARE MORE THAN THE CAP. The words are of the pinned floor, so every other section collapses and is cut before
  a word of a pin is. Where the floor is over the cap still, the longest words are cut to one length, the greatest that
  fits; words no longer than that stay whole, and no pin loses its line (`pin_lines::shorten` and its property
  `the_longest_words_of_the_pins_give_way_and_no_more_of_them_than_must`). With no room for a word the lines are those
  of 0 and the floor is over the cap, as it could be before. The render runs again with the shorter lines; the line that
  names the cut is counted in it, so up to some 40 tokens can be left over when a shorter one takes its place.
- THE FRAME NAMES IT: `cut: 2 texts of pins shortened` in the text, and in the typed cut the number under `pins` in
  `rows_cut`, where no pin's row is ever counted for being cut (the form is as it was). What the reader's own Setting
  leaves out is no cut and is not named: the line ends in `…`.
- THE ROW CEILING (16 KiB) holds for a pin's line as for any row. A longer text is a passage, and named as shortened.
- A PASSAGE OPENS by the handle at the head of its line. The typed line offers `board.expand`, which answers the pin with
  all the words as they are now. The text does not name that verb: a window is made of a peek, which keeps no frame that
  a line could be opened of.
- THE FINGERPRINT and `rendered_tokens` are of the text, the words of the pins in it: an edit of a pinned row gives
  another at the next build. An edit behind the end of a passage changes no word that is served, and the fingerprint is
  the same.
- WHAT AN ERASE TAKES. The frame row names the pinned row. The words of a page can come from more: an edit of its
  document names the rows IT was written from, and the page's row does not. So the frame names each such edit too, and
  goes with the erase of what it was written from
  (`pins::an_edit_of_a_pinned_page_gives_another_fingerprint_and_its_words_go_with_what_they_came_from`).
- LIMITS. An edit with sources that an Engine from before text operations stored cannot be named by a body (need
  DOCED-OP-SOURCES): an erase of its source takes the edit, and a frame kept with its words stays. The last limit of
  part 5 holds for the edits that are named: a frame that shows a row, and a page with an edit written from an OLDER
  state of that row, is read by nobody after it is kept. A row that its reader pinned and a room pinned too has a line,
  with its words, for each. A pins block with a size of its own takes nothing from a pin's line, as before.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. The original room-pin read break was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A room pin is shown only while the reader's view gives its pinned row; a pin of a row the reader may not read is left out whole. Guard: `tests/board_room_pin_put.rs::a_pin_of_a_row_the_reader_may_not_read_is_left_out_whole`. Break: in `src/body/pins.rs`, `read_room`, `.filter(|pin| pin.room == args.room && call.view.get(&pin.row).is_some())` becomes `.filter(|pin| pin.room == args.room)`.
- **read/write beyond grant**: A managers-only room refuses an ordinary member’s shared pin edit even via an agent. Guard: `tests/board/main.rs::board_room_pin_policy::managers_restrict_only_their_room_and_only_shared_pins`. Break: in `src/body/pins.rs`, `room_pin_editor`, `if member.policy(call)?.managers_only {` becomes `if false && member.policy(call)?.managers_only {`.
- **read/write beyond grant**: Room membership does not authorize dropping a shared pin from a wider place. Guard: `tests/board/main.rs::board_room_pin_drop::a_member_at_the_wrong_place_or_no_longer_in_the_room_cannot_drop_a_pin`. Break: in `src/body/pins.rs`, `room_member`, `.find(|r| r.room == room && r.place == call.cx.place)` becomes `.find(|r| r.room == room)`.
