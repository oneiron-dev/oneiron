# Notes of the context board (`pack-context-board`, pack name `board`)

THE THREE NUMBERS, on the builders' machine while other builds ran (`tools/crate_seconds.sh pack-context-board`,
three times): `cargo check -p pack-context-board` after a one-line edit 0.98, 0.98 and 1.07 s; `cargo test -p
pack-context-board` 5.4, 5.9 and 6.5 s (54 tests: 33 unit tests and properties, 21 through the base host; measured with
53); lines of Rust 3,867 (2,631 of code, 1,236 of tests).

First build, first run. What it is: the pack builds what an agent sees of the vault's present state before a model
call (typed lines in sections, and their rendered text), and keeps a record of that frame. It names `core-pack-api` and
no other crate of the core.

## 1. The gate, sentence by sentence (the pack brief, section 6)

| # | Sentence (short) | State | Test, or the need |
| --- | --- | --- | --- |
| 1 | A build of the state part returns typed sections and their text, makes no ranked search, keeps its row before the model call; nothing to read gives `board.none` and no row | PASSED | `gate::a_build_of_the_state_part_returns_typed_sections_and_their_text_and_keeps_its_row_and_a_caller_with_nothing_to_read_gets_board_none_and_no_row`. The place is a world (a room is another pack's row); the pack calls no ranked search anywhere yet; `board.none` is the flag `Frame::none` of the answer (see board-8) |
| 2 | Two readers with different Grants at one place: no line, label or count from a world only the other may read | PASSED | `gate::two_readers_with_different_grants_at_one_place_get_no_line_no_label_and_no_count_from_a_world_only_the_other_may_read` (each first sees her own world's pinned row; and the other's kept frame reads as gone) |
| 3 | The query part renders the reply of the ranked search with the stamp the core holds; a fake heading or a closing fence changes no structure | NOT PASSED | waits for the pack that ranks (no forms published). The second half is proved for a row of another pack's section: `gate::a_row_whose_text_holds_a_fake_heading_a_closing_fence_or_a_new_line_changes_no_structure_of_the_frame` |
| 4 | With the total at 200 the frame fits: rows below each pinned floor are cut, last rendered first, no pinned row is cut, the frame names the cut, no frame is refused | PASSED | `gate::with_the_total_budget_at_200_the_frame_fits_rows_below_the_pinned_floor_are_cut_last_rendered_first_no_pinned_row_is_cut_the_frame_names_the_cut_and_no_frame_is_refused`. On the board's own count of tokens: BOARD-N1 is filed |
| 5 | After a close, a reopen and a tick a read of an earlier step returns the same lines at the served versions; a repeat returns the first frame; one row for each step | PASSED | `gate::after_a_close_a_reopen_and_a_tick_a_read_of_an_earlier_step_returns_the_same_lines_and_a_repeat_returns_the_first_frame_and_one_row_stands_for_each_step`. The lines are kept as the bytes served; a source EDITED since is G28 |
| 6 | An erase of one source seals the frame row in the same commit and the read refuses the whole frame; after a fold the read refuses with `board.beyond_fold` | PASSED | `gate::an_erase_of_one_source_takes_the_frame_row_with_it_and_the_read_refuses_the_whole_frame_and_after_a_fold_the_read_refuses_with_board_beyond_fold`. The core TAKES a row that names an erased source; it does not seal it: the read answers `board.frame_gone` |
| 7 | A staged layout edit applies on the first keeping build of the next turn; a peek writes no row and applies none; an absent or refused filler leaves its section out | PASSED | `gate::a_staged_layout_edit_applies_on_the_first_keeping_build_of_the_next_turn_a_peek_writes_no_row_and_applies_none_and_an_absent_or_refused_filler_leaves_its_section_out` |
| 8 | A frame for an agent whose model runs outside holds no row its route does not admit; the fence's key is changed by the Owner only and the change stands in the list of changes | NOT PASSED | G94 (the route). The second half is proved: `owed::the_fence_of_outside_text_is_changed_by_the_owner_only_and_the_change_stands_in_a_stored_row` |
| 9 | A build whose ranked search would need a paid stage with an ask is still built, nothing spent; a drop, a fold and a pin dropped change rows of the pack's three kinds only | NOT PASSED | the first half waits for the pack that ranks. The second half is proved: `gate::a_drop_a_fold_and_a_pin_dropped_change_rows_of_the_packs_three_kinds_only` |

The four every pack owes: installed and used with no step by hand, and once after a close, a reopen and a tick
(`owed::the_pack_is_installed_...`, `owed::after_a_close_a_reopen_and_a_tick_...`); a second reader who must not see
(`owed::a_reader_without_the_power_and_a_member_of_another_place_...`, `owed::a_member_pins_at_one_place_...`); an
erase that reaches everything with the body switched off (`owed::with_the_body_switched_off_an_erase_of_a_source_...`).
Other doors proved through the base host: the query part in a part of its own, the delta and the expand, the check of
a filler's verbs, the Owner's two layouts, the ceilings of what a caller hands in, and a frame built for an audience
(a turn that is spoken: `board.frame.build` and `board.frame.peek` show to the people and contacts the frame of the
call names, and hold no row one of them may not read).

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
  cells and 8 verbs; a label is a token; a verb sits under the filler's own pack name; a rendered line is under the
  row ceiling; an answer is at most 1 MiB. One broken rule leaves the whole section out, and the frame says which.
  That a verb is DECLARED by the filler is not checked: the catalogue is not open to a body (part of G66).
- Each typed row is read again through the board's own view of the caller's act: a row that view does not give has no
  line, and the version served is the core's, never a cell's. A filler whose rows sit in a plain table of its own
  must declare a reader rule on that kind, or the board is given none of them.
- A filler that is absent, switched off, held or refusing leaves its section out; the frame is still built.

## 3. What is built, against the old lines it stands for

Old paths are in the old repository at commit fc850abbb26; lines are `wc -l`.

| New file | Lines | Old code it stands for | Old lines | Mark |
| --- | --- | --- | --- | --- |
| `src/frame.rs` | 740 | `crates/oneiron/src/context_board/frame.rs` without the tasks section's assembly; the one-line fence of `mod.rs`; the quoted leaf of `plugin/render.rs` | 1,098 | PORT (a second builder's, merged) |
| `src/layout.rs` | 354 | `crates/oneiron/src/context_board/layout.rs`, `crates/oneiron-verb-wire/src/context_board/layout.rs` | 627 | PORT |
| `src/delta.rs` | 112 | `crates/oneiron/src/context_board/stream/frames.rs` without the carrier's buffer (a host's) | 188 | PORT |
| `src/turn_opener.rs` | 85 | `crates/oneiron/src/context_board/turn_opener.rs` | 119 | PORT |
| `src/body/assembly.rs` | 361 | the assembly of a frame for a turn (`crates/oneiron-server/src/api/context_board/board.rs`, `split.rs`, `standing.rs`, `session.rs`, `source_rows.rs`: the state part first, then the query part); the worlds section (`context_board/worlds.rs`); the check of a filler's rows (`plugin/validate.rs`, `plugin/manifest.rs`, `plugin/render.rs`) | 1,445 + 245 + 725 | PORT in part, REWRITE |
| `src/body/kept.rs` | 139 | the kept frame and its replay (`context_board/history/`, `api/context_board/history.rs`, `chat_emit.rs`) | 2,946 | REWRITE |
| `src/body/layout_rows.rs` | 112 | the layout's rows (`context_board/layout_store.rs`, `api/context_board/layout.rs`) | 579 | REWRITE |
| `src/body/pins.rs` | 55 | pins (`context_board/memory_pins.rs`) | 349 | PORT in part |
| `src/lib.rs`, `src/declaration.rs`, `src/forms.rs`, `src/body/mod.rs` | 673 | the declaration (`context_board/setting_keys.rs`, `tables.rs`) | 179 | REWRITE |

Lines of Rust: 2,631 of code and 1,236 of tests (599 of unit tests and properties, 637 through the base host). The
old lines the built pieces stand for: about 8,500, of which the kept frame's 2,946 and the port's check's 725 are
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
- The cap no longer refuses a frame and no caller raises it: the smaller of `board.budget.total` and the caller's own
  cap holds. The old forceful override is the Owner's Setting now.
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

Ported and not yet called by the body: `Section::with_hint_rows`, `with_held_rows`, `from_guest` and `narrowed`
(the sections that use them, the memories of a guest vault and the hints of found skills, are not built), and the
whole of `src/turn_opener.rs` (the caller that closes a turn's log is another pack's).

## 4. What stays after an erase, and why

- A `board.pin` row names the pinned row as its source, and a `board.frame` row names EVERY row its build was served
  (shown in the end, or folded, collapsed or cut) and the step's turn, by Memory's move for a table row with sources.
  An erase of any one source takes the row in the same commit, with the served lines and the pin's reason. Proved for
  both, with the body switched off, by a scan of every stored row for the note's words and the pin's reason.
- A `board.layout` row is reached by NO erase. It holds shares, section keys, state tokens (short lower-case tokens)
  and the keys of the rows a fold keeps open: no word of content. A fold's NOTE is the agent's own words, so it is
  refused until a layout row can go with its agent (see part 5).
- After a fold a frame row keeps the fingerprint of the rendered text and no line. It keeps the keys of the rows it
  was served (keys, no content) and still names them as its sources, so it goes with an erase of any of them.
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
- A count of tokens: the board counts four bytes to a token. The old engine counted with an outside tokenizer; one
  count for every pack is asked of the core (BOARD-N1). The cap holds on the board's count only.
- The push floor for recalled lines (`board.recall.push_floor`): a key of the brief that no code reads until the
  memories section is built, so it is not declared.
- A fold's note; and a layout row that goes with its agent on an erase (the brief's "erased with: the agent"): a pack
  cannot name a person's row of People as a source.
- A fork that starts from its parent's layout: the board is not told a run's parent (G83).
- `board.expand` answers the kept line; "in full" beyond the served line needs a row at an earlier version (G28).
- A peek does not show the waiting layout edits; it renders under the layout in force and applies none.
- The frame's id on a step's receipt (G114): the caller keeps the id it is answered.
- The epoch of a frame is a constant: the old counter with a frontier for each owner is gone, and a delta is made
  against the frame the caller names.
- A cursor into a section (`SectionRequest::after`) is in the port's form; no verb of the board hands one in yet.
- A fold by a pack that reads less than the frame's reader is refused by Memory (BOARD-N2). `board.frame.fold` and
  `board.frame.drop` are one-way, which is true, so a fold that another pack's work owes waits for a person unless a
  row of the Owner's says otherwise.
- A limit of the core this pack meets: a frame that shows a row and a second row derived from an OLDER version of
  that row is read by nobody after it is kept (the core's own note on derived rows); its read answers
  `board.frame_gone`.
- Every scan of kept frames (a fold, an expand, staging a layout) reads the frames of the call's place whole: fine for
  a room's turns, and a number to measure after the move.

## 6. The names other packs lean on

All in `src/lib.rs` (names) and `src/forms.rs` (forms, postcard, fields in the order written):
- the port `board.section`, operation `board.section.fill`: `SectionRequest`, `SectionAnswer`, `TypedRow`, `Cell`,
  `CellValue`, `Count`, `SectionLayoutState`, `WhoFilter`;
- the verbs `board.frame.build`, `board.frame.peek` (`BuildArgs` to `Frame`), `board.frame.read`, `board.frame.drop`
  (`FrameRef`), `board.frame.fold` (`FoldArgs` to `Folded`; the pack that folds the log calls it under its own Grant),
  `board.expand`, `board.layout.set` (`LayoutEdits`), `board.pin.put`, `board.pin.drop`;
- the kinds `board.frame`, `board.layout`, `board.pin`; the words `board.none`, `board.frame_gone`,
  `board.source_hidden`, `board.stale_frame`, `board.beyond_fold`, `board.layout_refused`.

## 7. Requests to the core

Known by their ids from the brief (not filed again): G66, G94, G28, G161, G83, G114, G82. The brief's two unnamed
needs are met by the core as it stands: a table row names its sources, and a key carries its mark. Filed in
`CORE-CHANGE-REQUESTS.md`: BOARD-N1 (a count of tokens), BOARD-N2 (a fold by a narrower reader).

## 8. Points (`id | kind | weight | one line`)

board-1 | CONTRACT-GAP | medium | A body cannot ask whether a verb is declared by another pack: the check of a filler's verbs stops at the pack's name.
board-2 | SILENT | medium | A kept frame is found by reader, run and step, all read from the input until the context names the run and the step (G83).
board-3 | SILENT | light | A repeat of a build answers the kept frame only while today's view still gives its row; a reader who lost a source builds a new frame.
board-4 | DOCS-DIFFER | light | The brief has every verb read its place from the input; the verbs act at the call's place, which is where the Gate judged the act.
board-6 | CONTRACT-GAP | medium | "One's own frames" is a cut of the body's (the reader a frame was built for) on read, drop and expand, until a power can be bound to the rows the caller made (G82).
board-7 | SILENT | light | A build declares `board.frame.drop` as its undo: the drop takes the frame row back, and not the waiting layout edits that the build made the layout in force.
board-8 | CONTRACT-GAP | medium | The receipt word `board.none` is declared and said only as `Frame::none` in the answer: a body has no way to put a word on its act's receipt.
board-5 | TYPE-GAP | light | The writer of a frame or a pin is told to Memory as an agent, whoever calls: a body cannot tell a person from an agent and must not try.
