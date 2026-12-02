# verification: statements about code, each judged by a pinned checker

A statement is one sentence about the code, written as code in the repository's own language ("the decoder never
panics"). It is held at one of four rungs: a test (inputs someone chose), a property (inputs left free, a sample
runs), a specification (every input up to a stated bound) or a proof (every input; a checker accepts the proof).

- `verification.list` (read, at the repository's project): every statement of a tree with its rung, its bound, its
  assumptions, its last result as one sentence with six lines of what it does not say, `bites` and `next`. A
  statement no check ran on reads "not checked on this tree".
- `verification.raise`: one statement one rung up, as a task with the skill of that step and your cap. Its result
  enters the merge queue as a proposal; if it fails nothing changes and the task's result says what blocked it.
- `verification.try_faults`: the statement against the parents of commits that fixed a bug under it and against
  seeded faults; the verdict file carries `bites` (k of n caught).
- `verification.campaign`: a fuzz campaign with fresh seeds under your budget, off the merge path.
- `verification.keep_counterexample`: the plain test the adapter's `replay` wrote, entered as a change.

The referee: a change that removes a statement, changes its text, lowers a rung, a bound or a sample count, adds an
assumption (`sorry`, `admit`, `assume`) or moves a checker's pin is held for a person (`verification.person_sees`).
Adding statements, raising a rung or removing an assumption is never held. A result is never "bug-free".
