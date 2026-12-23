# codemode: a program that calls the vault's verbs

An agent can do its work by writing a program. `codemode.execute` runs it: the program is a guest behind the core's
runner port, and each function it calls is a verb of the catalogue, named in the run's imports. Each such call is
one act through the Gate, judged then, with its own receipt; its answer goes back to the program and is written as a
`codemode.call` row of the run. `codemode.status` says where a run is, `codemode.result.read` reads a stretch of a
finished run's output, `codemode.resume` runs a run's stored program again from its journal (a call that differs
from the journal stops the run with `codemode.diverged`), and `codemode.cancel` ends a run that has not ended.
`codemode.calls.read` reads a stretch of a run's settled calls: each by number, verb and how it was answered.

`model_ids: true` on an execute asks for the ids a model is shown. An answer that a JavaScript or TypeScript program
awaits from a verb's function then holds the short ids, wherever the host has that view of the answer, and a later
call takes them back. The run keeps the choice, and a resume follows it. Without it the program sees whole ids.

A program ends by itself: a run has an end of its own only where `codemode.run_deadline_ms` is set. A run whose
program failed answers the whole text of the program's error.

`codemode.view` is a read: it answers a list of sources as they stand at that moment, each by itself, for a board or
an opening to show. A `Question` is one read verb of any pack with that verb's own arguments: its order, its count and
its filters are the verb's, and a verb that needs a place is read at the place of the view. A `Code` block is a program
in the form of an execute's, its text handed in or named by the record that holds it. Both read under the access of the
one who asks, and a call that writes, spends or leaves the vault is refused `gate.read_wrote`. With each answer go the
rows it names, each with the version read and who wrote it. No run is kept: ask again for what has changed since.

Code that came from outside the vault runs by default, under its caller's own Grants: the Gate judges each call it
makes. `codemode.outside_code.review` (a risky Setting) is off by default. While it is on, at the vault or at the
run's project, such code does not run: the run is kept as awaiting review. A block of a view is answered so, and
nothing of it is kept.
