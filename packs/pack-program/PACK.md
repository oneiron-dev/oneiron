# program

The Engine runs a builder's program in its worktree and keeps the run.

## The fence and the host's limits
Only an Owner's own direct `program.run` runs as the host's user without the fence. A seat's run and calls
from another body go through the sandbox runner behind the Linux Landlock fence `host.fence.linux_landlock_run`.
The base fence permits reads of the worktree and selected system folders, writes only in the worktree and
no sockets. The host can supply a seat's tools, Git access, scratch space and local door access. If the host
cannot prove the fence, the run reads `not started` with the refusal. The receipt and `program.read` show
the fence and what was admitted. A cached step records the fence as proved only if the host both names it
and reports `fence_proved`.

The risky Setting `program.run.admit` lets the Owner admit extra access
at the vault or project: space-separated `read:<folder>`, `write:<folder>`, `tmp:<folder>` and `sockets:local`.
The default is empty. A seat cannot grant itself more in its request.

The host uses nine more risky Settings at the vault or project. Only the resolved admission settings
reach the runner. A caller cannot set a memory limit through run arguments or environment variables.

| Setting | Default | What it controls |
| --- | --- | --- |
| `program.run.memory_bytes` | 0 | A positive byte count narrows the host's per-process address space ceiling for fenced runs. Zero keeps the host ceiling. |
| `program.funding.max_new_spend` | 0 | Maximum new spend; none by default. |
| `program.admit.min_disk_headroom_bytes` | 2 GiB | Disk space to leave free. |
| `program.admit.min_ram_headroom_bytes` | 1 GiB | RAM to leave free. |
| `program.admit.stale_report_ms` | 60000 | Age in milliseconds at which a resource report goes stale. |
| `program.admit.stale_policy` | `reprobe` | How to handle a stale report. |
| `program.admit.rank_order` | `home_prepaid_warm_first` | Order of preference among eligible machines. |
| `program.stall.policy` | `inspect_checkpoint_terminate` | How to respond to a stalled job. |
| `program.stall.zero_progress_ms` | 300000 | Time without progress before treating a job as stalled. |

## Runs and files

- `program.run` (the verb that runs): the caller gives a plain work id, the worktree (a folder on the machine whose door
  is asked), the command (one line for `sh -c`), the expected output and the environment pairs to pass through. The run
  is kept at once as `Running` with who asked, what and where; the program is started by the host at its next turn,
  through the port `program.process` in that folder, subject to the fence and admission rules above.
  A work id takes any number of runs; each is its own receipt (named by the act it was asked under, numbered under the
  work id), and holds the commit the host read in the worktree before the program started and whether its tracked files
  differed from that commit.
- `program.read` (the verb that reads a run): the newest run under a work id: who, the machine, the worktree, the command,
  the commit, the exit code, the seconds, the output's last lines, and how it reads: `done command passed` (exit 0 WITH
  the expected output; only then `passed`), `did not print what it should` with the first line that differs, `exited
  <code>`, `ended by a signal`, `not started`, `cut` (the run's end was not confirmed), `stopping`, `stopped` or `running`.
  The expected lines must be the last lines of standard output, ignoring blank lines and trailing whitespace.
- `program.receipts`: every run under a work id, the first first.
- A KEPT JOB (`program.run` with `job`): the same run, kept, fenced and read in the same way, for a command that takes
  longer than the turn that starts it. The start answers the job's name (the receipt of its run) and the room its end
  will be told in: the one at the act's place that the starter is in; with no such room its end wakes nobody, and the
  start says so (`wakes_in` null). When the program ends the job end is written there once (`talk.turn.job_end`),
  addressed to the starter, naming the job, its work id, how it reads and its last line. A fork of a resident is the same
  person, so its job wakes the resident. Use `program.read` with `{"work", "output": {"from", "len"}}`
  to read combined output during or after the run (`Running`, `Ended`, `Stopped` or `Cut`). Offsets and lengths are
  in bytes, at most 64 KiB at once; continue at `next` up to `total`. The host keeps up to the first 64 MiB per job
  in the vault's `program-logs` folder across restarts. A machine with no log returns no stretch. The receipt still
  carries the last lines.
  THE STEP: `job.inputs` names the files and folders of the worktree the command reads, and makes the run a step of the
  build cache. The key includes the inputs the host reads, command, environment pairs, OS, architecture, fence,
  admissions, any positive memory cap and the host's `rustc`, `cargo` and `cargo-blink` versions (or `absent`,
  probed once per host process). An unchanged step is answered `served` with the kept exit code and log lines:
  nothing starts and no run is kept. Only exit 0 with unchanged inputs is stored. The cache takes up to the first
  4 MiB of the log, or the last lines if the log is unavailable. Files a run makes are not kept.
  What the end could not do (wake the starter, store it) never costs the run its end: `undone` says it, with the word.
  THE OWNER IS ASKED FIRST: both are work this pack starts by itself, and such work asks, unless the Owner's mode row
  says that reversible work never does. The run's end does not wait for him: `undone` names what waited then, and his
  yes does it.
- `program.stop` (the verb that ends a run): the job's name. The host ends the run's whole group of processes: TERM, and
  KILL to what is left when the program has ended or after five seconds. The run ends as `stopped`, with who stopped it
  (`stopped_by`), and is told as any end; it has no exit code and is not stored. The one who started it stops it; anyone
  else needs the act power `program.power.stop`, which no role's preset holds (without it the Owner is asked), and
  another verb never stops for anyone but the starter (`program.not_the_starter`). A run that ended before the stop
  reached it reads as it ended.
- `program.file_read`: a separate direct Grant (no role default; neither needs nor gives `program.run`).
  `program.form.file_read` names an operator-bound alias, an admitted relative path and either no commit for a
  document or the full pinned commit for a tracked regular Git blob. The local `program.files` port has only
  `program.files.read` (`/program/files`), bound to the proved person and place. No binding, no read.
  `program.form.file_result` returns untrusted UTF-8 `content` and its length in `bytes` to that caller, unkept.
  The vault Setting `program.file_bytes` limits each object once the Owner sets it, and larger reads then fail whole;
  while it is not set an object of any size is read. No writes.

## Builder turns
- `program.builder.claim`, `program.builder.plan`, `program.builder.edit`, `program.builder.check`,
  `program.builder.hand_in` and `program.builder.end` (what the program of a native builder does to its one task): each
  is one act of the builder's, with its own receipt, and is refused by itself; the program catches the refusal and goes
  on. The caller gives the words of a plan, a hand-in or an end, and the text an edit replaces. The task, the file, the
  commands and which act may follow which are the host's: behind the port `program.builder` it answers what an act does
  next (`program.builder.next`, which changes nothing) and runs an edit before its act ends (`program.builder.run`). An
  act makes its calls (`tasks.take`, `program.run`, ...) as the caller, under the caller's own Grants at their places,
  through `program.builder.within`, which nobody else may call. A check only starts with its act. With no program of the
  caller's own open turn running, every act is refused `program.no_builder_turn`.
- `program.builder.stood`: where the caller's last act left its work, for the harness that ran the program.

## Hand-in, review and landing
- `program.hand_in` takes the work id, repository folder, branch and head commit. The row reads `handed-in`.
  For a task, the holder of the open try hands it in. A direct caller can also use `program.power.hand_in`
  (in the Member preset); only the Owner can override a withheld task. A new hand-in replaces the current
  one without erasing the task's acceptance history.
- `program.hand_in_cut` returns the stamp of hand-ins at this exact place. Give a task's `work` id to include
  its history and current acceptance, if any.
- `program.review` lets a person request an outside decision on a specific subject or file `Approve` or `Reject`.
  The referee must be someone other than the requester, authorized for the place, phase and policy by the
  Owner's risky vault Setting `program.review.policy` (a JSON list of rules, empty by default). A new filing
  must supersede the latest one. A filing alone neither runs a check nor lands the work.
- `program.review_read` takes the request id and returns the subject, issuer, filing history and current status.
  Only the latest filing counts: `Cleared` or `Dissent`, `Stale` if the referee is no longer authorized, or
  `Pending` if nobody has filed.
- `program.land` (the landing): the target branch, the remote, and a file of the machine's own patterns for the scan
  (host names, account names, private paths; never in a repository). It needs a passing receipt under the work id
  for the clean handed-in head (`program.no_passed_run` if none). If the task brief requires a test, the command
  must match and the run's expected output must end with the brief's lines (`program.not_the_required_test`
  otherwise). The newest qualifying pass is used if it names a fence or if the call is direct and has the
  risky `program.power.land`. Otherwise the landing looks back for the newest qualifying fenced pass and
  refuses `program.run_not_fenced` if none exists. When the done command runs again on the merged tree,
  it uses the selected receipt's fence and admissions.
  The Engine starts `src/land.sh` through the same port in the repository's folder. The branch, still at the
  handed-in head, is squashed onto the target in a worktree of its own. The scan (key shapes, private paths, the
  machine's own patterns, and gitleaks when the machine has it) runs on the added lines and the message BEFORE any
  push; with no hit the commit is pushed to the remote and the target branch moves to it. The row reads `landed` with
  the commit and the scan's line; a hit reads `stopped by the scan` with each file and what was found in it (never the
  text), and nothing is pushed; a branch that cannot merge reads `handed back` with the files of the conflict, which is
  no failed approach. The git objects stay in the repository.
  THE OWNER'S SCAN: before it publishes, the landing also runs the scan command the Owner set as the Setting
  `program.land.scan` (only his own act sets it; empty by default) with `sh -c` in the merged tree, its arguments the
  merged tree and the range `<base>..<tip>` of the new commits. Exit 0: the landing goes on and the landed record holds
  `scan: <the scan's last line>`. Any other exit is a hit, refused by name `land.scan_hit`: nothing is pushed, the row
  stays `handed-in`, and the record names each hit the scan printed as `<file>:<line>` at a line's start (never the rest
  of that line, where a scan prints what it matched). No scan set: the record says `scan: not set`.
  THE BUILD AND THE GUARD OF THE MERGED TREE: before it publishes, after the done command passed there, the landing
  builds every cargo workspace of the merged tree (each tracked `Cargo.toml` with a `[workspace]` table) with
  `cargo build --workspace --all-targets`, in the done command's environment pairs, and then runs the guard command
  the Owner set as the Setting `program.land.guard` (set as the scan is: only his own act) with `sh -c` in the merged
  tree, its arguments the merged tree and the range of the new commits. A tree that does not build is refused by name
  `land.build_red`, a guard that exits other than 0 by `land.guard_red`: nothing is pushed, the row reads `handed back`
  and its `why` holds the compiler's or the guard's own lines. Green: the landed record says what was built (`build:
  no cargo workspace` when there is none) and the guard's last line (`guard: not set` when none is set).
  THE STEPS AFTER THE PUBLISH: once the merge is pushed, the landing runs the after command and then the grade command
  the Owner set as the Settings `program.land.after` and `program.land.grade` (set as the scan is: only his own act),
  each with `sh -c` in the repository's folder, its argument the published commit (also `LAND_COMMIT`). The landed
  record holds the last line of each (`after: <line>`, `grade: <line>`; none set: `after: not set`, `grade: not set`).
  An exit other than 0 does not unpublish: the row stays `landed` and its `why` names it (`land.after_failed`,
  `land.grade_red`); a revert is a later act of a person.
  THE DECLARED LIST: the Setting `program.land.required` (set as the scan is: only his own act; empty by default) is the
  Owner's JSON list of what a place requires of its landings, one rule a place: `place`; `client`, the installed
  `tools/lane/day_check.py` (`path`, `sha256`), the `door` it reads the vault through and the key folder of its `reader`
  (a person who may read Settings, `program.landing` and `program.review_read`); and `steps`, each a `name`, the host's
  files its answer rests on (`inputs`) and the `members` of a compound wall. A place with no rule lands as above, and a
  step it does not name stays optional as above. A list that does not read is refused `program.required_list_unread`;
  even without a rule at dispatch the landing reads the policy in its turn and again before pushing (using the host's
  `ONEIRON_DOOR` when there is no client). A changed or unreadable policy holds this landing for a new dispatch.
  With a rule, the landing takes the base from the remote alone
  and makes one commit that is the same made anywhere: the squash, and the stamp kept for the hand-in when `stamp` is
  named. In its turn, before its checks and again right before the push, the client makes that commit and every binding
  again and answers for each OUTSIDE check: every name but the six below, such as `done`, `build`, `verifier` or
  `hidden`. It is green only by a `program.review` filing in the phase `Ahead` about exactly this commit, base, hand-in,
  try, policy and these inputs, cleared by an empowered referee who neither asked for it nor built the hand-in; it is
  never run here. Any current rejection on the same subject stops the push, even on a request made during the scan.
  The `done` and `build` bindings include the selected receipt's command, expectation, environment, fence and admissions,
  and the workspace build flags. The six are answered in the turn: only declared `scan` and `guard`
  commands get the candidate as their third argument. They print `verdict: <step> green <candidate>` and
  `verdict: <step>/<member> green <candidate>` for every member (exit 0 alone answers nothing; a declared guard gets
  none of the run's environment pairs). `gitleaks` (`inputs`: its configuration, else what it finds in the tree)
  requires an empty report from the same executable (path and bytes). `names` requires no hit of any of its lists
  (`inputs`) in the added lines (including root `Cargo.lock`) and messages. The caller's private list is bound and
  rechecked too. `filenames` forbids a path added or changed under a name on its list (one shell pattern a line,
  held against the path and each part of it). `stamp` requires the patch to apply (`inputs`: a folder with
  `<hand-in commit>.diff`, a git patch or an empty file). A step that is missing, not installed, not
  configured, unanswered, rejecting or judged on something else is named with its cause: `land.required_unmet`, nothing
  is pushed, and the row stays `handed-in` until `program.land` is asked again.
- `program.landing` (the verb that reads a landing): the row under a work id, on either machine. While a landing
  with a rule is in flight, a read at its place also lists the current `Ahead` request IDs in `delta.requests`;
  their verdicts still require `program.review_read`.
- `program.restore_landing` (a restore of the lane's table keeps a landing): the row's work id in the restored table,
  and the branch and landed commit its copy carried for a row that landed and was not finished yet. The row reads
  `landed` at that commit from that branch; nothing is merged or pushed. No role's preset holds it: the Owner's act.
- `program.outcome`: only the core calls it, with what became of the run or the landing.

## Second reading
- `program.second_reading` (M3 piece 7, the second reading as dispatched work): a seat asks for a second reading of a
  handed-in row by its work id, its branch and its piece. The hand-in may name the builder's route (`route`: the role
  in `model.roles` its model is bound to). The reading goes on the route the ask names, else on the Setting
  `program.reading.route` (empty by default); none is refused `program.no_second_route`, and the builder's own route
  `program.same_route`; nothing is dispatched then. It is dispatched as ONE model call on that route
  (`model.generate.unkept`, the route as its role, inside the asker's act: held, and the same call told again ends
  it) with a brief, the piece, the branch and the handed-in head. The reader answers in lines: each `finding: <text>`
  comes back as a finding row (`program.finding`) under the row's work id, signed as the reader's (the model that
  served and its offer) and naming the route; a `verdict: <text>` line is the verdict. An answer with neither is
  refused `program.reading_unusable` and nothing is kept. Which model sits on a route is set in `model.roles`.
- `program.reading`: the reading kept under a hand-in's work id: the builder's route, the last reading (who asked, the
  route, the reader, the verdict), how many findings it left, and its finding rows. A hand-in again reads with none.
