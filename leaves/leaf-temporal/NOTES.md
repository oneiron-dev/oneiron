# leaf-temporal: notes

The workspace's one temporal phrase reader (O-064). It reads `today`, `last 2 weeks`, `3 days ago`, `next monday`,
`last couple of months` in a query or in running text, gives each phrase's byte span, and resolves a phrase to an
inclusive Unix-second range against a `TemporalReference` the caller hands in: the moment, the zone's offset east of
UTC, the first day of the week. It reads no clock, no file and no row, and names no crate of the workspace.

## Where it comes from

- The old reader: `crates/oneiron-contracts/src/temporal.rs` (lines 1 to 1002, its cases 1033 to 1323). It is a
  token grammar, not regular expressions: no regex crate is named.
- The body is the port that `packs/pack-claim-extraction` made of it (its `PORTED.md`, "The second pre-port
  (CE-PRE-4)"), moved here file for file (`lib.rs` was that port's `temporal/mod.rs`) with the same public names. That
  pack's own copy is gone: it reads this crate. What the test cut left of the old file's cases, in either copy, is in
  `src/tests.rs`, by name (the port added `_f30` to one: `direct_resolve_refuses_an_out_of_range_reference_time_f30`).
- Layer `values`, not `leaf`: the order check lets a pack name `core-pack-api` only, and lets a crate of values
  (`core-pack-api` is one) name values only. A pack reaches this crate as `core_pack_api::temporal`.

## What differs from the old reader

From the pack's port (kept): the zone and the first day of the week are handed in (`TemporalReference::utc(now)` gives
the old ranges exactly); a phrase over 256 bytes, a text over 1 MiB, a zone over 18 hours and a first day past 6 are
refused by name; `last month` and `last year` use the one month arithmetic (the old second copy had an `assert!` and
two `expect`s); the old `#[non_exhaustive]`, `Register` and `schemars` derives are not brought.

Added here:
- `BeforeEpoch`: a calendar range wholly before 1970-01-01T00:00Z is refused. The old reader clamped it to the one
  second `0..=0` and reported it `Used`, so `60 years ago` beside `yesterday` widened a query's window to 1970. A range
  that only starts before 1970 keeps its part after (`2828 weeks ago` read on 2024-03-15).
- `TooManyPhrases`: `temporal_hints_from_query` and `temporal_phrase_spans` report at most `TEMPORAL_MAX_PHRASES`
  (4,096) phrases. `temporal_phrase_steps` is the door for a text read in parts; its output is bounded by the text's
  ceiling (one step a token at most) and it never refuses on the count.

## Rules dropped

None of the old file's rules. `TemporalGranularity` (old lines 1003 to 1031) is the width of retrieval's temporal
score, not phrase reading: it stays with retrieval, as the pack's port already noted.

## Not here

- Absolute dates (`by the end of March`, `on 3 April`) and `in <count> <unit>`: the old reader never read them; the
  old sieve matched absolute dates with its own date patterns (claim-extraction's `sieve_rules`). Adding them is a
  new rule, not a port.
- Zone data (names to offsets, daylight saving): the caller hands in the offset in force at its moment (row BOOK-N1
  owns zone data).
