# pack-themes: notes

What a vault looks like is rows, and one read that lays them together. No code outside this folder knows a theme but
the line that links the pack (`hosts/home/src/linked.rs`).

## What it is made of
- `themes.theme`, an entity of Memory's: its label is the theme's name. `themes.sheet`, one row keyed under it: maker,
  look, style, and whether it is withdrawn. An erase of the theme takes both.
- `themes.layer`: one theme in one list. Everybody's list at a place is the layers keyed `<place>/`, a person's own the
  layers keyed `<person>/<place>/`; `<place>` is a fingerprint of the place. A layer names its theme as its source, so
  an erase of the theme takes it off every list, and a person's own layers go with the erase of that person.
- `src/stock.rs`: the themes the pack ships, as data. Another one is one more entry there.

## Choices
- **A list is its layers and no row of its own.** No write can replace a list, and two machines that each lay a theme on
  one list apart have both on it when they meet. A layer that is taken off stays as a row that says so.
- **What contains a place** is told by the four axes of a place (`Place::is_inside`), and the vault's own place contains
  every place, as in `storage`. A project under another project is not inside it: its place names itself alone, and the
  chain of its parents is a read of `project` with a power of its own.
- **A list takes a withdrawn theme as it takes any other**, and only the read passes over it. So putting on and taking
  off undo each other whatever became of the theme, and a list is right on the day it is restored.
- **The places are walked, not the lists**: a read asks for the lists of the few places that contain the asked one. A
  held read is therefore reckoned again when one of those lists changes, and not for every list of the vault.
- **The maker, and whose list is dressed, is the one an act is for** (`cx.for_whom`): an agent that acts for a person
  registers and wears for them, and one that acts for itself for itself.
- **An Admin is told by the power `themes.place.wear`**, which the presets give to no other role and the Owner has by
  his own proof (`CoreCalls::person_has_own_power`). Somebody the Owner gives that power by name changes the themes of
  that place too.
- **A theme is changed at exactly its own place.** From a wider or a narrower one the change would be judged by other
  Grants and held to other sizes. It is read from any place by whoever may read its own.
- **`themes.list` answers the withdrawn themes apart**, so that whoever closed the page they withdrew one on still finds
  what to restore.
- A theme that is erased is gone from the lists; one that is archived is passed over like a withdrawn one.

## For the hosts
- `sub.open` holds `themes.worn` as it holds any plain read: the first answer comes at once, and a new one after each
  change of what it is made of. `hosts/home/tests/a_vault_registers_themes_and_wears_them_in_layers.rs` holds it.
- A program older than this pack opens a vault that holds its rows. The declaration stands in the vault, so the rows
  are carried and an erase reaches them; the verbs answer once a program links the pack again. `tests/themes.rs` opens
  one so.
