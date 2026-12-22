# codemode: a program that calls the vault's verbs

An agent can do its work by writing a program. `codemode.execute` runs it: the program is a guest behind the core's
runner port, and each function it calls is a verb of the catalogue, named in the run's imports. Each such call is
one act through the Gate, judged then, with its own receipt; its answer goes back to the program and is written as a
`codemode.call` row of the run. `codemode.status` says where a run is, `codemode.result.read` reads a stretch of a
finished run's output, `codemode.resume` runs a run's stored program again from its journal (a call that differs
from the journal stops the run with `codemode.diverged`), and `codemode.cancel` ends a run that has not ended.

`model_ids: true` on an execute asks for the ids a model is shown. An answer that a JavaScript or TypeScript program
awaits from a verb's function then holds the short ids, wherever the host has that view of the answer, and a later
call takes them back. The run keeps the choice, and a resume follows it. Without it the program sees whole ids.

Code that came from outside the vault runs by default, under its caller's own Grants: the Gate judges each call it
makes. `codemode.outside_code.review` (a risky Setting) is off by default. While it is on, at the vault or at the
run's project, such code does not run: the run is kept as awaiting review.
