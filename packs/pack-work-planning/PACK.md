# The work-planning pack (`plan`)

A plan is made before a piece of work starts. Call every verb at the project the work belongs to.

- `plan.cut` stores one cut of a goal into tasks: each task has a key local to the cut, one line, what it is to
  reach, what "done" means, and the keys of the tasks it waits on. A cut with a ring (`plan.cycle`) or with a key
  that no task has (`plan.unknown_key`) is refused and nothing is stored. A cut is written once; a changed cut is
  another plan. The cut names the role its tasks are made with: a milestone under a goal, a task under a
  milestone or with no goal.
- `plan.apply` makes the plan's tasks through `tasks.create`, each under a key made from the plan and the task's
  local key: sent again, it makes exactly the tasks that are missing. `plan.withdraw` closes a plan that was not
  applied. Only the one who cut a plan applies, launches or withdraws it.
- `plan.get` shows a plan, where it stands (cut, withdrawn, applied, launched), its tasks and its launches.
- `plan.forecast` states, before a launch, the runs, the tasks, the expected spend and what the line has left. It
  is a quote: only the cap of the line stops a launch.
- `plan.launch` starts one child for each task that names an agent definition, through `dispatch.spawn`.
- `plan.shape` ranks the shapes of a team for a need, solo first: the lead decides, a committee, a vote, a market,
  a rotation.
- `plan.team.start`, `plan.team.vote`, `plan.team.submit`, `plan.team.record`, `plan.team.get` keep a team at work
  on one task: the team, each ballot and the pick are rows written once. A vote is counted when every member has
  voted. A market's referee is fixed at the start: only its verdict, with the digest fixed then, scores; the lead's
  or an Owner's other choice is logged beside it and moves no award. A submission that was not picked is archived
  and still read.
- `plan.workflow.save`, `plan.workflow.get`, `plan.workflow.run` keep a named, ordered list of agent definitions
  with its revisions and launch it in order: one task for each step, each waiting on the one before.
