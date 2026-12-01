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
| The atoms' enum, the control family, the healing of a cut card | COPY | 1,051 | `wire/atom/atom_enum.rs`, `wire/self_ui.rs`, `wire/generated_ui/genui_heal.rs` | 1,049 |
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
- `lens.card.respond` checks the card (whole, open, the tree its clicker saw); the receipt it names is kept as
  data: a body cannot ask whether an act was applied (LENS-N7).
- A reference to a span has no cursor: an edit AFTER the span, or outside its bytes at the same offsets, keeps it
  valid; an insert BEFORE it makes it stale. The old quote stayed valid across every edit outside it, by pinned
  cursors of the document; a pack cannot read such a position (LENS-N8).
- The words of receipts (`proposed`, `withdrawn`, `lowered`): not declared; a body cannot give a done act's
  receipt a word until the core's line lands.
- Who wrote a row: a person's row is written as an agent's (the lower trust), since the context does not tell a
  human from an agent (LENS-N6).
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
- The fingerprint `lens.check` and `lens.propose` answer is over the READS alone (sentence 3); the fingerprint of
  the structure (the old behavior fingerprint: atom tree, bound handles, inventory) is `Checked.structure`.
- The bounds: a decode holds a ceiling in code; the Settings' values are held by ONE walk over the decoded value
  (`wire/bounds.rs`), called at every door. A text block's long literal is framed at the Setting's value before
  the decode (the old fix 11257).
- The guard before an address reads every string of a tree for a short list of marks (`src/file.rs`): a scheme
  with an authority anywhere, a bare scheme or a host at the start of a word. It stands at `lens.propose`,
  `lens.check`, `lens.card.emit` and `lens.card.patch`, not at a drawing: the default view draws the vault's own
  words.
- The key `lens.live.filler` is not in the brief and is NORMAL: it names the pack that fills `lens.live`. A named
  version is drawn only if the viewer is shown it and it was made for the slot.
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
