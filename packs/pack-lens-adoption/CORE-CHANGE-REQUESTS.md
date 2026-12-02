# Needs of the core (`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`)

Known by their ids in the brief (not filed again): G1 (built: one filler per call, named by the caller), G83, G88, G14.

- LADOPT-N1 | a pack learns that another pack was installed or upgraded WITHOUT holding the power to install: a hook `After` the core's `pack.install` / `pack.replace` that is run for a pack whose Grant does not give `pack.install` (it is handed only the pack's name and version), OR a heard change of the core's catalogue rows told to a pack that lists their kind in `hears` | an install must mark slots stale; asking `pack.install` is wrong | sentence 3
- LADOPT-N2 | `pack.remove` takes the rows of the removed pack's own tables and the Memory rows of its kinds (or a kind declares `removed_with_install`) | "erased with the pack's install" has no way to happen today | sentence 6
- LADOPT-N3 | a form in `core-pack-api` for what `pack.list_catalogue` answers of ONE named pack (its state and its pin in force), or a call `CoreCalls` gives a body for it | select must refuse a proposal made for another installed content | the old rule of `activation.rs` ("no longer installed Active at the content it was proposed against"); no sentence of the gate
- LADOPT-N4 | `MemoryCalls::put_table_row` takes as a source an entity that the SAME act puts (today: `memory.source_not_shown`) | the slot's row that names an intent must go with its erase | the erase sentence every pack owes (the row keeps an id, no word)
- LADOPT-N5 | WITHDRAWN: a verb of its own, `lensadopt.regenerate_and_adopt`, is judged by the Gate for its caller and writes the offer and the selection in its one batch | no seam of the core is needed | sentence 7, its last part, passes
