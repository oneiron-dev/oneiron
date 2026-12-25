# themes: what a vault looks like, worn in layers

A theme is a name, a `look` (text keys to text values) and a `style` (the words a picture of this theme is painted in).
The Engine reads no key of a look: a host maps the keys it knows and ignores the rest. A place wears a list of themes
for everybody, and each person wears a list of their own at each place.

## Verbs (each is the power a Grant names)
- `themes.register {name, look, style}` puts a theme at the call's place, with you as its maker. Answers `{theme}`, its
  id, as every write does.
- `themes.revise {theme, name?, look?, style?}`: what you leave out stays as it is. A `look` replaces the whole look.
- `themes.withdraw {theme}`: nobody sees it in any list until `themes.restore {theme}` brings it back where it was. It
  is put on a list and taken off like any other all the same, and shows there once it is restored.
- `themes.list {}`: in `themes` the stock themes and those registered at the call's place or at one that contains it;
  in `withdrawn` those of the same places that can be restored.
- `themes.read {theme}`: one theme whole, `{theme, name, look, style, maker, place, stock, withdrawn}`.
- `themes.wear {theme}` lays a theme on top of your own list at the call's place. One that is in the list moves to the
  top.
- `themes.take_off {theme}` takes that one off your list. What lay under it shows again.
- `themes.place.wear {theme}` and `themes.place.take_off {theme}` do the same to the list everybody sees there.
- `themes.worn {}`: what you see at the call's place. `layers`, the lowest first: the stock theme `default`, then the
  lists for everybody from the vault's own place down to this one, then your own lists in the same order. Each layer is
  `{theme, place, person}`: the theme whole, the place of its list, and whose list it is (`null`: everybody's). `look`:
  for each key the value of the top-most layer that names it.

The vault's own place contains every place, and a World contains its projects; a project under another project is not
inside it. A list you may not read, a theme you may not read and a withdrawn theme are passed over.

## Whose
Whoever works at a place (an Admin, a member, a delegate) registers themes there and wears what they like. A theme is
changed by its maker, by an Admin of its place and by the Owner, in a call at the theme's own `place`. An Admin and the
Owner dress a place for everybody. A theme gives nobody a power, and no read of anything but itself.

## Sizes
A theme has no limit but its size in bytes: `themes.name_max_bytes` (256), `themes.look_max_bytes` (65536, its keys and
values together) and `themes.style_max_bytes` (16384). Each is set for the vault or for a project, and the smaller holds.

## Stock themes
The pack ships themes of its own: `stock` is true in a read. Today there is one, `default`, which is empty and lies
under every list. A stock theme is worn like any other and changed by nobody: register one of your own from it.

## Refusals
| Word | What to do |
| --- | --- |
| `themes.no_such_theme` | Take one of `themes.list` at this place. |
| `themes.at_another_place` | Change it in a call at its own `place`, which `themes.read` shows. |
| `themes.not_yours` | Another made it. Register one of your own, or ask its maker, an Admin or the Owner. |
| `themes.is_stock` | Nobody changes a stock theme. Register one of your own from it. |
| `themes.not_worn` | It is not on that list at this place. |
| `themes.too_large` | Make it smaller, or have the Setting the refusal names raised. |
| `themes.input_unreadable` | The input is not the verb's form. |
