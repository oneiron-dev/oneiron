# library — a model plan, not inventory

Install `library` explicitly. Grant `library.plan.read` and, for a lead, `library.plan.put`
at the intended place. The plan at one place is independent of every other place.

* Read `{}` for the head, or `{"revision": digest}` for one saved revision. A revision
  outside the place is indistinguishable from a missing one. The budget is the live
  risky vault Setting `library.budget_bytes`, not a field of the revision. Unset means
  **not set**, with no cap; zero is a real cap. The display is in bytes.
* Put `expected` (null only for the first plan), `source`, `floor_bytes` and `entries`.
  Save the returned digest. A stale head refuses the whole update. To restore an old
  plan, put its contents against the current head. Only a direct Owner call may lower
  the floor, drop or unprotect a protected entry, or add, drop or alter an Owner take.
  `owner_take` references the Owner's decision, never permission to act.
* File order ranks entries. Each describes an original and optionally a smaller official
  build (repo, revision, format, optional size in bytes), Hub status (`Public`, `Gated`,
  `Gone`, `NoWeights`), optional alternative source, classification, evidence and rationale.
  Use single-line descriptions up to 4,096 bytes without credentials or wildcards.
  Use literal names and relative destinations (up to 200 bytes), not patterns.
  Give a Hub name or `org/name` and a single revision, not a range, URL or file path.
  Alternative and Owner references are catalogue references or public URLs, not local files.
  A stable `choice_id` names a model, not storage.
* `Public`, `Gated` and `Gone` entries with `held_description` contribute `original.size_bytes`
  to `held_bytes`. `Public` and `Gated` entries without `held_description` contribute the
  smaller build's size if present, else the original's, to `wanted_bytes`. Unknown sizes
  add nothing. `NoWeights` stays visible, contributes no bytes and cannot be proposed.
  Set `proposed` with a choice id, `proposal_rank` and positive size of the smaller build
  if present, else the original. The sum of all proposals must be at most the configured
  cap on put, even if a description claims a copy. A new cap does not hide old revisions.
  The floor is a minimum to preserve, not a claim of free space.

There is no file, account, acquisition or inference operation here. No description,
rank or byte total proves possession, availability, access, safety or permission.
