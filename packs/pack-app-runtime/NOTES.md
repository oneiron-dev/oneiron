# App collections

Install `app` by name. Each artifact owns an additive schema: a collection has a name,
a map of required fields (`String`, signed `Int`, `Number`, `Bool`), `indexed` and
`unique` field lists and a `default_audience`. A schema put cannot silently change the
constraints on existing data. Equality uses the string itself or JSON scalar text.
An index query reads a bounded key range, then checks the live revision and intent
of each candidate. No index entry is a document or a grant.

The artifact must be visible at the act's place. Memory writes every table row with
that source. A put or batch must name additional reads in `read_sources`; a batch's
list applies to every operation. A WriterOnly default binds the proved actor. A stream
uses its namesake collection's default, or ArtifactViewers if there is none. The pack
checks the stored audience even after the Gate has narrowed the view. Only a live
app row, never an internal change or index entry, can serve as an app read source.

`app.schema.get` returns `app.data.commit_window_ms` (250 by default). A caller may
coalesce operations for at most that window and send the elapsed `window_ms` with
`app.row.batch`. The body neither sleeps nor makes nested calls. A retry key is scoped
to actor and artifact and bound to the request. CAS uses zero for absence. Undo is a
new revision; a deletion and the released slots travel as inactive versions. A
concurrent write on another machine still follows the Store's BothStand rules.

`app.runtime.fuel` defaults to 1,000,000. Reads cost one unit plus one per range
candidate, including filtered entries. Writes charge request and staged bytes, source checks
and reindexing prior document bytes. An over-budget write returns PausedOverFuel
with an empty restart cursor and commits no data. Row queries resume with the returned
`resume_cursor`; stream reads use `after_seq` (the cursor as a big-endian sequence).
The range buffer holds at most 64 candidates including lookahead; it is not a result cap.

## Five-Loss Guard List

- **secret leaves**: An index cannot disclose a WriterOnly row to another member. Guard: `tests/app_runtime_suite.rs::per_row_audience_and_read_taint_barrier_prevent_laundering`. Break: in `src/body.rs`, `*writer == self.cx.actor.id` becomes `true`.
- **read/write beyond grant**: A writer cannot widen a named source by copying it. Guard: `tests/app_runtime_suite.rs::per_row_audience_and_read_taint_barrier_prevent_laundering`. Break: in `src/collections.rs`, `!input.audience.covers(&row.audience)` becomes `false`.
- **data loss**: A stale CAS cannot overwrite a newer row. Guard: `tests/app_runtime_suite.rs::schema_crud_unique_index_and_cas_conflict`. Break: in `src/collections.rs`, `expected != current` becomes `false`.
- **data loss**: Undo refuses to replace a superseding revision. Guard: `tests/app_runtime_suite.rs::group_commit_batch_writes_one_receipt_with_per_intent_undo`. Break: in `src/collections.rs`, `current.rev != intent.applied.rev || current.intent_id != args.intent_id` becomes `false`.
- **data loss**: An exhausted scan never reports completion. Guard: `tests/app_runtime_suite.rs::query_over_fuel_returns_explicit_paused_status_never_truncates`. Break: in `src/query.rs`, the line `self.pause(cursor);` is deleted.
