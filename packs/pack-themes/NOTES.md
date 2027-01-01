# pack-themes: notes

The pack `themes` implements per-vault custom themes, layered theme wearing (stock `default` at the bottom, place layers in the middle, personal preference on top), and per-theme multi-avatar face management (both built-in numeric face indices and vaulted picture files `{file, version}` with `place` populated on reads, plus unassigned spare faces).

## Rows

All five kinds are plain tables of the pack's own (`Shape::Table`), written by field name (`Draft::in_form` / `read_in_form`) so fields may be appended with defaults later. Every read and write cuts explicitly to `cx.place`:

- `themes.theme`: one row per registered theme, keyed by `theme` id (`RowKey::by_id`). Holds name, validated look map, optional style text, maker id, withdrawn flag, and creation moment.
- `themes.place_worn`: at most one row per place, keyed by postcard-encoded `Place`. Holds the theme id worn at that place.
- `themes.person_worn`: at most one row per `(place, person)`, keyed by postcard-encoded `(Place, Id)`. Holds the theme id worn personally by that member at that place.
- `themes.avatar`: one row per avatar, keyed by `avatar` id (`RowKey::by_id`). Holds theme id, optional member id (`None` for a spare), stored face (`Index(u32)` or `File { file, version }`), label, and creation moment.
- `themes.pick`: at most one row per `(place, theme, who)`, keyed by postcard-encoded `(Place, Id, Id)`. Holds the chosen avatar id for that member in that theme.

## Write answers and privacy

No write verb returns user words (names, styles, labels, or look strings): every write answers only ids and booleans, so the Gate's retained write answers carry no content.

## Place isolation and capabilities

- Disjoint places share no themes, wearings, avatars, or picks.
- Child places inherit themes, place layers, person layers, avatars, and picks from enclosing ancestor places (`cx.place.is_inside(&row.place)`), with narrower places layered above broader places.
- Mutations on existing rows (`themes.withdraw`, `themes.restore`, `themes.avatar.remove`) require `row.place.is_inside(&cx.place)` so a narrower place cannot alter or delete rows from an enclosing place.
- `themes.place.wear` and `themes.place.take_off` are withheld from the `member` role preset so only the Owner (or an explicitly granted holder) changes the place-wide theme.

## Deferred verbs

`themes.paint` and `themes.draft` are not declared yet; `themes.can_paint` and `themes.can_draft` are declared read verbs answering `{ able: false, offers: [], unable: [] }` until model-routing paint/draft wiring is added in a follow-up.

## Names other packs lean on

Published wire forms stand in `packs/forms-themes` (`forms-themes`), with binary/JSON stability pinned in `packs/forms-themes/kept_bytes.tsv`.

## What an erase does not reach

Theme names, looks and style texts stay in `themes.theme`; avatar labels stay in `themes.avatar`. Withdrawing a theme hides it from lists and worn layers without deleting its words, so `themes.restore` can bring it back. `themes.avatar.remove` deletes the avatar and clears picks that point to it. Erasing a referenced member or picture file does not erase these rows.

## Five-Loss Guard List (break-to-prove)

Run `python3 -I tools/check_guards.py --repeats 3 forms-themes pack-themes` from the workspace root. Each named test must pass on the unchanged code and fail on all three runs with its break applied.

- **read/write beyond grant**: A theme that stands in a place the call does not reach is not given by its id. Guard: `tests/themes/main.rs::gate::member_isolation_personal_preferences_and_cross_place_boundaries`. Break: in `src/body/faces.rs`, `read`, `if row.kind != kinds::THEME || (!enclosing && !inside) {` becomes `if row.kind != kinds::THEME {`.
- **read/write beyond grant**: A theme that stands in a place the call does not reach is not withdrawn by its id. Guard: `tests/themes/main.rs::gate::member_isolation_personal_preferences_and_cross_place_boundaries`. Break: in `src/body/manage.rs`, `set_withdrawn`, `if row.kind != kinds::THEME || !row.place.is_inside(&self.cx.place) {` becomes `if row.kind != kinds::THEME {`.
- **read/write beyond grant**: A member does not change what a whole place wears without a Grant that names the verb. Guard: `tests/themes/main.rs::gate::member_isolation_personal_preferences_and_cross_place_boundaries`. Break: in `src/declaration.rs`, `declaration`, `verbs::WEAR, verbs::TAKE_OFF,` becomes `verbs::WEAR, verbs::PLACE_WEAR, verbs::TAKE_OFF,`.
