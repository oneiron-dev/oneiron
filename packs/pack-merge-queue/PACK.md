# The merge queue (`queue`)

Many agents change one repository at once. The queue decides what gets in, in which order and on which evidence.

- A change enters with `queue.enter` and waits. It is staged in a batch with the changes beside it, and every staged
  path of the batch is checked.
- The head advances after the fast checks of every path passed. The green pointer follows after the slow checks.
- A red batch is cut in halves until the bad change is found. That change goes back to its writer with the failing
  verdict; the others are staged again.
- With no fast check named a change waits for nobody: it is staged and lands, and green follows.
- A check is named by the repository's Settings `queue.checks.fast` and `queue.checks.slow`. Each item names who
  answers it: the queue's own contract check, a command of the repository, or another pack that fills the port
  `queue.check`. In this build the queue's own two (`contract`, `command`) answer "could not run", which lands
  nothing: name a pack that fills the port.
- A verdict is bound to one tree and to the digest of its exact inputs. "Could not run" and "no verdict" are not a
  pass. A person's yes does not turn a failed check into a pass.
- Before you touch symbols, declare a hold with `queue.hold.declare` for the task and the open try you hold, with
  the moment it ends: a later change that names the same symbols is ordered behind yours. A hold refuses nobody,
  and it ends when your try ends.
- Read `queue.status` to see the proposals, the batches, the verdicts, the holds and whether green names a tree.
