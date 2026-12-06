# program

The Engine runs a builder's program in its worktree and keeps the run.

- `program.run` (the verb that runs): the caller gives a plain work id, the worktree (a folder on the machine whose door
  is asked), the command (one line for `sh -c`), the expected output and the environment pairs to pass through. The run
  is kept at once as `Running` with who asked, what and where; the program is started by the host at its next turn,
  through the port `program.process`, as the host's own user process in that folder. No review, confirm, cap or sandbox.
- `program.read` (the verb that reads a run): the kept run under a work id: who, the machine, the worktree, the command,
  the exit code, the seconds, the output's last lines, and how it reads: `done command passed`, `did not print what it
  should` with the first line that differs, `cut` (the host stopped while the program ran), or `running`.
- `program.hand_in` (a builder hands in from inside): the row's work id, the folder of the repository on the machine,
  the branch and its head commit. The row holds them and reads `handed-in`. A hand-in again replaces the last one.
- `program.land` (the landing): the target branch, the remote, and a file of the machine's own patterns for the scan
  (host names, account names, private paths; never in a repository). The Engine starts the pack's own landing program
  (`src/land.sh`) through the same port in the repository's folder: the branch, still at the handed-in head, is
  squashed onto the target branch in a worktree of its own; the scan of `land_row.sh` (key shapes, private paths, the
  machine's own patterns, and gitleaks when the machine has it) runs on the added lines and the message BEFORE any
  push; with no hit the commit is pushed to the remote and the target branch moves to it. The row reads `landed` with
  the commit and the scan's line; a hit reads `stopped by the scan` with each file and what was found in it (never the
  text), and nothing is pushed; a branch that cannot merge reads `handed back` with the files of the conflict, which is
  no failed approach. Nothing checks a commit message and no confirm is asked. The git objects stay in the repository.
- `program.landing` (the verb that reads a landing): the row under a work id, on either machine.
- `program.outcome`: only the core calls it, with what became of the run or the landing.

The output is held against the expected output by its last lines: the expected lines must be the last lines the program
printed on its standard output.
