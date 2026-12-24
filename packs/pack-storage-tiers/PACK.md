# storage

Storage tiers: which copies each thing of the vault is kept as. A copy is a pair: a packing (a codec, its level, a
piece size, and whether the thing's World or project is packed with it as one unit) and a place (memory, or the
vault's folder on this disk). A tier is a named list of pairs, one pair a copy, kept in the Setting `storage.tiers`
at the vault or one machine. Shipped: `hot` (in memory, not packed, kept over warm's copy in the folder: nothing is in
memory alone), `warm` (64 KiB pieces at zstd 3), `cool` (1 MiB pieces at zstd 9) and `cold` (1 MiB pieces at zstd 19,
one unit). Whoever may set the Setting changes a list or adds a name; the things of a name taken out go back to warm.

A small program says which tier each thing should be at: the policy, JavaScript kept as data (the Setting
`storage.policy`; empty, the shipped one, `src/policies/by_last_use.js`), run through Code Mode's `codemode.view`. The
shipped policy sends large files and long bodies unused for `storage.cool_after_days` (90) to cool, sends nothing to
cold, and at a place whose fill reaches `storage.early_share` percent (80) of its size lets go of caches first, then
of the longest unused, and never of the word index. Below `storage.smallest_bytes` (4096) nothing moves but by a pin
on that one thing. A policy that fails or never ends names nothing, and nothing moves.

A pin names a thing or a category (a kind, a World, a project) and a tier, or "at least" or "never" a tier. A pin wins
over the policy, and the narrower pin over the wider: a thing, then a project, then a World, then a kind. The pack
ships pins that keep grants, people, Settings and the dictionary of words hot; `storage.pins` shows them and
`storage.pin.drop` takes one out. `storage.pin.put` puts a pin; `storage.preview` runs a page with any policy or pins
dry and tells what would move and the bytes that frees: nothing moves. `storage.where` is the core's: it answers the
core's port `store.tier_of`, and the core tells its mover. Nothing here moves a copy itself.
