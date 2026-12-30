# themes: per-vault custom themes and multi-avatar faces

This pack lets a vault keep custom visual themes, layer them cleanly from the stock `default` theme up through a place's theme and each member's personal preference, and associate multiple avatars (or unassigned spares) with members inside each theme.

## Theme lifecycle and wearing

- `themes.worn`: read the layers worn by the caller at the current place (bottom-first: stock `default`, enclosing place themes, then the caller's personal theme), with the folded CSS `look` map, the winning active `faces` per member, and available `spares`.
- `themes.list`: list all visible non-withdrawn themes at the current place, starting with the stock `default` theme.
- `themes.register`: register a new custom theme (`name`, `look`, optional `style`). Look values are checked against CSS injection patterns and wide keywords.
- `themes.wear` / `themes.take_off`: set or clear the caller's personal worn theme at the current place.
- `themes.place.wear` / `themes.place.take_off`: set or clear the place-wide worn theme at the current place (owner or granted capability).
- `themes.withdraw` / `themes.restore`: withdraw a registered theme from listings and active layers, or restore it cleanly with its avatars and picks preserved. The stock `default` theme cannot be withdrawn.

## Theme faces and capabilities

- `themes.read`: read one theme together with all of its visible avatars (picture file faces carry their `place` for artifact fetches).
- `themes.avatar.add`: add an avatar (`who` for a member or `null` for a spare, `face` as a built-in index or `{file, version}`, and optional `label`) to a theme.
- `themes.avatar.remove`: remove an avatar and clear any picks pointing to it.
- `themes.avatar.pick`: choose one of a member's avatars (or a spare in that theme) as that member's active face for that theme.
- `themes.can_paint` / `themes.can_draft`: report whether image painting or theme drafting offers are wired and available here.
