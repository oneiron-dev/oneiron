# savedquery: standing questions over entities

Keep a question such as "which contacts live in Berlin" and keep its answer true as the evidence changes.
- `savedquery.put`: a query over one kind of entity, at the call's place: a hard filter (JSON: all, any, not, field,
  claim, edge_exists, task_owner) and a matcher. An operator that compares entities (top_k, rank, percentile) is refused.
- `savedquery.evaluate`: work the verdicts out now, for one entity or a page. The same evidence is never judged twice.
- `savedquery.sweep`: evaluate and report each turn as a change, "entered" or "left", once for each epoch.
- `savedquery.verdicts`, `savedquery.changes`, `savedquery.read`, `savedquery.health`: read what the reader may see.
  A verdict and a change are shown only to a reader of the evidence that decided them. A "left" is shown only to a
  reader of what decided the "entered" it ends.
- `savedquery.pause`, `savedquery.resume`, `savedquery.archive`: each names the version of the query you read; another
  one is refused as stale. `savedquery.watch.set`, `.clear`, `.list`: a watch on one row says whether it changed.
