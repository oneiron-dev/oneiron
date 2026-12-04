# linear

Mirrors a task of the vault to one Linear issue and back. Title, description, priority, assignee and status go to
Linear; from Linear only the title revises the task's line, and the description, priority, assignee and status stay
on the link as Linear's (an inbound status ends no task, an inbound assignee sets no holder). The task's identity,
what it waits on, its results and "ready" stay the vault's. A field changed on both sides overwrites neither side:
the clash is kept on the link until a person edits one side.

- The Owner names this pack the tracker of tasks (`tasks.tracker.filler` = `linear`) only once the run that revises
  the line at the edit number tasks tells has landed in the build he runs.

- `linear.bind` binds a task to an existing issue, or marks it to be created by the next push; `linear.unbind` drops
  the link (the issue stays in Linear).
- `linear.push` sends one task to Linear now (a send: it asks as the Owner's rows say). The tasks pack's port
  `tasks.tracker` reaches `linear.task_changed`, which only notes that a push is owed.
- `linear.pull` (a job) reads the team's changed issues and applies each through `linear.apply`.
- `linear.mapping` and `linear.provenance` read a task's link and its events.
- With no team set (`linear.team`), the pull and the push do nothing.
