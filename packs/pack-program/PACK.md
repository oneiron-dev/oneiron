# program

The Engine runs a builder's program in its worktree and keeps the run.

- `program.run` (the verb that runs): the caller gives a plain work id, the worktree (a folder on the machine whose door
  is asked), the command (one line for `sh -c`), the expected output and the environment pairs to pass through. The run
  is kept at once as `Running` with who asked, what and where; the program is started by the host at its next turn,
  through the port `program.process`, as the host's own user process in that folder. No review, confirm, cap or sandbox.
  A work id takes any number of runs; each is its own receipt (named by the act it was asked under, numbered under the
  work id), and holds the commit the host read in the worktree before the program started and whether its tracked files
  differed from that commit.
- `program.read` (the verb that reads a run): the newest run under a work id: who, the machine, the worktree, the command,
  the commit, the exit code, the seconds, the output's last lines, and how it reads: `done command passed` (exit 0 WITH
  the expected output; only then `passed`), `did not print what it should` with the first line that differs, `exited
  <code>`, `ended by a signal`, `not started`, `cut` (the host stopped while the program ran), or `running`.
- `program.receipts`: every run under a work id, the first first.
- `program.hand_in` (a builder hands in from inside): the row's work id, the folder of the repository on the machine,
  the branch and its head commit. The row holds them and reads `handed-in`. A hand-in again replaces the last one.
- `program.land` (the landing): the target branch, the remote, and a file of the machine's own patterns for the scan
  (host names, account names, private paths; never in a repository). It takes the newest passed run under the row's
  work id whose tree was exactly the handed-in head with no change beside it, and the landing names that receipt; with
  none it is refused as `program.no_passed_run` and nothing is merged or pushed. The Engine starts the pack's own landing program
  (`src/land.sh`) through the same port in the repository's folder: the branch, still at the handed-in head, is
  squashed onto the target branch in a worktree of its own; the scan of `land_row.sh` (key shapes, private paths, the
  machine's own patterns, and gitleaks when the machine has it) runs on the added lines and the message BEFORE any
  push; with no hit the commit is pushed to the remote and the target branch moves to it. The row reads `landed` with
  the commit and the scan's line; a hit reads `stopped by the scan` with each file and what was found in it (never the
  text), and nothing is pushed; a branch that cannot merge reads `handed back` with the files of the conflict, which is
  no failed approach. Nothing checks a commit message and no confirm is asked. The git objects stay in the repository.
  THE OWNER'S SCAN: before it publishes, the landing also runs the scan command the Owner set as the Setting
  `program.land.scan` (only his own act sets it; empty by default) with `sh -c` in the merged tree, its arguments the
  merged tree and the range `<base>..<tip>` of the new commits. Exit 0: the landing goes on and the landed record holds
  `scan: <the scan's last line>`. Any other exit is a hit, refused by name `land.scan_hit`: nothing is pushed, the row
  stays `handed-in`, and the record names each hit the scan printed as `<file>:<line>` at a line's start (never the rest
  of that line, where a scan prints what it matched). No scan set: the record says `scan: not set`.
  THE STEPS AFTER THE PUBLISH: once the merge is pushed, the landing runs the after command and then the grade command
  the Owner set as the Settings `program.land.after` and `program.land.grade` (set as the scan is: only his own act),
  each with `sh -c` in the repository's folder, its argument the published commit (also `LAND_COMMIT`). The landed
  record holds the last line of each (`after: <line>`, `grade: <line>`; none set: `after: not set`, `grade: not set`).
  An exit other than 0 does not unpublish: the row stays `landed` and its `why` names it (`land.after_failed`,
  `land.grade_red`); a revert is a later act of a person.
- `program.landing` (the verb that reads a landing): the row under a work id, on either machine.
- `program.restore_landing` (a restore of the lane's table keeps a landing): the row's work id in the restored table,
  and the branch and landed commit its copy carried for a row that landed and was not finished yet. The row reads
  `landed` at that commit from that branch; nothing is merged or pushed. No role's preset holds it: the Owner's act.
- `program.outcome`: only the core calls it, with what became of the run or the landing.

The output is held against the expected output by its last lines: the expected lines must be the last lines the program
printed on its standard output.
