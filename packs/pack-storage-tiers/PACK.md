# storage

Storage tiers: which copies each thing of the vault is kept as. A copy is a pair: a packing (a codec, its level, a
piece size, and whether the thing's World or project is packed with it as one unit) and a place (memory, or the
vault's folder on this disk). A tier is a named list of pairs, one pair a copy, kept in the Setting `storage.tiers`
at the vault or one machine. Shipped: `hot` (in memory, not packed, kept over warm's copy in the folder: nothing is in
memory alone), `warm` (64 KiB pieces at zstd 3), `cool` (1 MiB pieces at zstd 9) and `cold` (1 MiB pieces at zstd 19,
one unit). Whoever may set the Setting changes a list or adds a name; the things of a name taken out go back to warm.

A small program says which tier each thing should be at: the policy, JavaScript kept in a `memory.record` named by its
hex id in the Setting `storage.policy` (empty: the shipped one, `src/policies/by_last_use.js`), run through Code Mode's
`codemode.view`. The shipped policy sends large files and long bodies unused for `storage.cool_after_days` (90) to cool,
sends nothing to cold, and at a place whose fill reaches `storage.early_share` percent (80) of its size lets go of
caches first, then of the longest unused, and never of the word index. Below `storage.smallest_bytes` (4096) nothing
moves but by a pin on that one thing. A policy whose name reads no record, or that fails or never ends, names nothing,
and nothing moves.

A pin names a thing or a category (a kind, a World, a project) and a tier, or "at least" or "never" a tier, and reaches
only things inside the place where it is kept. A pin wins over the policy, and the narrower pin over the wider: a thing,
then a project, then a World, then a kind, and for the same subject the narrower keeping place. The pack ships pins at
the vault's place that keep grants, people, Settings and the dictionary of words hot; `storage.pins` shows the pins
holding at the call's place (the vault's and the shipped ones among them) and `storage.pin.drop` takes out only a pin
kept at the call's place. `storage.pin.put` puts a pin; `storage.preview` runs a page with any policy or pins dry and
tells what would move and the bytes that frees: nothing moves. `storage.tier_for_the_core` is the core's: it answers
the core's port `store.tier_of` (only the core calls it, never a caller by name), and the core tells its mover.
`storage.where`, the report of where a thing is kept, is not offered yet: a verb that cannot answer yet is not offered.
Nothing here moves a copy itself.

A thing's time since its last use (`unused_ms`) is the core's: an act that is handed the thing's content (a row's
body, a file's bytes) or writes it uses it; a search that weighed it and did not return it, a pass over the whole
vault, the mover, a check and the Store's own reads do not. The core holds the uses in memory, writes them in batches
and reads them back at the next open; an erased thing's last use goes with it.
