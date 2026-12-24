# The work-planning pack (`plan`)

A plan is made before a piece of work starts. Call every verb at the project the work belongs to.

Who may: an admin and a member of a project read (`plan.get`, `plan.forecast`, `plan.shape`, `plan.team.get`,
`plan.workflow.get`). The cut, the launch and the team are the project's lead's: the Owner's Grant names those
verbs for the lead, a person or an agent.

- `plan.cut` stores one cut of a goal into tasks: each task has a key local to the cut, one line, what it is to
  reach, what "done" means, and the keys of the tasks it waits on. A cut with a ring (`plan.cycle`) or with a key
  that no task has (`plan.unknown_key`) is refused and nothing is stored. A cut is written once; a changed cut is
  another plan. The cut names the role its tasks are made with (a milestone under a goal, a task under a
  milestone or with no goal) and freezes the need its children are started for. In `chosen` it may say more of a
  task: the `model` its child runs on, one of those its definition may use; or the `shape` of a team, by a token of
  `plan.shape` (`committee:3`), with its `members` by definition, each another one, and no definition of the task's
  own. With both, every member runs on the model.
- `plan.apply` makes the plan's tasks through `tasks.create`, each under a key made from the plan and the task's
  local key: sent again, it makes exactly the tasks that are missing. A task that stands under such a key and is
  not the one the cut describes stops the apply (`plan.task_not_the_plans`). `plan.withdraw` closes a plan that
  was not applied. Only the one who cut a plan applies it; who launches or withdraws it is the Gate's to judge,
  and a launch stays with the one who opened it.
- `plan.get` shows a plan, where it stands (cut, withdrawn, applied, launched), its tasks and its one launch.
- `plan.forecast` states, before a launch, the runs, the tasks, the expected spend and what the line has left. It
  is a quote and holds nothing.
- `plan.launch` holds no money and names no line: each child's paid call carries its own quote and line, and is
  judged where it is made. What the cut asked for the whole plan (`budget_ask`) is read back with the plan and
  stops no launch: the forecast is a quote and not a second cap. The launch writes its own row first (`plan.launch.open`,
  refused when it is called outside a launch), then starts one child for each task that names an agent definition
  and waits on nothing without a result, through `dispatch.spawn`. Sent again, it starts the children whose waits
  are done since; a child that stands is never started twice. It starts what the cut froze, for the cut's need. A
  model chosen for a task takes the place of its definition's list, for this one child. A team chosen for a task is
  started on it as `plan.team.start` does, in place of one child: a child for each member, who is told the team's id.
  Its lead is the one who launches: they take the task and record the pick. The power to launch covers the teams that
  a cut chose. The answer says in `started` what each child is: its task, its definition and version, its model, its
  shape, and for a member its team's id.
- Nothing is started for a cut that no spawn can carry (`plan.launch_not_as_reviewed`): a model that the task's
  definition does not name (the refusal gives the list), or names after another where a seat other than our own loop
  runs it (such a seat runs the first), a member whose newest version nobody admitted, a market (a cut names no
  referee: use `plan.team.start`), and models or a team chosen for the plan as a whole.
- A child may be a lead: it cuts, applies and launches a plan of its own. A worker may do what both its own
  definition and its lead may, and no more.
- `plan.shape` ranks the shapes of a team for a need, solo first: the lead decides, a committee, a vote, a market,
  a rotation.
- `plan.team.start`, `plan.team.vote`, `plan.team.submit`, `plan.team.record`, `plan.team.get` keep a team at work
  on one task. One lead has one team on a task; it is started at the task's own place, by its lead, and names no
  lead's run. The team, each ballot and the pick are rows written once. A vote is counted when every member has
  voted. A submission states no harness and no model. A submission that was not picked is archived and still
  read. The lead's pick is written as the task's result through `tasks.finish` (the lead holds the task): the
  result names the picked submission and copies none of its words. A task that is done takes only the pick its
  result names (`plan.pick_not_the_tasks_result` otherwise).
- A market's referee is fixed at the start. Every submission is a candidate of its own. A verdict names its
  candidate and the referee's sealed run, and counts only for what that run proved: nothing hands this pack that
  proof yet, so every verdict is refused (`plan.verdict_not_proved`) and no score is taken on a caller's word.
  The lead's or an Owner's other choice is logged beside the referee's result and moves no award. The lead's
  record that names nobody closes the market: its award is settled once, and after it no submission, verdict or
  override is taken.
- `plan.workflow.save`, `plan.workflow.get`, `plan.workflow.run` keep a named, ordered list of agent definitions
  with its revisions; an edit is made at the workflow's own place. A run names the revision and carries no
  money; it makes one task for each step, each waiting on the one before, and starts the first step.
  `plan.launch` of the plan the run answers starts each later step once the step before it has its result.

## Peer work (`team-peer`)

Choose `peer` for near-identical local jobs at small width (`peer:2` means two peers). Small is advice, not a
width cap. The project leader owns a milestone and its child tasks. Peers use the shared task board instead of
ballots: take separate children and finish each with its own result. There is no submission to pick. The leader
checks the combined result. To switch shape, account for open work first, then put only the remaining work on a
fresh parent task. Do not change the shape of a team in place.

The workflow ships as `skills/team-peer/SKILL.md`. Installing `plan` does not activate it. For a personal copy,
call `skills.save` as a person with the file alone. Edit the instructions and save again under the same name,
without a version label. The content names each version; `skills.get` can still read the old one by id.
`plan.shape` reads the compiled seed, not your personal versions.
