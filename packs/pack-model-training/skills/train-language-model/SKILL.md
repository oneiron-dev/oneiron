---
name: train-language-model
description: Trains a small transformer language model from nothing with PyTorch, on a card or the CPU, from text files named by pin, and judges it on a held-out part beside a unigram baseline. Run it as it is, or fork it for a recipe of your own.
---
# Train a language model

`scripts/train.py` trains a small transformer that reads tokens and predicts the next one. `scripts/evaluate.py` then
judges it on text the training never saw. Everything a pre-training run needs is in this folder to read, run and
change: the model, the tokenizer, the data loading, the loop, the checkpoints, the evaluation and a tiny text to try
them on. From this folder:

```sh
python3 -I -B scripts/train.py data/training.pins.json data/training settings/tiny.json run/checkpoints run/out
python3 -I -B scripts/evaluate.py run/out data/held-out.pins.json data/held-out run/evaluation.json
python3 -I -B scripts/train.py data/training.pins.json data/training settings/tiny-merges.json run/merges-checkpoints run/merges-out
python3 -I -B scripts/evaluate.py run/merges-out data/held-out.pins.json data/held-out run/merges-evaluation.json
printf 'ことばと words\n' | python3 -I -B scripts/tokenizer.py encode run/merges-out/vocabulary.json | python3 -I -B scripts/tokenizer.py decode run/merges-out/vocabulary.json
```

```text
steps 0 to 200, 6.07 s, 33733 tokens a second, training loss 2.2290, torch 2.14.1 on cpu
held-out loss 2.3516, unigram baseline 3.7822, 2064 tokens in 33 cases, torch 2.14.1 on cpu
steps 0 to 200, 6.54 s, 31311 tokens a second, training loss 2.8106, torch 2.14.1 on cpu
held-out loss 3.4657, unigram baseline 4.8047, 1270 tokens in 21 cases, torch 2.14.1 on cpu
ことばと words
```

The first pair of commands trains on bytes and judges the result. The second pair does the same on a vocabulary
learned from the training part. The last line sends a text through that vocabulary and back. The numbers are those of
the builders' machine: yours has its own seconds, and its own losses unless it has the same processor and library.

## The files

- `scripts/train.py`: the loop, the settings, the checkpoints, the timer. `PINS DATA SETTINGS CHECKPOINTS OUT`.
- `scripts/evaluate.py`: the held-out loss and the unigram baseline. `RESULT PINS DATA REPORT`.
- `scripts/tokenizer.py`: bytes, or a learned vocabulary. `learn PINS DATA SIZE VOCABULARY`, `encode`, `decode`.
- `scripts/model.py`: the transformer, and the form of `model.safetensors`.
- `scripts/data.py`: files by pin, the windows, the order. `data.py FOLDER NAME...` prints a list of pins.
- `settings/tiny.json` and `settings/tiny-merges.json`: a run of a few seconds, on bytes and on a learned vocabulary.
- `data/`: a tiny text written for this folder, in English and Japanese. `training/` and `held-out/` are different
  stories, each with its list of pins beside it.
- `tests/test_recipe.py`: the check of all of it. From this folder:
  `python3 -I -B -m unittest discover -v -s tests -t . -p 'test_recipe.py'`

`train.py`, `evaluate.py` and `tokenizer.py` explain their arguments with `--help`. A fault ends each with exit 1 and
one line that names the file.

## Data

- PINS is a JSON list, one object a file: `{"name": "english.txt", "bytes": 4650, "sha256": "<64 hex digits>"}`. DATA
  is the folder the names are under. A file that is missing, or whose length or hash is not its pin's, ends the run.
- The files are read as bytes, whole, into memory. Any text passes; UTF-8 is not required.
- The tokens of each file are cut into windows of `context` tokens that lie side by side. One pass goes through the
  windows in an order that follows from `seed` and the number of the pass alone, each window at most once. A batch
  is `batch` windows; the windows left over when a pass has no full batch more are not read in that pass. No window
  reaches from one file into the next.
- Hold text out before you train, by source: a whole story, book or site goes to one side. The held-out part gets a
  list of pins and a folder of its own, and `train.py` is never given either.
- Train only on text you may use.

## Tokenizer

- `"tokenizer": {"method": "bytes"}` is the default: a token is a byte, the vocabulary has 256 tokens.
- `"tokenizer": {"method": "merges", "size": 320}` learns a vocabulary from the training part at the start of the
  run: the pair of neighbouring tokens that comes most often becomes one new token, until there are `size` tokens or
  no pair comes twice. It is written as `vocabulary.json` of the result, and every checkpoint holds it.
- Tokens 0 to 255 stay the bytes under both. So a text in any language, with characters the vocabulary never saw,
  becomes tokens and comes back byte for byte.
- `tokenizer.py learn` writes such a vocabulary without a run; `encode` and `decode` turn text into ids and back, with
  a vocabulary file or, without one, as bytes.
- Learning and encoding pass over the whole text once for each merge. That suits small vocabularies and small data.

## Settings

SETTINGS is one JSON object. What it leaves out takes the value shown here; a name that is not known is refused.

- `seed` 0: the weights' first values, the order of the data and the dropout follow from it.
- `threads` 0: the CPU threads of the library; 0 leaves the library its own choice.
- `deterministic` true: the library's own switch (`torch.use_deterministic_algorithms`) for the same bytes.
- `half_precision` false: 16-bit floats in the forward pass, on a card alone. On the CPU it is always off.
- `tokenizer` `{"method": "bytes"}`: see above.
- `model` `{"context": 256, "layers": 4, "heads": 4, "width": 256, "dropout": 0.0}`: the sizes of the transformer.
- `batch` 32 and `steps` 1000: one step reads `batch` x `context` tokens.
- `optimizer` `{"name": "AdamW", "lr": 0.001}`: `name` is a class of `torch.optim`; every other field is handed to it.
- `schedule` `{"name": "cosine", "warmup": 100, "floor": 0.1}`: the rate climbs over `warmup` steps, then stays
  (`constant`) or falls to `floor` of itself by the last step (`linear`, `cosine`).
- `checkpoints` `{"every": 100, "keep": 2}`: a checkpoint every so many steps and at the end; the newest `keep` stay.

The device is not a setting: a card when the unit is given one (`torch.cuda.is_available()`), else the CPU. The same
code runs on both.

## Checkpoints, and going on

- A checkpoint holds the weights, the optimizer's state, the random state, the place in the data, the vocabulary and
  the step. It is written under a new name and then renamed, so a file named `step-<number>.checkpoint` is whole.
  Its last 32 bytes are the SHA-256 of the rest.
- To go on with a stopped run, give the same command again with the same CHECKPOINTS. The run starts from the newest
  checkpoint whose bytes are whole and passes over a damaged one; the report names both (`from_step`, `passed_over`).
- A run that goes on ends with the bytes of the run that was never stopped.
- Checkpoints of other settings or other pins are refused: give each run a folder of its own.

## The result and its report

OUT holds `model.safetensors` (every tensor F32), `vocabulary.json`, `config.json` (the arguments of the model) and
`report.json`. The report names the library's version and the device the run was on, the settings as they were used,
the count of parameters, the hash of each of the three result files, and the loop's own timer: `seconds` from before
the first step of this start to after the last (on a card, after the card has finished), with the writing of the
checkpoints in it; `steps`; `tokens`; and `tokens_a_second`. Use that timer to compare two machines, two units or two
kernels on the same settings.

## Evaluation

- `evaluate.py` cuts each held-out file into cases: windows of `context` tokens, side by side. In a case each token is
  scored as the next one after those before it. REPORT holds every case: its file, its start, its tokens, its bytes,
  the model's `loss` and the baseline's `unigram`, both means in nats a token.
- The unigram baseline knows only how often the training part holds each token (`counts` of the vocabulary, one added
  to each). A model that does not end under it has learned nothing about order.
- `held_out_loss` and `unigram_loss` are the means over all scored tokens. `held_out_bits_a_byte` is the same loss
  over the bytes those tokens stand for.
- Judge a change by pairs, case by case, on the SAME held-out files: the difference of the two losses of each case,
  its mean, and its noise (the standard deviation over the square root of the number of cases). Keep a change whose
  gain is more than twice its noise. When the tokenizer changed, the cases no longer match: compare
  `held_out_bits_a_byte`.
- Choose settings on text taken from the training side. Open the held-out part once.

## The same bytes

Two runs from the same pins, settings and programs give the same `model.safetensors`, `vocabulary.json`,
`config.json` and checkpoints, byte for byte, when both run on one machine with one build of the library, with
`threads` 1 and `deterministic` true. That is all that is promised. Another processor, another version of the library
or more threads may round differently, so never hold a result against a hash from another machine or another day.
`report.json` differs between any two runs: it holds the timer.

## The library

One tensor library, PyTorch, for the CPU and a card alike; NumPy only to write the weights' bytes. The oldest
versions this recipe was proven on: Python 3.14.8, torch 2.14.1, numpy 2.5.4. Every report names the version it ran
on. When PyTorch does not import, nothing here runs: there is no second path.

## Compute cost

- The tiny setting: 120,576 parameters, 200 steps of 16 x 64 tokens. About 6 seconds of loop on one CPU thread of the
  builders' machine while it was busy, about 33,000 tokens a second. The whole check took 77 seconds there.
- Time grows with `steps` x `batch` x `context` and with the model's sizes. Memory holds the whole training part as
  tokens, 8 bytes each, beside the model. Time a short run of your settings first and read `tokens_a_second`.
- No network and no money. A card is the unit's to be given, by an order of the pack `gpu`; this recipe asks for none.
- On a card this recipe has not been run yet. The loop is one process on one device. Several cards at once are not
  built: they need the order of the data cut between the processes, and the checkpoint written by one of them.

## As a recipe of the pack `train`

- `skills.save` this file with every other file of the folder among its files. The version's content hash is the
  run's recipe. A file kept in the vault has no mode, so start each program with `python3`.
- A start's plan: `base` is `Scratch`, `argv` is the training command, `settings` are the bytes of a settings file,
  and `writes` names `model.safetensors` as weights, `vocabulary.json` as tokenizer and `config.json` as config.
- The programs know nothing of the Engine. Every input and output is a file or a folder named on the command line:
  the list of pins and the folder of the data, the settings, the folder of the checkpoints, the folder of the result.
- Run a fork as a fenced job, not bare on the host: a forked program is code. It needs no network.

## Fork it

Copy the folder, or `skills.fork` the saved skill under a name of your own: no build of the Engine. Change one thing
at a time, run the check, and judge the change by the paired evaluation.

- The model: `scripts/model.py`. Keep `LanguageModel(**config)` and what `forward` gives back.
- The optimizer: a setting, when `torch.optim` has it; else `optimizer_of` in `scripts/train.py`.
- The schedule: one more line in `SCHEDULES` of `scripts/train.py`.
- The order of the data: `order` and `Batches` in `scripts/data.py`. Keep `place` enough to go on from.
- The loss: the line under `torch.autocast` in the loop. `evaluate.py` keeps its own, so that numbers stay comparable.
- The tokenizer: `learn`, `encode` and `pieces` in `scripts/tokenizer.py`. Keep the bytes as tokens, or prove again
  that every text comes back.
- A kernel: put your own operation where `scripts/model.py` calls the library's, and read the timer.
