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

## Jobs: asked for here, run by the GPU queue

A lead asks for a run with `library.job.request`, an operator approves it with
`library.job.approve`, and its one end comes back with `library.job.return`.
`library.job.read` shows the limits, the counts and the jobs of its place. The pack books
and runs nothing: an approved job becomes the ordinary bound ticket of the GPU jobs pack,
which places it under its own checks.

* A request is ids and digests: the ticket, the preset, the pinned workload, the design
  (the plan's revision, the plan entry, the rule, one digest under each evidence role),
  the request note and its version, the machine, the goal, the longest run and the return
  path. Draw the design from the plan's head. A role is a plain literal name; the words of
  the research stay where they are kept.
* There are two presets, `Gpu` with a number of GPUs on the one machine and `Facts` with a
  number of facts and no GPU. Each names a pin that exists; neither is a kind of work.
* A request is held and gives nobody leave to run. The Owner approves, or whoever holds his
  Grant that names `library.job.approve`: no role carries it and no other pack can call it.
  An approval names the job's snapshot. The plan entry, the machine and the limits are
  judged again at that moment, and the job is reserved in the same commit.
* The limits are risky vault Settings: `library.job.gpu_ms_per_day`, `library.job.active`,
  `library.job.run_ms_per_job`, `library.job.facts_per_day` and `library.job.gpu_machines`
  (machine ids in lower-case hex). Unset means **not set**, with no cap; zero and an empty
  list are real caps. The pack has no figure of its own.
* Limits are judged over the whole vault. A hold counts against the day while more is asked
  for and takes no active place. An approved job counts in full from its approval until
  24 hours after it came back.
* What was asked for is never written again. The same request, approval or return made again
  answers the same and writes nothing; another one under the ticket is refused. A result
  comes back as its handle and digest, an order without one as the word it ended in. A held
  job can be given up with such a word. For another run, ask under a new ticket.

There is no file, account, acquisition or inference operation here. No description,
rank or byte total proves possession, availability, access, safety or permission.
