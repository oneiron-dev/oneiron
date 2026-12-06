# program

The Engine runs a builder's program in its worktree and keeps the run.

- `program.run` (the verb that runs): the caller gives a plain work id, the worktree (a folder on the machine whose door
  is asked), the command (one line for `sh -c`), the expected output and the environment pairs to pass through. The run
  is kept at once as `Running` with who asked, what and where; the program is started by the host at its next turn,
  through the port `program.process`, as the host's own user process in that folder. No review, confirm, cap or sandbox.
- `program.read` (the verb that reads a run): the kept run under a work id: who, the machine, the worktree, the command,
  the exit code, the seconds, the output's last lines, and how it reads: `done command passed`, `did not print what it
  should` with the first line that differs, `cut` (the host stopped while the program ran), or `running`.
- `program.outcome`: only the core calls it, with what became of the run.

The output is held against the expected output by its last lines: the expected lines must be the last lines the program
printed on its standard output.
