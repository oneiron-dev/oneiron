# Memory's index kernels (`crates/memory/src/index/`): notes of the builder

Second pass (wave 3): this file is the record of the kernels as first built. What the join with the rows changed (the
sources' marks in every entry and in the partitions, one `Upkeep` per batch, `WORK_INDEX_OWED`, `vector_fill` as the way at
`tick`, the index kinds and purposes in the crate's lists) is in `crates/memory/NOTES.md`, part "Second pass". The items for
"the rows builder" under "For the lead" below are done.

Builder: Claude Opus 5.5, job core-trial-build, Sun 29 Nov 2026. Specification: DESIGN.md 3.5 ("The indexes stay with Memory;
ranking is a pack"), 4.1, 4.3 items 4 and 5; S1-Q2 answer A; step 2, 3.7, 3.8, 4.4, 5.2 R4 and R14; step 3, 1.3 (ST-3) and 1.5
(ME-8, ME-10); LIFT-MAP.md sections 2 to 4.

## Built

- **Seven index tables under `memory.index`**, each also the name of its one kind (`index_kinds()`): `row` (the per-row list),
  `words.posting`, `words.document`, `words.count`, `graph.edge`, `vector.text`, `vector.entry`. Every entry carries the indexed
  row's key, place, written moment and level (`IndexedRow`), so a search narrows without reading the row. Every entry's Store
  place is the indexed row's place (a count row's is its partition's place).
- **`Upkeep`**, the one builder of index changes, for any number of rows in one batch. `entries_for` and `remove_entries` are
  one-row uses of it. It reads the old entries through the view, deletes them in the batch, writes the new ones, carries the
  shared counts through every row, and expects every index row it read to be unchanged at the apply (`Absent` when it was not
  there). A batch built on a moment that another commit has passed is refused as `store.stale`.
- **The word index.** The word rule, version 2 (`tokenise`): the surface tokens of the workspace's multilingual analyzer in
  its portable lanes and, for text written without spaces (Japanese, Chinese, Korean), its character n-grams; the same rule
  cuts a row's text and a query's words. One posting per (term, row) with the term's frequency and the row's length; one word
  document per row; the counts (documents, total length) per partition = (table of the indexed rows, place, level). BM25
  (k1 1.2, b 0.75, IDF `ln((N - df + 0.5) / (df + 0.5) + 1)`).
- **Erase from the row key alone (ME-8).** The per-row list, keyed by the row key, names every posting (by the term's
  fingerprint), the word document and its partition, and every edge. The text and vector entries sit at keys made from the row
  key. `remove_entries` takes every entry out and every count back; a partition whose last document goes loses its count row.
  Removing again changes nothing (ME-10): its batch has no delete at all.
- **The vector index.** When the kind declares a vector, `entries_for` writes a text entry (the text, its fingerprint) and owes
  `WORK_VECTOR` with the encoded row key. `vector_fill` / `fill_vector` read the text entry, ask the embedder, and give the batch
  that writes the vector entry with the text entry's place, moment and level, expecting the text entry at the version read. A
  rewrite with the same text keeps the vector (rewritten with the new place, moment and level) and owes no fill. No embedder
  answer: `None` (`VectorFill::NoAnswer`); the word index and the walk answer meanwhile.
- **The graph.** Each edge of a row is kept twice (under each node). `graph_walk` returns the distribution after the
  requested number of steps (at most 64), heaviest first, ties by id. Distinct seeds start in equal shares. The `_with`
  forms take `WalkOptions` and positive finite seed weights; repeated weights for one seed add. Restarts use the same
  shares as the start. By default, each step returns 0.15 of each node's mass to the seeds and sends 0.85 along one
  distribution of visible neighbours. Sum both directions per neighbour, keep the 256 heaviest (ties by id), then
  normalise in id order. A node with no such neighbour or with mass below 1e-6 returns all its mass to the seeds instead.
  At a deadline, unexpanded nodes keep their mass. A body's walk (`graph_walk_narrowed`, `graph_walk_shown`) also asks
  for the rows: it crosses an edge only where its reader is given the edge's own row and the entity at its other end,
  and a seed the reader is not given starts nothing. `graph_walk` (Replica's) goes by the entries alone.
- **The places a caller names** (`Query::inside`, and `inside` of a body's walk; row
  `recall-and-search-narrow-inside-places-on-the-callers-word`). Held to beside the reader's own narrowing
  (`Narrowing::Inside`) and in the same step, by the place each entry carries of its row: an entry outside is never counted,
  scored or crossed, so every number is that of a vault that holds no row outside. The packed index passes over the facets of
  such places whole. It narrows and never widens: a place the reader may not read gives nothing and says nothing. A narrowed
  search keeps no sum of its corpus and scans its vectors.
- **`search`.** Narrows first, then scores, then cuts (C71). Every number is over admitted entries only: each term's document
  frequency (its admitted postings), the document count and mean length of the corpus (see TRIAL[memory-index-2]), each
  vector's similarity (its own vector alone). Score = BM25 + cosine similarity where above zero. Order by score, then row key;
  cut to `limit` (0 gives none). Ranking beyond this is a pack's (`OPEN[S1-Q2]`).
- **An act's deadline** (row `an-acts-deadline-cuts-the-cores-reads`). The word search (over the packed index and over the
  index rows), the vector search (its scan and its beam), the walk and a page of the newest ask the view for the time
  (`View::past_deadline`) before each further piece of their work, and only where there is more of it: a lot of 128 rows or
  postings, a document, a node. On a yes they stop and answer with what they found by then, never with an error. Of that
  the best 20 are looked at whatever the time (`View::has_time_for`): a search cut short gives its best rows, and a list
  read page by page goes on. The hits a question reads back are looked at so by the turn reader itself, before each one
  (`read::read_back`), for every caller that says it reads while the act has time and not the whole (`read::HowFar`). The
  sum of a part of the corpus is never handed over to be kept. A view that was given no deadline says no each time, and
  every read is the one it was (`index/tests/deadline.rs`: each read cut at every look it takes).
- **Tests (16, all pass)**, among them: `me_8_after_removal_no_index_row_names_the_row_and_the_counts_are_as_before`;
  `a_reader_who_may_not_see_a_row_gets_the_hits_and_scores_as_if_it_did_not_exist` (hidden by place, by level and by window;
  for a reader for all time and a reader from a moment on; hits and scores equal bit for bit, the walk too; a reader who sees
  the row gets other numbers, so the test can tell); `fill_vector_gives_none_for_a_marker_whose_row_was_removed`;
  `entries_for_twice_for_a_changed_row_leaves_one_set_of_entries`; `the_walk_is_the_same_on_two_runs_and_heaviest_first`;
  `st_3_a_vector_made_for_an_older_version_is_not_written`; `me_10_removing_entries_again_changes_nothing`.

## The three trial points, plainly

1. **Can "narrow before any count" be exact with shared counts?** Not with a count per table: it includes rows the reader may not
   see, and nothing short of reading each document corrects it. Today's engine narrows the document frequency under a clamp but
   keeps the vault's document count and mean length (`crates/oneiron/src/bm25/scoring.rs:1-10`), so a hidden row still moves
   every score a little. Built exact here, at this cost: (a) document frequency is never a stored number; it is counted from the
   admitted postings, which scoring reads anyway (no extra cost); (b) the document count and total length are kept per partition
   (table, place, level), and a reader's sights take a partition whole or skip it by its place and level (one read of one count
   row per partition of the queried tables); (c) where a sight holds the partition only for a time window (a room member "from
   now on"), that partition's documents are counted one by one: a scan of every document entry of the partition, per search.
   On the write side: every write into a partition rewrites its one count row, so two batches built on one moment for the same
   partition conflict (the second is refused stale and must be built again), two rows of one batch need one `Upkeep`
   (TRIAL[memory-index-1]), and the count rows cannot travel (two machines' counts cannot be merged), so each machine makes its own.
2. **Can an erase reach every entry from the row key alone?** Yes, through the per-row list and the two keys made from the row
   key; tested. Two things are outside the index's reach and stay after the erase: the vector marker (its key is the row key;
   a batch cannot clear a marker, so it stays until `tick`, where the fill finds nothing owed and the Gate clears it), and the
   Store's feed, which keeps the key of every deleted row. Keyed by the term's text, the deleted postings would leave the erased
   row's words readable in the feed; they are keyed by the term's fingerprint instead (TRIAL[memory-index-5]). A fingerprint of a
   common word can still be guessed from a word list, because Memory has no vault secret to key it with.
3. **Does the marker rule (ST-3) fit a vector fill when the row changed in between?** Yes, with two guards, each tested alone. The
   token: a newer write owes the work again, the Store rewrites the marker with a new token, and the old worker's clear is refused.
   The fill's expectation on the text entry's version: every rewrite of the row rewrites the text entry (its stamp changes), and a
   removal or a kind without a vector deletes it. The token alone misses one case: a newer version whose kind no longer has a
   vector owes nothing, so the token stays; the expectation catches it. One gap is in the fixed interface: `fill_vector`'s `None`
   means both "nothing owed, clear the marker" and "no answer, keep it" (TRIAL[memory-index-6]).

## Not built as designed

- **TRIAL[memory-index-1]: `Upkeep` beside the per-row `entries_for` and `remove_entries`.** The fixed interface gives one batch
  per row from one view. Two such batches made from one view and joined in one batch each count their row from the same count
  row, both expectations hold, and the second put overwrites the first: one row of two is counted (pinned by the test
  `trial_two_entries_for_on_one_view_joined_in_one_batch_count_one_row`). The same holds for a delete and a write in one batch.
  Built: `Upkeep` (`index`, `remove`, `finish`), which carries the counts through every row of one batch. The fixed functions
  stay, as one-row uses of it.
- **TRIAL[memory-index-2]: counts per (table, place, level), not "document count per table".** The task named a count per table.
  A count per table cannot be narrowed exactly (point 1 above). The per-table count is the sum of a table's partitions.
- **TRIAL[memory-index-3]: the vector search is an exact scan by cosine, not today's graph kernel (`src/hnsw/`).** Allowed for the
  trial, and more than that: an approximate graph index cannot give "the same hits as if the row did not exist" (R4). A hidden
  row's vector shapes its neighbours' link lists, and so which rows a beam reaches; with a narrow reader the beam also returns
  fewer than `limit` admitted rows. A lift would cost about 2,400 lines of graph code (`insert.rs` 835, `search.rs` 521,
  `storage.rs` 410, `rebuild.rs` 247, `one_way.rs` 216, `delete.rs` 119, `types.rs` 93) and about 800 of distance and entry-point
  code (`crates/oneiron-retrieval/src/distance/prepared.rs`, `hnsw_entry_point.rs`), with `heed` and `half`, rewritten onto
  Store rows. Its neighbour lists are shared rows like the counts: every insert and every erase rewrites up to M neighbours' lists
  (conflicts as in point 1), and an erase must repair the inbound links, one-way links included. With it, R4's promise for vectors
  would have to read "never returns, scores or counts a hidden row" instead of "as if it did not exist". That is his to choose.
- **TRIAL[memory-index-4]: the index keeps a copy of the row's text.** The fill runs after the write, at `tick`, and the core
  cannot read a pack's row body (the body is the pack's own serde type; a kind's declaration does not say where its text is). So
  the text handed in with `IndexDoc` is kept in `memory.index.vector.text` until the fill, and for a later one. It is one more
  carrier of the row's content; an erase reaches it by the row key.
- **TRIAL[memory-index-5]: postings are keyed by the term's fingerprint (`memory.index.term`), not its text.** The Store's feed
  keeps the keys of deleted rows (`FeedEntry.key`). The per-row list holds the fingerprints too, so it is no second copy of the
  row's words.
- **TRIAL[memory-index-6]: `vector_fill` beside `fill_vector`.** It gives `Filled(batch)`, `NothingOwed` (the Gate clears the
  marker) or `NoAnswer` (the Gate keeps it). `fill_vector` maps both of the last two to `None`, as fixed.

## Open questions and choices marked

- `OPEN[S1-Q2]` on `search`: answer A built; under B this search and its narrowing leave the core.
- `CHOICE[C71]` (narrow before any cut, count or score), `CHOICE[C74]` (the embedder is a port with a working empty state;
  Replica calls the walk directly), `CHOICE[C48]` (the fill is work owed by a marker, drained at `tick`).
- Mine, where the design is silent (no id): the word rule v1; the blend (BM25 + similarity above zero); `limit` 0 gives none;
  ties by row key; the walk's edges count both ways, seeds weigh the same by default, a node with no seen edge sends its mass back to
  the seeds, at most 64 steps; an edge to itself or with a weight that is not a positive finite number is not indexed; two edges
  of one row between the same nodes are one; a row of a table under `memory.index` is never indexed; every index kind but the
  vector stays on one machine; no index row is taken from a saved image (`OverLive::NotImaged`).

## Invariants not tested here

- ME-8, the part "in the same transaction as the purge": the Gate joins `remove_entries` onto the purge's commit. Tested here:
  that the batch takes every entry out.
- ME-3, ME-5, ME-12 (the two commits of an erase), ME-4 (no row made again by an arrival), ME-6 (every machine confirms): the
  Gate's and Replica's. An arriving vector for a row this machine has erased must be refused there.
- ST-2 (whole or nothing), ST-3's store half (the clear by token): the Store's; used, not tested, here.
- ST-6 (off-record bytes reach no index): the Gate must not call the upkeep for an overlay row.

## Lifted

Nothing copied. Taken as rules from today's engine (the old repository at the commit the files below are cited from):
- BM25's k1 1.2, b 0.75 and its IDF form: `crates/oneiron-store/src/config/bm25.rs`, `crates/oneiron/src/bm25/scoring.rs`.
- One posting per (term, row) and a per-row list read to delete exactly those: `crates/oneiron/src/store/text_index/index.rs`
  (`deindex_text`).
- The walk's round (spread `1 - alpha` along weights normalised over the edges that passed the reader, `alpha` back to the
  seeds; a hidden edge out before the normaliser) and alpha 0.15: `crates/oneiron/src/ppr/walk.rs` (`run_ppr_rounds`),
  `crates/oneiron/src/ppr_community/bridge.rs`.
Left behind: the multilingual analyser (ICU, stemmers, segmenters), BM25F fields, prefix expansion, recency, room-union
statistics, the walk's per-kind weights and affect multiplier, the vector graph.

## Left to build

- Per-kind edge weights for the walk. `Indexed` has no field for kinds of edge.
- A vault-keyed term fingerprint (needs a secret Memory does not lean on).
- A cap on how many nodes one walk may visit.

## For the lead

- **The rows builder**: index through `Upkeep` (one per batch) or `entries_for` (one row per batch only); join
  `remove_entries` onto a delete, an erase's purge and a retention drop; add `index::index_kinds()` to Memory's `kinds()`.
- **The upkeep needs the Gate's whole view**, not a reader's narrowed one: through a narrowed view a count row or a per-row list
  may be hidden, and the batch would be refused stale or count wrong. `search` and `graph_walk` narrow by the `ScopeValue`
  themselves and take either view.
- **`IndexDoc.written` must be the moment the Gate stamps** (`Stamp.when`): the index narrows by it, the row view by the stamp.
  Today the caller must know that moment before the commit; the Gate should read the clock once and use it for both.
- **The Gate's `tick`** drains `WORK_VECTOR` with `vector_fill`: `Filled` → the batch plus `Op::Clear` with the token taken;
  `NothingOwed` → the clear alone; `NoAnswer` → keep the marker. A stale refusal: take the marker again later.
- **The Gate's `receive`** runs the upkeep for an arriving ordinary row in the same commit (index rows stay on one machine).
  Vectors travel; their order of arrival against their row does no harm (the same-text vector is kept).
- **The Store**: its feed keeps the keys of deleted rows (row keys, edge node ids, term fingerprints) and a batch cannot clear a
  marker; seam 8's "what an erase cannot reach" should list both, or the Store should drop an erased row's keys from the feed.
- **A restore over a live vault**: index kinds are `NotImaged`, so the entries of the rows it keeps must be made again (work owed).
- **The Gate's `open`**: add `index::INDEX_PURPOSES` (`memory.index.term`, `memory.index.text`) to the check of purposes.
- **The fixed interface**: I suggest `Upkeep` and `vector_fill` become its items (TRIAL[memory-index-1], [memory-index-6]).
- **For him**: whether R4 for vectors may be weakened to "never returns, scores or counts a hidden row" when an approximate index
  is needed for size (TRIAL[memory-index-3]).
- Outside crates added: none.

## Size

- Code: 959 lines (`mod.rs` 248, `upkeep.rs` 253, `words.rs` 213, `vector.rs` 139, `graph.rs` 106). Tests: 458 lines (`tests.rs`).
- `nice -n 10 cargo check -p core-memory`: 8.5 s from cold (with the lower crates), 0.4 s after a change to this module.
  `nice -n 10 cargo test -p core-memory`: 6.6 s to build the tests the first time, 0.6 s after; the 16 tests run in 0.01 s.
