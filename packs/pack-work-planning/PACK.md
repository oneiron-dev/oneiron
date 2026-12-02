# The work-planning pack (`plan`)

A plan is made before a piece of work starts.

- `plan.cut` stores one cut of a goal into tasks: each task has a key local to the cut, one line, what it is to
  reach, what "done" means, and the keys of the tasks it waits on. A cut with a ring (`plan.cycle`) or with a key
  that no task has (`plan.unknown_key`) is refused and nothing is stored. A cut is written once; a changed cut is
  another plan.
- `plan.apply` makes the plan's tasks through `tasks.create`, each under a key made from the plan and the task's
  local key: sent again, it makes exactly the tasks that are missing.
- `plan.forecast` states, before a launch, the runs, the tasks, the expected spend and what the line has left. It
  is a quote: only the cap of the line stops a launch.
- `plan.launch` starts one child for each task that names an agent definition, through `dispatch.spawn`.
- `plan.shape` ranks the shapes of a team for a need, solo first: the lead decides, a committee, a vote, a market,
  a rotation.
- `plan.team.start`, `plan.team.vote`, `plan.team.submit`, `plan.team.record` keep a team at work on one task: the
  team, each ballot and the pick are rows written once. A market's referee is fixed at the start.
- `plan.workflow.save`, `plan.workflow.get`, `plan.workflow.run` keep a named, ordered list of agent definitions
  and launch it in order.

Call every verb at the project (or the task's place) the work belongs to.
