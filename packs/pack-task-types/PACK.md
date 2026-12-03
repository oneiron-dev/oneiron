# tasktype: the learned tree of task types

What kind of task is this? This pack answers it once, for every reader: model routing, the critics, attribution and
the planner read the same answer and none keeps a copy of the tree.

- The tree starts with seven types under the root: generate, refine, solve, research, judge, build, negotiate.
- Types split when their tasks disagree on a decision (the winning pattern, the winning model, the critic to trust)
  and merge when siblings agree, never by topic. Every change of the tree is a new version beside the old one; a
  placement names the version it was made in.
- Each world of the vault has its own tree, from the same seed: a change proposed in one world changes that world's
  tree and no other.
- A type's id: the root and the seven seeded types have one id in every world; a type a world's tree made (a split,
  a merge, a promotion, a person's authored tree) has an id of that world, so two worlds' types never share one.
- A project shares its world's tree until its receipts diverge; then it holds a fork that names the version it left.
- How to place a task: read its line and its brief and pick the one type whose tasks it is like. When you are unsure,
  answer the root: unsure uses the root, and a missing type is never allowed.

Verbs: `tasktype.place`, `tasktype.pin`, `tasktype.unpin`, `tasktype.tree.propose` (writes); `tasktype.of`,
`tasktype.tree.read`, `tasktype.path` (reads).
