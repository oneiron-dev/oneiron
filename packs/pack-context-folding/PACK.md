# fold: context folding

Decides what of an agent's own log is in the model's window and what stands in for the rest: raw turns, a stub of a
fold, or the summary of an epoch. It changes no row of the log.

- `fold.window` before a model call: the standing epoch by key and version, the stubs, where the raw tail starts, and
  the pressure (none, soft, hard). With `fold.mode` off: the raw window and no summary.
- `fold.mark` a span or a kind of your own run; `fold.unmark` takes a pending mark back.
- `fold.stub.put` folds a marked kind into a stub with its handles; `fold.unfold` appends the original at the end.
- `fold.compact` asks for a fold at the next breakpoint; the work `fold.write` writes the epoch.
- `fold.list` and `fold.describe` read your folds; `fold.output.read` reads a kept output by its handle.
