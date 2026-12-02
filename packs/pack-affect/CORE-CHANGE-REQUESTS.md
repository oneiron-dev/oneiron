# Needs of the core (pack `affect`)

id | the signature or behaviour you need | why, in ten words | which sentence it blocks
---|---|---|---
AFFECT-N1 | hear a change of EVERY claim (Memory's claim table, any pack's kind), told `Written`/`Changed` when its approval or belief changes: e.g. `d.hears_tables = vec![TABLE_CLAIM]` | a claim of any kind, approved, must arm its rating | 1, 3
AFFECT-N2 | `MemoryCalls::sources_of(&self, view, key: &RowKey) -> Option<Vec<RowKey>>`: a row's direct sources (`written_from`) that the view shows | a claim's evidence turns are its sources; nothing reads them | 1, 2, 3, 4, 5
AFFECT-N3 (known as G205) | `MemoryCalls::written_from_it(&self, view, source: &RowKey, table: &Name) -> Vec<RowKey>`: the rows of a table written from a source | a new reading must find the claims it is evidence of | 2, 5

The lead checked AFFECT-N1 to N3 against the contract and filed them for the core (answer of Wed 2 Dec 2026, 06:07).
Known by id, not filed again: G45 (superseding a claim is no move of `MemoryCalls`: `affect.coping.update` is a
nested call of Memory's core verb; the withdraw half is answered, `MemoryCalls::withdraw_claim`, and used), G11 (a
search of claims by a field: the lookup reads every coping claim the view gives), G10, G134, G202 (the brief,
section 5). The core's `sources_seen` answers counts over a pack's OWN row's sources: it does not answer AFFECT-N2
(the KEYS of the sources of a claim of any kind).
