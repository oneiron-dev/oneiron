# Needs of the core (pack `affect`)

id | the signature or behaviour you need | why, in ten words | which sentence it blocks
---|---|---|---
AFFECT-N1 | hear a change of EVERY claim (Memory's claim table, any pack's kind), told `Written`/`Changed` when its approval or belief changes: e.g. `d.hears_tables = vec![TABLE_CLAIM]` | a claim of any kind, approved, must arm its rating | 1, 3
AFFECT-N2 | `MemoryCalls::sources_of(&self, view, key: &RowKey) -> Option<Vec<RowKey>>`: a row's direct sources (`written_from`) that the view shows | a claim's evidence turns are its sources; nothing reads them | 1, 2, 3, 4, 5
AFFECT-N3 (known as G205) | `MemoryCalls::written_from_it(&self, view, source: &RowKey, table: &Name) -> Vec<RowKey>`: the rows of a table written from a source | a new reading must find the claims it is evidence of | 2, 5
AFFECT-N4 | the entry that hears (judged at the vault) arms a job of its own pack about a row of the pack's own kind that its view gives at a world's place, as a write of that row would be judged (today `gate.arm_refused`: a row its batch does not put must lie inside the vault-level place, and a world's place does not) | a new reading must arm the rating of its claim | 2

AFFECT-N2 and AFFECT-N3 are answered by the core's `MemoryCalls::sources_of` and `MemoryCalls::rows_written_from`
(shared core page 13, line 16): `affect.rate.pay` and `affect.coping.update` use them since the run after landing 22.
AFFECT-N4 was found by the same run: the entry that hears was written and is NOT declared, as it could arm nothing.

The lead checked AFFECT-N1 to N3 against the contract and filed them for the core (answer of Wed 2 Dec 2026, 06:07).
Known by id, not filed again: G45 (superseding a claim is no move of `MemoryCalls`: `affect.coping.update` is a
nested call of Memory's core verb; the withdraw half is answered, `MemoryCalls::withdraw_claim`, and used), G11 (a
search of claims by a field: the lookup reads every coping claim the view gives), G10, G134, G202 (the brief,
section 5). The core's `sources_seen` answers counts over a pack's OWN row's sources: it does not answer AFFECT-N2
(the KEYS of the sources of a claim of any kind).
