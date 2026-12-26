# consolidate: what the vault should now believe

This pack takes candidates (what a source says about a subject, each with its pinned source, passage and quote) and
the claims they touch, and decides what the vault should now believe: a new claim, more support for a claim that
stands, a replacement, an open conflict, or nothing yet. It also says how a claim loses standing. The pack decides and
Memory writes. Nothing is deleted.

- `consolidate.settle`: hand it the candidates `extract.candidates` gave you, unchanged, all inside one place. Each
  candidate is answered alone: supported, replaced, proposed, conflict open, held or refused, with the reason.
- `consolidate.cohorts`: the claims about one subject, grouped. A group is a proposal; likeness closes no claim.
- `consolidate.conflict.page` and `consolidate.conflict.settle`: the open markers, and the answer to one. A marker
  stays; its answer is appended.
- `consolidate.strength.page`: numbers that order work. Strength proves nothing.
- `consolidate.archive` and `consolidate.restore`: only your own generated claim that is live and approved, with
  nothing pending. A restore starts a fresh quiet window.
- `consolidate.revert`: one item of a round, or the whole round.

A claim a person stated is never closed by a round: its replacement waits as proposed.

`consolidate.demote` takes a claim at its seen version. Claims without a weight, confidence or stale
field use the withdrawal lever. A conflict without an explicit answer stays open. The archive checks
pending replacements and open conflicts even outside your view. A revert of a replacement restores
the original head and its author.

Predicate lists are comma-separated text, empty by default: `consolidate.single_valued_predicates`
allows automatic replacement, `consolidate.normalized_text_predicates` folds text for comparison,
and `consolidate.access_restricting_predicates` protects heads against lifting a restriction.

Settings that no verb reads yet (a change of one has no effect until its reader lands): `consolidate.cohort.floor`
(likeness needs the claims' vectors), `consolidate.stance.oppose` (a verdict), `consolidate.observed.min_observations`
and `consolidate.observed.min_sessions` (an observed preference's bar).
