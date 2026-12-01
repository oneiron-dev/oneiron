# Needs of the core (`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`)

Known by their ids in the brief (not filed again): G1 (built: one filler per call, named by the caller), G83, G88, G14.

- LADOPT-N1 | a pack learns that another pack was installed or upgraded WITHOUT holding the power to install: a hook `After` the core's `pack.install` / `pack.replace` that is run for a pack whose Grant does not give `pack.install` (it is handed only the pack's name and version), OR a heard change of the core's catalogue rows told to a pack that lists their kind in `hears` | an install must mark slots stale; asking `pack.install` is wrong | sentence 3
- LADOPT-N2 | `pack.remove` takes the rows of the removed pack's own tables and the Memory rows of its kinds (or a kind declares `removed_with_install`) | "erased with the pack's install" has no way to happen today | sentence 6
