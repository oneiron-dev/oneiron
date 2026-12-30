# train: a model of the vault's own

Makes and proves a model of the vault's own. `train.prepare` cuts a data set from rows the caller is shown, whoever
wrote them: by default a training part and a held-out part that share no item and no source. The call may choose
what a line holds (`content`), the `order`, the `repeats`, and the `holdout`: rows named by their index, or none, for
a training part alone. `train.start` places a work order with the
`gpu` pack on the owner's own machines; `train.start.outside` sends the training part to a service on the owner's
key (a send: it asks). An outside start also requires the Owner to set `train.data_rights_confirmed` to true;
a local start sends no data to that service. When a GPU order ends, the pack calls `train.take` for the waiting run.
`train.take` checks every returned file against its hash and the trainer's report of
fixed probes, and keeps the result as "kept, unproved": nothing binds from it until `train.test` has replayed the probes
and scored it. `train.result.file` reads a stretch (`from`, `len`) of one file of a taken result by its `name`,
for the run's starter and the Owner, at the run's own place alone. With it comes what the run holds: the digest of the
whole result, the pins of the training part and of the file, and `foreign_source`, true when words that are not the
starter's own joined in the cut. A `len` of 0 asks for these alone. `train.bind` puts a tested result to work in the
seat it was trained for, and `train.unbind` takes it back. A yes to train is not a yes to serve.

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

### Files on the machine's disk, and checkpoints

A start by a skill may name, beside its `plan`, what it uses of the machine's own disk (`on_disk`):

- `data`: the training part as files on the machine's disk: their `folder` by its absolute path, and each file by its
  plain `name` there, its length and its hash. The start pins them: the run's spec is made of the plan and of them, and
  the run keeps them in a row beside its own. `train.inputs` hands them out apart from the manifest (`data`): none of
  them passes through the vault. `train-stage` links each, never copies it, into the run's folder under its name, once
  its length and hash are the pinned ones; the folder must stand on the filesystem of the scope's mirror. The unit is
  shown them read only as it is shown every pinned file, and no other file of their folder. A file with another length
  or hash stops the start: `train-stage` stages nothing and its error names the file (`train.data_changed`), and the
  scope launches nothing, so the order is given up with `gpu.invalid_binding` and nothing is spent.
- `fetch`, in `data`: a public place the files are fetched from first. Such a run opens the network `train.fetch`, so it
  runs `Here` alone, and its order is placed by `gpu.order.place_open`, which asks the Owner first: before his yes no
  order stands, and nothing is fetched or run. The machine's own local scope runs no unit that opens a network.
- `checkpoints`: the files the program writes that are checkpoints, by their names in the run's folder. A checkpoint is
  whole when it stands under its name: the program writes it beside, under another name, and renames it onto its name
  (a rename within one folder replaces the name in one step). While an attempt runs, the machine keeps each whole one by
  its hash, linked when it can be; a file under any other name, a half-written one beside its name too, is never kept.
  When the order starts the run again in a new attempt (an end its `retry_on` lists and `gpu.retry` gives tries for, or
  a lost machine once `gpu.retry` gives `gpu.lost` tries), the new attempt is shown the last whole one kept, read only,
  under its name, and goes on from it. A stop by a cancel is not such an end: it starts nothing again.

`train.read` shows every attempt of the run's order: when it began (`started_at`) and how long its machine was taken
(`occupied_ms`), why it ended (`cause`, `exit`), and in `checkpoint` the hash of the latest whole checkpoint it left,
which is the one the next attempt is shown. A plan that names nothing on the disk is pinned, and its bytes are, as
before: the plan itself never holds `on_disk`.

A run that needs a card claims it in `resources`: one of `devices`, of the kind `gpu`. A claim that names one card has
that card's id, in small letters, among its `features`. The unit gets that card and no other; the unit of a run that
claims none sees none. After the take `train.read` shows in the receipt what the run ran on (`ran_on`): the card by its
id and its name, and the versions of the card's driver, of the kernel and of each tool asked for. What the machine
could not read is told as `NotRead`.

### How a run is judged: named numbers, seeds, and a card held alone

A start by a skill may name, beside its `plan`, its `on_disk` and its `build_steps` (below), how its run is judged
(`judging`):

- `seed`: the run's seed. It takes the place of each `{seed}` in the plan's command before the plan is pinned; a seed
  with no `{seed}` in the command, or a `{seed}` with no seed, is refused. A version is judged by N runs, one a seed.
- `record`: the file the program writes as its own record. A record is a JSON list of numbers, each with its `name`,
  the `number` and its `unit` word: what the program counted (tokens seen, steps, its timed span, tokens a second, the
  peak memory of its card, its parameters). The take reads it whole (at most 1 MiB) and keeps it with the run as names,
  numbers and unit words; it is no file of the result, and no build step's output takes its name. A record named that
  does not come home whole, or is not such a list (each name once and a plain word, each number finite, each unit a
  plain word, at most as many names as the Setting `train.record.names_max` says, which is free when not set), fails
  the run's custody with `train.record_unfit`, and nothing of the run is kept.
- `evaluation`: the recipe's own evaluation program: its command (`argv`, which names a file of the program), the name
  its unit is shown the held-out part under (`held_out`), and the file it writes its record to (`record`), a record of
  the same form.
- `from`: a checkpoint an earlier run kept, by its name among the plan's `checkpoints` and its hash. Its program is
  shown that checkpoint, read only under its name, as a stopped run's next attempt is shown its last whole one. A start
  naming a hash no run the caller sees kept is refused (`train.checkpoint_not_kept`) before anything is pinned and
  before a card is taken. A cancelled run stays cancelled, its order closed: going on from its checkpoint is a new start,
  with its own ticket and order.

The take that sees a run's order here end keeps the run's records beside it: the program's record, and the host's,
which holds only what the host measured itself: `occupied_ms`, the time all the run's attempts took a machine;
`card_alone`, whether every attempt was found alone on its card each time the machine looked while it ran, once a
second at most (`true`), another process was seen on its card (`false`), or the machine could not tell (none); and
`went_on_from`, the checkpoint the run went on from. A number of the program's is never written as the host's.
`train.records` reads how the run is judged, its records and its evaluation in one read.

`train.evaluate` runs the evaluation in a unit of its own, once the run's result is kept. Its first call pins what the
unit is shown and runs, by hash: the program's files, the held-out part and the run's result, and nothing else of the
run (not its training part, not its checkpoints, not what its build steps made); the training unit is never shown the
held-out part. Here it places the evaluation's order; at a ticket (`Ticket`, as for a start) it answers the workload
the lead names in a second ticket, and `oneiron train-stage <run> --local-scope <file> --evaluation` lays the unit's
folder out. Each later call follows the ticket to its order and, once the order is done, keeps the record
(`Evaluated`), or why it failed (`Failed`): a program that tries to read anything it was not shown fails, and so does
its evaluation.

`train.judge` gives the verdict over the runs of two versions, the incumbent and the challenger, one run for each seed
the goal names. The goal names its axis and its floors, each a number by its record (`Evaluation`, `Program`, or
`Host`, whose one number is `occupied_ms`), its name, which way is better (`Lower`, `Higher`), whether it is a time, and
its margin as the paired result's (`Noise`: more than twice the standard error of the mean difference; `Thousandths`).
The statistic is the goal's: the `Mean` of the seeds' differences, the `Worst` seed of each version, or the mean when
a paired t-test over the seeds puts it under the bar (`MeanUnderBar`, its significance in thousandths). A number is
found `Better`, `Worse`, `Even`, or `Unknown` with why. A time counts only for a run that held its card alone: where
any run shared its card, or the machine could not tell, the number is unknown, never better; a run that went on from a
checkpoint is unknown by time unless the goal says to add the spans (`add_spans`), and then the span of each run
before it is added. The verdict is `Unknown` when the axis or a floor is, `Better` when the axis is better and no floor
is worse, else `NotBetter`. The pack reads no meaning into a name: it knows names, numbers, unit words, seeds, files,
hashes and attempts.

### Build steps

A start by a skill may name, beside its `plan` and what it uses of the disk, `build_steps`: none by default. Each is the
build cache's `Step` as it stands (`argv`, `env`, `platform`, `declared_outputs`, `inputs`), with `build_again`. A
step's command runs over files of the program: each input is a file of the program by its path, with the digest of its
bytes as the cache keys bytes (`Digest`: their SHA-256 and their length). Its `platform` names what the built thing
fits, the toolchain by version and the class of device it targets; a pair `tool.<name>` names a tool the step needs,
with its version as the value. All of it is in the step's key, so a thing built for one class is never handed to a run
on another, and a change to one source changes the key of the steps that name it and of no other. Each output has a
plain name of its own in the run's folder; the folder `build-steps` is the steps' own.

Before anything is pinned or placed, each step is keyed (`buildcache.key`) and looked up (`buildcache.lookup`) at the
run's place. A result that ended with 0 and made exactly the declared outputs SERVES the step: its outputs are pinned
with the run, `train.inputs` lists them in the manifest under their declared paths (their bytes read from the cache),
they lie in the run's folder as every pinned file does, and the unit does not run the step. Any other step is BUILT, and
so is one the plan says to `build_again`: it runs inside the unit of the run's one order, before the program, in the
plan's order, with its own environment alone and nothing on its input. What it prints goes to the order's output
`build-steps/<n>.log` and how it ended to `build-steps/<n>.exit` (`n`, its place in the list from 1); its declared
outputs land under their declared paths. The unit prints the time of the build phase on a line of its own (`build phase
<ms> ms`) before the program starts. A step that ends with another exit than 0 ends the unit there with that exit, so
its machine is free at once: the program does not start, the run is given up with `train.build_failed`, and
`train.read` names the step and the output its log is read from (`gpu.output.read`). Once the order's outputs can be
read, `train.take` stores each step that ended with 0 (`buildcache.store`), also when the program failed after it; a
step that failed is never stored, so no failed result stands under a key. There is one order and one ticket: the
request of the order names the tools of the steps it builds as well. The Setting `buildcache.reuse` holds as it stands.

`train.read` answers, after the run, each step with its key and whether it was SERVED (the result and the pins of its
outputs) or BUILT, and what became of each that ran: its exit, its log, and whether it is stored. The steps are part of
the run's spec. A start with no step pins, sends and answers the bytes it did before, and its spec is made as before.
The start and the take call the cache's verbs as the lead's own calls: the lead needs `buildcache.key`,
`buildcache.lookup` and `buildcache.store` beside its powers to train, as a program that called them itself would, and
the cache is installed before this pack, which is given at its install what it asks of them. No verb closed to a program
is opened: a ticket is still authorized by the lead's own `gpu.order.authorize`.

## Test a result

`train.test` scores a taken result on the run's held-out part, in pairs with the version it would replace: the
`incumbent`, a base kept by `train.base.keep`, or with none named the base the run started from. The run must have pinned
probes (`evaluation`). Its rows are those of a decision, as the skill `train-decision` reads them: one JSON object a
line, with `x` and with `y` 0 or 1. The call chooses:

- `metric`: `Answers`, or `Error` for the squared error of the calibrated scores.
- `margin`: `Noise` for a gain of more than twice its noise, or `Thousandths`. With none the Setting
  `train.not_worse.margin` holds.
- `answers`: the text a version writes for `no` and for `yes`, each with the id of its first token.
- `probes`: the texts of the pinned probes, in the plan's order.
- `campaign`: an id under which the outputs of several tests are found together.

All of it is pinned with every held-out case before anything is scored: the run is `Testing` by the comparison's key. The
host's evaluator then reads two pairs (each limited by `train.trial.read_budget_secs` when set), both sides of a pair on the same texts: the checkpoint and its export on the
probes, then the result and the incumbent on the cases. The run ends `Scored` (`better` when the result won and its
export held on every probe), `Overlap`, or `TestFailed` with a word, which says nothing for the result:
`train.pin_mismatch` and `train.insufficient_memory` are the evaluator's refusals to load a version.

`train.read` answers every test of the run: what it pinned, the token ids and the differences of each probe, the cases
gained and lost, each version's temperature (fitted on the training part), Brier score and calibration error, and the
winner. A score is a fresh confirmation, or a measurement when an earlier test had scored some of its cases. The answer
of each version to each case, and the evaluator's own frames, are records of Memory (`train.test.output`) that the test
links, sealed as the parts of the set are. An erase of a case takes its answers and leaves the score. A run that was
tested is the Owner's to discard, and all that its tests wrote goes with it.

## Bind a result, and take it back

`train.bind` points the run's seat at its result: the named role (including `judge.rung.decision_wire`,
`judge.rung.head` and drafter roles) in `model.roles`, at the run's project or for the whole vault, names the offer
`train/<digest>` alone, the digest being the result's. For a question, `judge.head` must name its role. A question
without a role or a run inside a facet or a relationship is refused (`train.seat_unfit`). For the role `drafter`,
`train.drafter.ready_deadline_secs`, when set, limits the check that the result is ready. The call names the `run` and the
`checkpoint`, the digest that `train.read` shows. A result that did not win is refused `train.not_better`, unless the
call says `against_the_score`. `train.unbind` gives the role back exactly what it held: the same offers in the same
order, or nothing of its own when it inherited them. When someone changed the role since the bind, their value stays.

Whoever holds these powers at the run's own place may use them, the run's starter or not; a bind asks for both. The
change itself is a Setting's, signed by the caller (the core's `setting.seat_slot`), so anyone but the Owner holds
`setting.set` for the whole vault as well. When the caller's key is not with this host the answer says `Binding`, and
the caller signs the change by a call of their own and asks again. `oneiron --as <folder> train-seat <run>` does all of
it: it follows a win by itself, and binds another choice with `--checkpoint <id>` and `--against-the-score`; `--undo`
takes it back.

Soon after a test the pack lists its scored result in the catalogue by itself, at the run's place, as a model and as an
offer of the provider `this-machine`. It serves once a local server on this machine says that it holds the file ready. A
bind after which the role's route does not begin with the result is refused `train.not_served` and undone. `train.read`
shows the last `binding`: the slot, what it held, and its signed heads before the bind, after it and after the undo. The
two rows of the catalogue stay when the run is discarded; whoever keeps the catalogue removes them.
