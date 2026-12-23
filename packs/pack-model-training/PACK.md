# train: a model of the vault's own

Makes and proves a model of the vault's own. `train.prepare` cuts a data set from rows the caller is shown, whoever
wrote them: by default a training part and a held-out part that share no item and no source. The call may choose
what a line holds (`content`), the `order`, the `repeats`, and the `holdout`: rows named by their index, or none, for
a training part alone. `train.start` places a work order with the
`gpu` pack on the owner's own machines; `train.start.outside` sends the training part to a service on the owner's
key (a send: it asks). `train.take` checks every returned file against its hash and the trainer's report of
fixed probes, and keeps the result as "kept, unproved": the pack's own replay of the probes is not built yet, so
nothing binds from it. `train.result.file` reads a stretch (`from`, `len`) of one file of a taken result by its `name`,
for the run's starter and the Owner, at the run's own place alone. With it comes what the run holds: the digest of the
whole result, the pins of the training part and of the file, and `foreign_source`, true when words that are not the
starter's own joined in the cut. A `len` of 0 asks for these alone. NOT BUILT YET (they refuse): `train.test` (scores
the result on the held-out part), `train.bind` (an Owner's power: sets the seat's key to this exact result) and
`train.unbind`. A yes to train is not a yes to serve.

## Start by a skill

A start names a `skill` by the id of its version, which must be in use, and a `plan`. The pack ships the skill
`train-decision` (`skills/train-decision`): save it with `skills.save`, or `skills.fork` it with a changed program. The
version's content hash is the run's recipe. Its own files are the program; when the skill is a text alone, `program`
names the version that holds them. The plan has:

- `argv`: the whole command. One word is the path of the program's file it starts.
- `settings`: the training settings, as the program's own bytes.
- `base`: `Scratch`, or `Content` with the pin of a base kept by `train.base.keep`.
- `layout`: the machines and the processes on each, and the names of the files with the rows and the settings, and of the
  base's folder, as the command names them.
- `resources`, and `placement`: the only machines (ids in hex) or regions that may hold the run; empty is any.
- `destination`: `Here`, `Ticket` or, for `train.start.outside`, `Outside` with the filler.
- `evaluation`: the probes the report at the end must cover. `writes`: the files the program writes, by kind.

All of it is pinned before anything is sent: `train.read` shows it in the receipt of the run, and the run's spec is made
from it. Forking the skill later changes no run that has started.

With `Ticket` the start places no order. It answers `Ticketed`: the workload, the lead (who started the run) and the
request. The lead authorises a ticket for that workload and request (`gpu.order.authorize`) and its carrier places the
order. The workload's arguments hold what the ticket has to name: the entry, the model (`scratch` for none), the
program's hash as the revision, the evaluation's harness as the rule, and each input's name with its hash after it.
Then `train.start` again, `train.take` or `train.cancel` by the lead follows the ticket to its order. A cancel before the
order stands withdraws the workload, so the ticket can place none; so does the Owner's `train.give_up`.

Such a run is trained by the machine's local scope, in a fenced unit that reads its files from the scope's mirror. The
lead puts them there before the order is placed: `oneiron --as <folder> train-stage <run> --local-scope <file>`, with
the file that `oneiron run --local-scope` reads. It reads them with `train.inputs`, for the run's starter and the
Owner at the run's own place alone: with no `input` the manifest (the program's files, the rows, the settings and the
base's files, each by its name in the run's folder with its length and hash), and with one the `range` of its bytes.
The unit then runs `argv` as it was pinned. It is shown these files alone, and starts only when each is still the one
the run pinned.
