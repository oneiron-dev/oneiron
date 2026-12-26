# pack-themes: notes

What a vault looks like is rows, and one read that lays them together. No code outside this folder knows a theme but
the line that links the pack (`hosts/home/src/linked.rs`).

## What it is made of
- `themes.theme`, an entity of Memory's: its label is its name. `themes.sheet`, one row keyed under it: maker,
  look, style, and whether it is withdrawn. An erase of the theme takes both.
- `themes.layer`: one theme in one list. Everybody's list at a place is the layers keyed `<place>/`, a person's own the
  layers keyed `<person>/<place>/`; `<place>` is a fingerprint of the place. A layer names its theme as its source, so
  an erase of the theme takes it off every list, and a person's own layers go with the erase of that person.
- `themes.avatar`: one figure in a theme (`who`: person or `None` for a spare, `face`: `Face`, `label`, monotonic `seq`,
  `on`). Keyed `<who>/<theme>/<avatar>` for a person (going with that person's erase via `goes_with`) and
  `spare/<theme>/<avatar>` for a spare; names its registered theme as source (going with the theme's erase). Never names
  a picture file as a source or pins it, so erasing the picture is never held back and a held picture never narrows who
  reads any theme or avatar row.
- `themes.pick`: one person's picked avatar in a theme at a place, keyed `<who>/<place>/<theme>`, going with both the
  person's erase and the registered theme's erase.
- `src/stock.rs`: the four themes the pack ships (`default`, `Tea paper`, `Harbour night`, `Winter`), as data.
- `src/model_calls.rs`: pure helpers for `themes.paint`, `themes.can_paint`, `themes.draft`, and `themes.can_draft`
  (bind parsing, prompt building, inline image extraction, draft request/reply parsing, and `artifacts` wire shapes).

## Choices
- **One Face everywhere.** `Face` and `FaceSeen` live in `core-decls::people` and are re-exported by `core-people`,
  `core-gate-bodies` and `pack-themes::forms`. A bare number is never read as anything but `Face::Number`.
- **Picture file reads use the Gate's own rule.** `CoreCalls::artifact_file_place` checks `artifacts.file` and
  `artifacts.version` (non-archived, bound bytes) through `artifacts`'s narrowed view and asks the Gate's full judge
  for `artifacts.read` at the file's place for BOTH the act's holders AND the calling pack (`themes`, via `grant_asked`
  and `packs_grants_count`, plus pause checks and run cuts), recording the read directly into the act's view on every
  verb. `themes.avatar.add` and `themes.avatar.pick` store the supplied `(file, version)` reference without reading or
  pinning the picture rows, so writes never probe picture existence or readability and never taint `themes.avatar` or
  `themes.pick` rows. `themes.read` and `themes.worn` resolve readability anew for each reader via
  `artifact_file_place`, filtering out absent, archived, erased, or unreadable pictures without leaking file id or
  status. Readers pass `FaceSeen::File`'s place to `artifacts.read`. In `themes.paint`, `from` is first checked with
  `artifact_file_place` and then read via nested `artifacts.read` before any model call is made.
- **Nested model and artifact calls run as the caller.** `themes.paint`, `themes.can_paint`, `themes.draft`, and
  `themes.can_draft` invoke `model.offers`, `model.bind`, `model.image`, `model.generate`, `artifacts.read`, and
  `artifacts.upload` via `CoreCalls::call_verb` inside one act. Each inner act runs under `[caller, pack_holder("themes")]`,
  enforcing the caller's own Grants, reach, pause state, `model.roles`, `model.agent.models`, and `model.roles.local_only`.
  `pack-themes` omits `model.attempt.paid` from `grant_asked.powers` while the paid path is closed, and names only its
  own verbs in `role_presets` (foreign powers are supplied by `model` and `artifacts`'s presets).
- **Deadlines come from Settings pinned to the bind moment.** `themes.paint` and `themes.draft` call `model.bind` first
  to pin `BoundHead::at`, then add `themes.paint.deadline_secs` / `themes.draft.deadline_secs` so a re-run after a held
  attempt keeps the exact same `CallAsked::deadline` and inner call id. `nobody_waits` is `false`.
- **URL answers are never fetched.** All three working linked image wires (`Wire::ImageOpenai`, `Wire::ImageGemini`,
  `Wire::ImageOpenrouter`) enforce inline `b64_json` / `inlineData` and return `ImageContent::Base64`; `Wire::ImageComfyui`
  currently returns `FailureClass::Unsupported`. If any filler returns `ImageContent::Url`, `extract_painted_image`
  refuses with `themes.paint_unreadable` without fetching anything, leaving no file and no avatar.
- **Who may act on avatars.** `CoreCalls::person_is_in` and the narrower `CoreCalls::is_companion_of_for_whom` stand
  behind the calling pack's own live `people.read` Grant (declared in `grant_asked`, enforced under `packs_grants_count`
  and pause checks), so an explicit caller Grant carrying `themes.avatar.*` still works on its own while ungated packs
  learn nothing of the vault's roster or companions.
- **Deterministic "last added".** Each `AvatarRow` carries a monotonic `seq` within `(theme, place)` (kept monotonic by
  marking removed avatars `on: false` with cleared face and label), so two avatars added in the same millisecond keep
  their exact order.
- **Stock theme avatars** live at the call's place, so readers of a place see only avatars at that place or containing
  places, and outsiders at disjoint worlds see none.
- **A list is its layers and no row of its own.** No write can replace a list, and two machines that each lay a theme on
  one list apart have both on it when they meet. A layer that is taken off stays as a row that says so.
- **A theme is changed at exactly its own place.** From a wider or a narrower one the change would be judged by other
  Grants and held to other sizes. It is read from any place by whoever may read its own.

## For the hosts
- `sub.open` holds `themes.worn` (and the pure reads `themes.can_paint`, `themes.can_draft`) as it holds any plain read.
- A program older than this pack opens a vault that holds its rows. The declaration stands in the vault, so the rows
  are carried and an erase reaches them; the verbs answer once a program links the pack again. `tests/themes.rs` opens
  one so.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test, see it red, undo the break, see it green.

- **read/write beyond grant**: Untrusted `media_type` values (including non-`image/*` and multi-byte UTF-8 straddling byte 6) are validated on raw bytes and rejected cleanly without panicking. Guard: `tests::normalized_image_media_type_never_panics_on_arbitrary_utf8`. Break: in `src/model_calls.rs`, `normalized_image_media_type`, `if bytes.len() <= 6 || bytes.len() > 64 || !bytes[..6].eq_ignore_ascii_case(b"image/") {` becomes `if bytes.len() <= 6 || bytes.len() > 64 || !base[..6].eq_ignore_ascii_case("image/") {`.
- **secret leaves**: A URL-only `model.image` answer is refused with `themes.paint_unreadable` so the pack never accepts or fetches an outside URL. Guard: `tests::painted_image_extracts_exact_inline_bytes_and_refuses_url_or_multiple`. Break: in `src/model_calls.rs`, `extract_painted_image`, `let ImageContent::Base64 { data } = image else { return Err(paint_unreadable( "the image model answered with a URL; a picture is kept as inline bytes, never fetched", )); };` becomes `let data = match image { ImageContent::Base64 { data } => data.as_str(), ImageContent::Url { .. } => "aGVsbG8=" };`.
- **read/write beyond grant**: `parse_draft_reply` drops every look key the model invented and keeps only keys handed by the caller. Guard: `tests::draft_reply_keeps_only_handed_keys_and_drops_invented_ones`. Break: in `src/model_calls.rs`, `parse_draft_reply`, `.filter(|(k, _)| allowed.contains(k.as_str()))` becomes `.filter(|(k, _)| allowed.contains(k.as_str()) || true)`.
