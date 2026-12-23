---
name: train-decision
description: Trains a small yes/no decision from JSON rows on the local CPU, from scratch or from a base weight, and judges it in pairs on held-out rows. Run it as it is, or fork it for a recipe of your own.
---
# Train a decision

`scripts/train.py` learns one number, the weight `w`, from rows of `x` (what is known) and `y` (the right answer, 1 for
yes and 0 for no). The answer is yes when `w*x` is 0.5 or more. It is small on purpose: every part of a training run is
here to read, run and change. Two passes from this folder, the second on top of the first:

```sh
mkdir run
echo '{"x":1,"y":1}' > run/rows-1
echo '{}' > run/settings-1
python3 -I -B scripts/train.py run/rows-1 run/settings-1 run/first.safetensors
printf '%s\n' '{"x":1,"y":0}' '{"x":1,"y":1}' > run/rows-2
echo '{"rate":0.5}' > run/settings-2
python3 -I -B scripts/train.py run/rows-2 run/settings-2 run/second.safetensors run/first.safetensors
```

```text
rows 1, rate 0.25, weight 0.0 -> 0.25
rows 2, rate 0.5, weight 0.25 -> 0.5625
```

The arguments are `ROWS SETTINGS OUT [BASE]`. The last weight holds every update of both passes, in order: 0 to 0.25,
then to 0.125, then to 0.5625.

## Data

- ROWS holds one JSON object a line, `{"x": 0.8, "y": 1}`: `x` a finite number, `y` 0 or 1. Other fields are passed
  over, so a row can name its source. A line that does not fit ends the run with its number, and OUT is not written.
- There is one weight and no offset: make `x` a score that grows as yes gets likelier, with 0 for no sign of yes.
- Each row is used once, from the top down, and the order counts. Keep the files with the result: the same files give
  the same bytes.
- Hold rows out before you train, by source: all rows of one person, document or day go to one side. `train.prepare`
  cuts a vault's rows by the same rule.
- Train only on rows you may use. Erasing a row later does not take it out of a weight.

## Base or scratch

- Scratch: give no BASE and `w` starts at zero. Do this for a new question, or when `x` now means something else.
- Base: give an earlier OUT as BASE and the pass goes on from its weight, over new rows or over the same rows at another
  rate. The question and the scale of `x` must be the same.
- OUT and BASE have one form: safetensors with one tensor `weight`, F32, shape `[1]`. Any other BASE is refused.
- Write OUT beside the base, not over it. The evaluation needs both.

## Objective

- Each row lowers its own squared error, `(y - w*x)**2 / 2`, by one step: `w += rate * (y - w*x) * x`.
- SETTINGS is a JSON object. `rate` is the size of the step, 0.25 when it is not named.
- A step leaves `1 - rate*x**2` of the row's error. Past `rate*x**2 = 2` each step makes the error larger, and a weight
  that leaves F32's range stops the run. With `x` between -1 and 1 the default is safe.
- The last rows pull hardest: each later row fades an earlier one's pull by that same factor. From a hundred rows up,
  settle the weight with a second pass over them, the first pass's weight as BASE and a rate of about `10 / rows`. A
  second pass at the same rate does not settle it.

## Compute cost

- One thread of the local CPU and Python 3's standard library: no GPU, no network, no package, no money.
- Time grows with the rows and memory does not. A million rows took about 4.5 seconds and 16 MiB on the builders'
  machine while it was busy. Time a part of your rows first; the whole plan costs rows x passes x rates tried.
- A recipe that needs a GPU is not this job. It is an order of the pack `gpu` with a request and a cutoff
  (`gpu.order.place`), and renting a machine for it is a person's own act.

## Fenced job

- Run it as a job behind the sandbox fence, not bare on the host: a forked script is code.
- As a seat, call `program.run` with a work id, your worktree and the command. The host runs it behind
  `host.fence.linux_landlock_run`: no network, and no write outside the worktree but its git folder, the run's scratch
  and what the Owner admits. So keep ROWS, SETTINGS, BASE and OUT in the worktree.
- Read the end with `program.read`. Take the weight only when the exit is 0 and `fence` names that fence. The Owner's
  own `program.run` is not fenced. Where the fence is not proved nothing runs: say so and stop, do not run it bare.

## Paired evaluation

- Before training, fix the held-out rows and the one measure that counts: the answers, if you act on yes or no, or the
  error, if you use the score itself. Choose rates on rows taken from the training side. Open the held-out rows once.
- Score the old and the new weight on the SAME rows. The old one is the BASE. For a scratch weight it is whatever
  answers today, or else the share of yes among the training rows as a constant score.
- Answers: count the rows that went from wrong to right (`gained`) and from right to wrong (`lost`). The gain is
  `gained - lost` and its noise is `sqrt(gained + lost)`.
- Error: for each row take `d = (y - old)**2 - (y - new)**2` of the two scores. The gain is the mean of `d` and its
  noise is the standard deviation of `d` over the square root of the number of rows.
- Rows of one source are not independent: keep one row a source, or average `d` within each source and count sources.
- Keep the new weight only when the gain is more than twice its noise. Otherwise keep the old one and say that no
  difference was seen. The error can improve while the answers do not.
- In the vault `train.test` runs this evaluation on a result that `train.take` kept, against its base or another kept
  version. `train.bind` then puts a result that won to work, and `train.unbind` takes it back. Nothing else here puts a
  weight in use.

## Fork it

- Copy this folder. Or keep it in the vault: `skills.save` this file with `scripts/train.py` among its files, then
  `skills.fork` it under a name of your own. The fork names its parent, and both stand.
- A file kept in the vault has no mode, so start the script with `python3`.
- Change one thing at a time (the update in `train`, the fields in `read_rows`, a setting) and judge it by the paired
  evaluation. Keep the four arguments and the form of OUT, so that one pass can still start from another.
