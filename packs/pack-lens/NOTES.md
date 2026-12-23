# pack-lens: notes of the first build

`cargo check -p pack-lens` after a one-line edit: 1.03 to 1.47 s (eight runs of `tools/crate_seconds.sh pack-lens`, each the median of three; the budget is 10 s). `cargo test -p pack-lens`: 3.8 to 9.1 s for 137 tests (118 in the crate, 19 through the base host; the 9.1 s with a load of 58 on the machine). Lines of Rust:
14,098, of which 10,129 are code (the wire 8,314, the rest of the pack 1,815) and 3,969 tests (as `tools/check_budget.py` counts them). Measured on the builders' machine with four jobs, while other builds ran.

Views described as data: a tree of atoms from a closed set, the read verbs it names with their arguments, and the
references that tie an atom to a row. The wire (`src/wire/`) is the old lens wire, JSON as before; the body
(`src/body/`) is new and small: a rendering is not held in a process, a row is never in a tree, and every read a
view names is called through the Gate as the viewer.

## The gate, sentence by sentence

Tests are in `tests/lens/` (one binary, through the base host in a rooted vault) unless a path says otherwise.

| # | Sentence | Result | Test, or the request that blocks it |
| --- | --- | --- | --- |
| 1 | One built-in lens over two read verbs, rendered for two viewers: each sees only their own rows, the counts differ, and no row id comes from the tree | NOT PASSED: LENS-N1, LENS-N2 | Built and proved for a PROPOSED lens over two of the core's Memory reads: `render::one_lens_over_two_read_verbs_rendered_for_two_viewers_shows_each_only_their_own_rows_the_counts_differ_and_no_row_id_comes_from_the_tree`. A built-in file cannot spell a core read's arguments (LENS-N2); a read verb of another pack is refused for the pack on the way (LENS-N1) |
| 2 | `lens.action.resolve` answers one verb call for a button; the host makes it as the clicker; a clicker whose Grant lacks that verb is refused by the Gate although the card showed the button | PASSED | `render::lens_action_resolve_answers_one_verb_call_for_a_button_and_a_clicker_whose_grant_lacks_that_verb_is_refused_by_the_gate_although_the_card_showed_the_button` |
| 3 | Two trees with another layout and the same reads have the same fingerprint; the same read verb with another filter gives another; a tree with an unknown atom is refused with `lens.unknown_atom` | PASSED | `versions::two_trees_with_another_layout_and_the_same_reads_have_the_same_fingerprint_another_filter_gives_another_and_an_unknown_atom_is_refused`; as a property: `tests::file::the_fingerprint_of_the_reads_does_not_change_with_the_layout` |
| 4 | A card emitted in parts and drawn for a host that lacks one component shows that atom's fallback text; after a close, a reopen and a tick, a card whose agent's try ended before the last part reads as archived | first part PASSED; second part NOT PASSED: G42 | `cards::a_card_emitted_in_parts_and_drawn_for_a_host_that_lacks_one_component_shows_that_atoms_fallback_text`. Nothing tells this pack that an agent's try ended, and it adds no expiry of its own |
| 5 | A slot with no filler of `lens.live` draws the file its pack shipped | PASSED for a slot of this pack's own; another pack's file: G14 | `render::a_slot_with_no_filler_of_lens_live_draws_the_file_its_pack_shipped`; with a filler: `render::a_slot_whose_filler_of_lens_live_names_a_version_draws_that_version_and_a_version_of_another_slot_is_not_drawn` |
| 6 | A reference made by one reader and resolved by a second reader who may not read the row answers `lens.not_visible`, the same as for a missing row; after the text changed it answers `lens.stale_ref` | PASSED | `references::a_reader_who_holds_the_verb_at_the_rows_place_and_is_not_shown_the_row_is_answered_as_for_a_missing_row` (the side that matters: he holds the verb at the row's place; the row is sealed), `references::a_reference_made_by_one_reader_and_resolved_by_a_second_who_may_not_read_the_row_answers_not_visible_as_for_a_missing_row`, `references::a_reference_answers_stale_ref_after_the_text_changed` |
| 7 | Erasing a turn removes its cards; when a pack's rows go, the versions made for its slots go; a withdrawn version is archived and can be read by its id | first part PASSED; second part NOT PASSED: LENS-N3; third part NOT PASSED: LENS-N5 | `cards::erasing_a_turn_removes_its_cards`; the withdrawal as far as it holds: `versions::a_withdrawn_version_is_archived_it_is_listed_and_drawn_no_more_and_its_rows_are_kept` |
| 8 | A secret leaving: a tree whose leaf holds an address is refused and names `lens.refuse_addresses_in_leaves`; a Member cannot switch the key; and a lens that names a reveal verb shows nothing to a viewer whose Grant lacks that verb | first and second part PASSED; third part NOT PASSED: LENS-N1 | `versions::a_tree_whose_leaf_holds_an_address_is_refused_and_names_the_setting_and_a_member_cannot_switch_the_key`; as a property: `tests::file::a_leaf_with_an_address_is_refused_only_while_the_guard_is_on`. With the guard OFF the form itself still takes no address in a media atom: `tests::file::a_media_atom_holds_a_handle_of_the_vault_and_no_address_even_with_the_guard_off`, `tests::file::a_media_handle_shaped_as_an_address_is_never_taken`. The third part cannot be proved on the side that matters: the only reads a rendering carries today are under Memory's read power, and a viewer without that power is shown no version to draw |

A Setting is read at every door, not only declared: `versions::a_stored_version_is_held_to_the_bound_in_force_at_each_drawing_and_the_refusal_names_the_setting`, `versions::the_versions_of_a_slot_are_listed_newest_first_in_pages_that_follow_one_another` (`lens.list.page_max`).

The four every pack owes: installed and used with no step by hand (every test: the core's install verb and a
tick); a close, a reopen and a tick with the same result once
(`versions::after_a_close_a_reopen_and_a_tick_a_version_is_there_once_with_the_same_fingerprint`, and the card
test above); a second reader who must not see (`references::...not_visible...`,
`cards::a_reader_who_is_not_shown_the_turn_is_not_shown_its_card`: each time a member who holds the verb in the
same place and is not shown the row, and a person of another place who holds no power here); an erase that reaches everything with the body switched off
(`versions::an_erase_of_a_version_leaves_none_of_its_words_in_any_stored_row_with_the_packs_body_switched_off`).

## Requests to the core

Filed in `CORE-CHANGE-REQUESTS.md`: LENS-N1 (an inner READ judged as its first caller alone, refused unless the
verb is declared a read), LENS-N2 (the forms of the core's Memory reads as values of the contract), LENS-N3 (a body
told when another pack's rows go), LENS-N4 (Memory's moves for a document of the form `Tree`), LENS-N5 (an archived
row of a pack's own kind read by its key), LENS-N6 (the context says whether a person is a human or an agent),
LENS-N7 (a body can ask whether an act was applied), LENS-N8 (a position in a document that survives edits
elsewhere). Known by their ids from the brief: G69 (a declared form as data: needed
to bind a row of a read's answer to an atom and to an action's input), G14 (a file another pack declared, read by
its kind), G15 (the core's read verbs for the run tree, receipts and the signed log), G42 (an act that stays open
while parts pass), G163 (cancel and pause of a tree of runs).

## How a view reads

- `lens.render` calls every read verb the file names with `core.call_verb`, in an act of the viewer's: the Gate
  judges each inner read under the viewer's Grant AND under every pack on the way. So this pack asks ONE power for
  itself, Memory's read: a rendering then carries the core's Memory reads, never wider than the viewer. A read verb
  under another power is refused for every viewer until LENS-N1 lands; `ReadAnswer.refused` says the word.
- A pack's body cannot tell a read verb from a write. A file that named a write verb under Memory's read power
  would have it called at every drawing, as the viewer. No verb of the core is such a verb today; LENS-N1 closes
  it for good ("refused unless declared a read").
- The answer of a read is handed to the host in that verb's own output form, by handle. Binding a row of it into
  an atom needs the form as data (G69); the tree therefore holds handles only.
- The default view is composed from what the act's own view gives at the place of the call (the caller's own
  reads), in steps of `lens.default.read_step` keys; each atom that shows a row carries a reference made from it.

## From the old code

Old paths are those of the old repository; lines by `wc -l`.

| Piece | Mark | Old lines | New file(s) | New lines |
| --- | --- | --- | --- | --- |
| The leaves, tokens and validators | PORT | 3,694 | `wire/atom/{atom_scalars,atom_leaves,atom_node}.rs`, `wire/{validate,wire_ids}.rs`, `wire/generated_ui/{genui_expr,genui_state,genui_catalog,genui_envelope}.rs` | 3,774 |
| Render validation, cards, streams and patches | PORT | 2,552 | `wire/generated_ui/{genui_render,genui_card,genui_decode,genui_stream,genui_json_patch,genui_app_catalog}.rs`, `error.rs` | 2,594 |
| The fingerprint and its diff | PORT | 524 | `wire/generated_ui/genui_fingerprint.rs` | 592 |
| The atoms' enum, the control family (the healing of a cut card is not kept: no code called it) | COPY | 1,051 | `wire/atom/atom_enum.rs`, `wire/self_ui.rs` | 851 |
| The module files and the serde helper | COPY | 128 | the three `mod.rs`, `wire/wire_limits.rs` | 128 |
| The bounds as one value (three constants of the old wire) | new | 0 | `wire/bounds.rs` | 198 |
| The binding of an atom to a row, and of an action to those rows | PORT, in part | 2,184 | `body/render.rs`, `file.rs` | 457 |
| References, selections and the inspector's locator | PORT, in part | 1,079 | `body/refs.rs` | 86 |
| The default view | PORT | 523 | `body/default_view.rs` | 93 |
| Export | PORT | 151 | `body/versions.rs` (its last verb) | (in the next row) |
| The declaration and a version as a frozen tree | REWRITE | 1,325 | `lib.rs`, `declaration.rs`, `forms.rs`, `body.rs`, `body/versions.rs` | 930 |
| A card and its states | REWRITE | 80 | `body/cards.rs` | 201 |
| A lens that ships with a pack | REWRITE, in part | 578 | `builtin.rs` | 39 |
| The built-in views as lens files | REWRITE, not built | 2,660 | (waits: LENS-N2, G15) | 0 |
| The four card files for the core's own asks | REWRITE, not built | 1,219 | (waits: LENS-N2, G69) | 0 |
| The renderer to HTML, the erase plumbing, the maps of renderings held by a server | DROP | 935 | none: a host draws; `erased_with` and the turn as a card's source; a reference is a value worked out again | 0 |

Code: 10,129 lines for 13,869 old lines of the pieces that are built (the two rows not built and the dropped
files left out). The ported wire is 3 per cent larger than the old one (6,960 lines for 6,770): each port gained
its ceilings and the newtype names of the bounds, and lost its schema derives. The old tests (4,909 lines of
cases) are 3,969 lines here.

## What stays after an erase, and why

- Nothing of a version: its entity, its document's edits, its index entries, lineage and archive mark are
  Memory's rows and go with the entity (proved by a scan of every stored row, with the body switched off).
- Nothing of a card: every row of `lens.card` names its turn as its source and goes with it (proved by the same
  scan). A card's rows hold the card's words; they are reached by no other erase than the turn's.
- This pack keeps no other row. A reference is a value in the caller's hands: it holds a row's key and a pin,
  none of the words.
- The Gate's own rows (receipts, kept calls) are the core's.

## What is NOT done, each with its reason

- The built-in views (run tree, receipts, the signed log, what the vault remembers, a guest's revoke, vitals) and
  the four card files for the core's own asks: no file with a read can be shipped (LENS-N2, G15), and a button
  bound to a row of a read's answer needs G69. One file ships, `(lens, about)`, with no read: it proves the path of
  a shipped file.
- A lens file another pack shipped: G14. Such a slot draws the default view.
- Row-bound actions and result-set selections (the old selection handles and select-all): G69. An action here is
  one verb call with the input the file binds.
- The links of a page of messages (the old `vault.refs.links`: Markdown links as typed spans for one reader): not
  built. Its prose link parser is not among this pack's old files and a page of a turn's messages is the
  conversation's. The brief's two keys for it (`lens.ref.links_page_max`, `lens.ref.link_text_max`) are NOT
  declared: no code would read them.
- `lens.card.respond` checks the card (whole, not archived, the tree its clicker saw); the receipt it names is
  kept as what its caller said: a body cannot ask whether an act was applied (LENS-N7). Until then a response
  closes nothing, and `PACK.md` says what a host may trust.
- A reference to a span has no cursor: an edit AFTER the span, or outside its bytes at the same offsets, keeps it
  valid; an insert BEFORE it makes it stale. The old quote stayed valid across every edit outside it, by pinned
  cursors of the document; a pack cannot read such a position (LENS-N8).
- Who wrote a row: the act's proved writer, as the core gives it (this answers LENS-N6). Where the core gives
  none, a person's row is written as an agent's, the lower trust.
- An erased person's name on a version (the old actor-erase): a version's stamp names who proposed it; the core's
  erase of a person is the core's.
- "Is the slot's pack installed" at `lens.propose` (the old proposal's check): the catalogue is not readable from
  a body (the brief's known need).
- A surface with many components costs atoms times components at a drawing (`supports_component` scans): a line
  of the port's builder, not mended in this run.

## Choices a second reader should look at

- `// CHOICE[text-document]`: `lens.lens` is declared a TEXT document that holds the JSON of the lens file; the
  brief has `Tree` (LENS-N4).
- `lens.withdraw` declares its undo `Unstated`, not `ByVerb lens.propose`: a second proposal makes another version.
- `lens.card.archive` declares its undo `Unstated`: no verb opens an archived card again. `lens.card.patch` and
  `lens.card.respond` name `lens.card.archive` as their undo, as the brief has it: it takes the card back, not the
  one patch.
- The fingerprint `lens.check` and `lens.propose` answer is over what a version DOES: its reads, the handles its
  atoms point at and its actions (command, verb, input), each sorted; no layout and no words (sentence 3). The
  fingerprint of the structure (the old behavior fingerprint: atom tree, bound handles, inventory) is
  `Checked.structure`. Which element triggers which command is the tree's: two versions that declare the same
  actions and move a command from one button to another have one fingerprint.
- The bounds are not set by default. A decode holds one ceiling in code, how deep an expression nests (64), so that a
  hostile file cannot crash the reader; a text and a token have none. The Settings' values are held by ONE walk over the
  decoded value (`wire/bounds.rs`), called at every door. A text block's long literal is framed at the Setting's value
  before the decode (the old fix 11257).
- The guard before an address reads every string of a tree (`src/file.rs`): a scheme with an authority, markup
  that loads or runs and a call that fetches, anywhere; at the start of a word any scheme with what it names
  behind it, two slashes, `www.` and a host with a path. A backslash is read as a slash. It is strict on purpose:
  `key:value` in a leaf's text is refused while the key is on. It stands at `lens.propose`, `lens.check`,
  `lens.card.emit` and `lens.card.patch`, and at every drawing of a STORED version; the default view and a shipped
  file draw the vault's and the pack's own words and are not read by it.
- The key `lens.live.filler` is not in the brief and is RISKY: it names the pack that decides which version
  every viewer's slot draws. A named version is drawn only if the viewer is shown it and it was made for the slot.
- The role presets: Admin holds every verb; Member and Delegate hold all but `lens.withdraw`, which has no way
  back by a verb of this pack.
- A card's part is stored only when the card's stream takes it after the stored parts; a stored part the stream
  refuses (two machines' rows met) is left out when the card is drawn. A card is whole when its stream says so.
- The shipped view is a file of the pack (`views/about.lens.json`), listed in the declaration and read as it
  stands.
- Two lowerings: a lens is lowered from its tree by the wire's own `render_for_surface`; a card put together from
  its parts has no tree, so `body/render.rs` lowers its flat render by the same rules (the old fix 9892 among
  them).
- A card's reader rule (`ReadersOfSources`) is proved by a member of the turn's own place who is not shown the
  turn (it is sealed): he reads no card of it and adds no part to it.
- No JSON schema is derived for the wire's types: no verb answers one.

## The names other packs lean on

- Verbs: `lens.render`, `lens.check`, `lens.propose`, `lens.withdraw`, `lens.action.resolve`, `lens.ref.make`,
  `lens.ref.resolve`, `lens.list`, `lens.export`, and the card verbs. Forms in `src/forms.rs`, postcard; a tree, a
  render and a surface are JSON text of the wire's types.
- The port `lens.live`, one operation `lens.live.version` (inside the vault): request `LiveRequest { slot }`,
  answer `LiveAnswer { version: Option<Id> }`. Its filler is named in the Setting `lens.live.filler`.
- Kinds: `lens.lens` (an entity of Memory's; its document is the JSON of a `LensFile`), `lens.card`.
- The atoms: `pack_lens::wire`.
- `Exported.proposer` (the last field of what `lens.export` answers): who proposed a version, as the Gate proved
  them. The pack that fills `lens.live` reads it.
- `Checked.kit_version` and `Checked.apps_contract_version`: the pair the checked file's own tree states.
  `Checked.current_kit_version` and `Checked.current_apps_contract_version` (the two last fields of what
  `lens.check` answers): the pair of the installed pack itself. A pack that regenerates a file targets the second.

## The mend run after the second reading

A second reader read the whole pack; this run mended its lines on the core as merged. On the builders' machine
with four jobs: 149 tests pass (127 in the crate, 22 through the base host); the crate is 14,504 lines of Rust,
4,202 of them tests (as `tools/check_budget.py` counts them): 173 lines of code and 233 of tests more than the
first build.

Mended, each with its test:
- one more row can no longer make a card unreadable
  (`cards::a_second_start_by_another_holder_of_the_verb_is_refused_and_writes_no_row_and_the_card_still_draws`,
  `body::cards::tests::a_stored_part_the_stream_refuses_is_left_out_and_the_card_still_draws`);
- a response on a receipt nothing checks closes nothing
  (`cards::a_response_on_a_made_up_receipt_does_not_shut_out_a_later_response`);
- a card's ceilings (`body::cards::tests::a_card_at_its_ceiling_of_rows_or_bytes_takes_no_row_more_and_the_refusal_names_the_ceiling`);
- the fingerprint holds the actions
  (`tests::file::two_files_that_bind_a_command_to_another_verb_or_input_never_have_one_fingerprint`);
- a click on a drawing the lens no longer gives is refused
  (`render::a_click_on_a_drawing_that_is_no_longer_the_live_one_is_refused_and_never_resolves_to_the_new_versions_verb`);
- the wider address guard (`tests::file::the_guard_refuses_a_scheme_with_no_authority_a_backslash_as_a_slash_a_bare_host_and_path_and_a_scheme_behind_a_closing_mark`,
  and as a property `tests::file::a_word_shaped_as_a_scheme_and_what_it_names_is_refused_in_every_form`);
- the risky filler key, the presets and the receipt words
  (`tests::the_key_that_names_the_filler_of_lens_live_is_risky_and_a_member_and_a_delegate_hold_no_withdrawal`);
- the shipped file read as it stands (`render::a_slot_with_no_filler_of_lens_live_draws_the_file_its_pack_shipped`);
- the file's own tokens at the Setting
  (`tests::file::todays_bound_refuses_a_view_a_read_handle_and_an_action_command_of_129_bytes`);
- the free text of a stream at its ceiling
  (`wire::generated_ui::genui_stream::tests::the_free_text_of_a_stream_is_held_to_its_ceiling_in_code`);
- a stored version held to the guard at each drawing (the last lines of
  `versions::a_tree_whose_leaf_holds_an_address_is_refused_and_names_the_setting_and_a_member_cannot_switch_the_key`);
- `carry_state` in one pass over the keys (the five tests of `genui_render::tests::carry_state`).

Lines of the second reading that are NOT mended, for a next run, in order:
- `lens.list` reads every version at the place for each page; "indexed by slot" is not declared
  (`src/body/versions.rs`, `list`).
- An inner read that is done with its answer not at hand (`DoneNotAtHand`) is answered as no rows and counted in
  `withheld`, with no word of its own (`src/body/render.rs`, the reads of `render`). A HELD inner read makes the
  drawing wait (`Answer::waiting_on`, as the contract says); the second mend run gave it a test.
- Any verb a proposed file names is called at each drawing; that it is a read is checked nowhere in the pack
  (LENS-N1).
- "No row id comes from the tree" is asserted on the JSON text; a FILE may carry a row's id in an action's input
  (G69). It holds for trees.
- The tests keep an encoder of their own for a row key's bytes.
- `supports_component` scans the surface's components for each atom, and `lens.render` walks the tree a second
  time to count what was lowered.
- An entity's document is read three times for one drawing of the default view.
- Four files of the wire are over 800 lines by their test modules.

## The second mend run

A second reader read the first mend run; this run mended its lines on the core as merged. On the builders' machine
with four jobs: 158 tests pass (134 in the crate, 24 through the base host); the crate is 14,844 lines of Rust,
4,472 of them tests (as `tools/check_budget.py` counts them): 73 lines of code and 270 of tests more than the first
mend run. `cargo check -p pack-lens` after a one-line edit: 1.03 to 1.24 s; its tests: 4.1 to 5.2 s. No old code
was ported in this run: the table of old lines above stands.

Mended, each with a test that was seen failing with its mend switched off:
- A card's parts are its emitter's alone (the writer of its first `card_start`, as the Gate proved that writer).
  Another holder of the verb could send an element of an unused id into a card still being made and take a slot,
  so that the card was never whole; the same door let another writer's snapshot or patch segment replace a whole
  card. `lens.card.emit` refuses such a part (`lens.not_the_emitter`) before a row is written, and every read
  leaves such a stored row out
  (`cards::an_element_of_an_unused_id_by_another_holder_of_the_verb_takes_no_slot_and_the_card_is_made_whole_and_takes_a_patch_and_a_response`,
  `body::cards::tests::a_stored_part_by_another_writer_than_the_cards_emitter_is_left_out_and_the_card_is_whole`).
- One act writes one part: the key of a part's row ends in its act's id, so a second part under one act would
  replace the row of the first. It is refused before a row is written.
- A card is read in the order its writes were accepted: each row keeps the count of rows its write read, and the
  rows are ordered by that count, then the moment, then the key
  (`body::cards::tests::two_parts_of_one_moment_are_read_in_the_order_the_emit_accepted_whatever_their_keys`,
  `body::cards::tests::a_part_written_after_the_clock_stepped_back_is_read_after_the_parts_its_emit_read`).
- A writer holds one response row of a card; a later response of the same writer replaces it, so responses alone
  never reach the ceiling of rows (the last lines of
  `cards::a_response_on_a_made_up_receipt_does_not_shut_out_a_later_response`).
- The address guard counts a host of four numbers and `localhost` with a path or a port, a named host with a port,
  and reads a text without the characters below U+0020 that are no white space
  (`tests::file::the_guard_refuses_a_numbered_host_with_a_path_or_a_port_localhost_with_a_path_and_a_mark_behind_a_control_character`).
  A double colon passes, every other word `letters:rest` stays refused, and the refusal names the word
  (`tests::file::a_double_colon_is_no_address_and_a_refusal_names_the_word_it_refused_beside_the_key`).
- `lens.export` names the proposer
  (`versions::a_version_proposed_by_a_member_is_exported_with_that_members_id_as_its_proposer`).
- The fingerprint of a version's row is read with the contract's own hex decoder.
- The two mends of the first mend run that had no test have one each, against a stand-in of the core's calls
  (`src/body/stand_in_tests.rs`).

What a card keeps, and what a second try writes:
- Parts by a writer who is not the card's emitter can no longer be written through the verb. Where two machines
  each started one card id for one turn before they exchanged rows, the first `card_start` in the card's order
  names the emitter on both, and the other writer's parts stay stored and are left out at every read; they go
  with the turn.
- A second try of ONE act (the same act's id) writes nothing: its part would stand at the key of the first try's
  row, and is refused. A NEW act of the emitter that sends a part the stream does not take (a second start, an id
  already used, an element past the count or after the card is whole) writes nothing either. A new act of the
  emitter that sends an element of an id the card has not used, while a slot is free, is a part of the card: the
  pack cannot tell it from the emitter's own next element. An emitter whose try went wrong archives the card and
  emits under another card id.

Open after this run, for a later one (lines of the second reading that this run was told to leave):
- `DoneNotAtHand` has no word of its own (`src/body/render.rs`).
- `lens.list` reads every version at the place for each page (`src/body/versions.rs`).
- `carry_state` is reached by no door (`src/wire/generated_ui/genui_render.rs`).
- Four files of the wire are over 800 lines by their test modules.
- The row-id assertion on the JSON text, the scan of the surface for each atom, three reads of one document for a
  drawing of the default view.
- The guard reads white space as the end of a word: an address split by a tab or a line break inside itself is not
  joined before it is read. (The third mend run reads a text a second time without them, for the listed marks.)

## The third mend run

A second reader read the second mend run: every earlier line mended, no line of the highest weight, three of the
middle weight. This run, a short one, mended two of them, wrote the third down as a limit, and added one name.
On the builders' machine with four jobs: 162 tests pass (136 in the crate, 26 through the base host); the crate is
15,012 lines of Rust, 4,582 of them tests (as `tools/check_budget.py` counts them): 58 lines of code and 110 of tests more than the second mend
run. `cargo check -p pack-lens` after a one-line edit: 1.22 and 1.28 s; its tests: 4.9 and 6.1 s. No old code was
ported in this run.

Mended, each with a test that was seen failing before its mend or with its mend switched off:
- The address guard reads a text a second time as a parser of addresses reads it, without tab, line feed and
  carriage return (`src/file.rs`, `mark_across_a_break`). A mark of the two lists is refused there only where it
  stands ACROSS one of the three: `javascript`, a tab, `:alert(1)`; `data`, a line feed, `:text/html`; `mailto`, a
  carriage return, `:a@b.example`; `/`, a line feed, `/host.example/x`. Two plain lines whose words only meet
  (`Summary:`, then `revenue`; `we meet`, then `12:30`) pass. The refusal names the word without its breaks
  (`tests::file::the_guard_refuses_a_listed_mark_split_by_a_tab_a_line_feed_or_a_carriage_return_and_two_plain_lines_stay_plain`).
  A mark that stands whole on one side of a break is the first reading's, as before: a word that STARTS with a
  listed scheme is refused whatever follows, so `Data:` at a line's end was and is refused, as `Data: 3 rows` is.
- A card is archived by its emitter alone, the writer of its first `card_start` as the Gate proved them. Any holder
  of the verb could end another writer's card for good. `lens.card.archive` refuses anyone else
  (`lens.not_the_emitter`), the Owner too, before a row is written; and at every read an archive row of another
  writer ends nothing, as a part of another writer takes no slot
  (`cards::an_archive_by_another_holder_of_the_verb_is_refused_and_the_card_still_takes_a_part_a_patch_and_a_response_and_its_emitters_archive_ends_it`,
  `body::cards::tests::a_stored_archive_by_another_writer_than_the_cards_emitter_ends_nothing_and_the_emitters_ends_the_card`).
  An Owner ends another writer's card by erasing its turn: the erase takes the turn's cards (sentence 7, first
  part). A card with no `card_start` has no emitter and is archived by nobody.

Added: what `lens.check` answers ends in the pair of the installed pack, `current_kit_version` and
`current_apps_contract_version`, beside the pair the file's own tree states
(`versions::a_checked_file_of_an_older_kit_answers_its_own_pair_beside_the_pair_of_the_installed_pack`; this test
does not compile without the two fields, so it was not seen failing).

A LIMIT, written down and not built: whose a card is, between two machines. On ONE machine the first `card_start`
is the emitter's: a later start by anyone else is refused before a row is written. Between two machines that each
started one card id of one turn before they exchanged rows, the card's order is read from what each writer's
machine stamped on its rows (the count of rows its write read, then the moment), as for every plain row of a pack
today. The start that comes first in that order names the emitter on both machines; a machine with a slow clock can
come first, and then the first writer's parts are the ones left out. Mending it means the emitter in the key of a
part, which changes that key: not done in this run.

Open after this run:
- `src/file.rs`: the second reading is for the listed marks only. A word shaped `scheme:rest` or a host with a path
  that is split by a tab or a line break is not joined (`file`, a tab, `:/etc/hosts` passes): joined, two plain
  lines (`thanks`, then `:D`) would read as a scheme.
- `src/file.rs`: the second reading counts the listed calls too: a line that ends in `import`, `fetch` or `eval`
  before a line that starts with `(` is refused.
- `src/body/cards.rs`: the read side of the emitter rule (a stored part or archive of another writer counts for
  nothing) is proved by unit tests over hand-made rows; no door with two machines reaches it.
- `src/body/cards.rs`: a holder who sends a `card_start` for a card id before its maker owns that id on the turn.
- `src/body/cards.rs`: the emitter's own new act with an element of an unused id while a slot is free is stored
  (G42).
- `src/body/cards.rs`: a patch is taken from any holder shown the turn, and a response's `saw` leaves `$state` out.
- `src/body/cards.rs`: a writer's later response replaces the earlier one (one response row for each writer).
- `src/body/cards.rs`: a second part under one act is refused with `lens.tree_refused`, a word that tells its
  caller to change the tree.
- `src/file.rs`: a numbered host is four labels of digits only (`127.1:8080/x` and `0x7f000001/x` pass).
- `src/body/versions.rs`: `proposer` is always `Some`; its comment names a case the code cannot give.
- `src/wire/generated_ui/genui_card.rs` and its neighbours: the lines of the earlier readings that stay not done
  (four files over 800 lines, `carry_state` reached by no door, `lens.list` reading every version for each page,
  `DoneNotAtHand` with no word of its own, the three small ones).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: While lens.refuse_addresses_in_leaves is on, a tree whose leaf holds an address, script or network call is refused. Guard: `body::stand_in_tests::a_tree_whose_leaf_holds_an_address_is_refused_while_the_guard_is_on`. Break: in `src/body.rs`, `refuses_addresses`, `self.value(cx, &keys::REFUSE_ADDRESSES_IN_LEAVES).as_bool() != Some(false)` becomes `false && self.value(cx, &keys::REFUSE_ADDRESSES_IN_LEAVES).as_bool() != Some(false)`.
