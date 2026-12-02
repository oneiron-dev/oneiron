# Needs of the core (`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`)

Needs the brief already lists are not filed again: G3 (large bytes: built, used), G4 (one run for one key: not needed,
the pack runs nothing), G108 (bytes fetched at the first use: `buildcache.bytes_not_here` until then), MARK (built:
`KeyDecl::risky`).

BCACHE-N1 | a READ's answer can name an id in the caller's receipt (a word and an id the body gives, e.g. `buildcache.hit` and the run) | a hit must name its producing run in the receipt | sentence 1 (the receipt half; the output names the run)
BCACHE-N2 | a body can tell whether Secret marked the large bytes a row uses (or `read_blob` refuses marked bytes with Secret's own word) | a result whose bytes Secret marked must not be served | sentence 6 (second half)
BCACHE-N3 | the Store reads a per-machine share of the disk for local copies of a pack's large bytes (a key `buildcache.disk.share`, per mille) | a key no code reads is a promise not kept | none (the key is not declared until then)
BCACHE-N4 | `ActContext` names the run and the run tree of the act (Run's ids), and whether the act runs behind a fence that was proved, each proved by the core (or the fence's proof by a read verb of the pack `sandbox-runner`), not said by the caller | a caller's word must open no result to another | sentence 7 (second half: used only by the run tree that made it); reuse by another caller under the default of `buildcache.reuse`
BCACHE-N5 | a compare rule for a Name key with a declared order (`named_commit_and_proved_fence` stricter than `any` for `buildcache.reuse`; `vault` stricter than `account` when `buildcache.share` comes back) | a Name key's change has no direction today | none
BCACHE-N6 | a read of one kind's records by the exact value of a field (or by a prefix of their origin): `read_rows` with a field in its `Filter`; or, short of that, a row put in the same batch as a record may name that record as its source | a lookup by key needs a row no erase reaches | none (cost: the pack keeps one small row of ids beside each record; after the core's erase of a record that row stays, an id with no content)
  ANSWERED by the core's pages 14 and 17 (landings 29 and 41): the row of ids is put with `put_table_row_in_batch`, written from its record; no row of the pack stays after an erase. The read by a field's value is not needed now.
BCACHE-N7 | a call that tells whether the large bytes a shown row names are on this machine, opening none of them | a result with bytes missing here must not be served | none (the old rule "a dangling result is not served" is carried for the stretch asked for only)
