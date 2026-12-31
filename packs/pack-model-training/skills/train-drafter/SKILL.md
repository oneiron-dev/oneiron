---
name: train-drafter
description: Train a local bigram drafter and compare it with the incumbent on held-out vault turns.
version: 1.0.0
role: workflow
intent: "Train and paired-evaluate a per-vault speculative drafter checkpoint against the incumbent drafter on held-out vault turns grouped by source family, emitting an OF-577 offer summary naming cost, place, and rows; never bind a losing or target-mismatched drafter."
---
# Train a drafter

Run nightly for one vault, with permission to train on its turns. Keep the incumbent until a
challenger for the **same target** wins. Run each command in a fenced `program.run` with network
off, read-only inputs and a fresh writable output. Only Python 3's standard library is needed.
Never give the training step the held-out turns. The scripts do not change any seat.

## Train and compare

- `scripts/train.py ROWS SETTINGS OUT [BASE]` learns from scratch or continues a pinned checkpoint.
- `scripts/evaluate.py CANDIDATE INCUMBENT HELD_OUT SETTINGS REPORT` compares on the same turns.

For a local trial from this folder, use zero rows for the untrained incumbent:

```sh
python3 -I -B scripts/train.py /dev/null settings/tiny.json incumbent.safetensors
python3 -I -B scripts/train.py data/training.jsonl settings/tiny.json candidate.safetensors
python3 -I -B scripts/evaluate.py candidate.safetensors incumbent.safetensors data/held-out.jsonl settings/tiny.json report.json
python3 -I -B -m unittest discover -v -s tests -t . -p 'test_recipe.py'
```

Supply JSON lines like `{"tokens": [7, 8, 1], "source_family": "mail"}`. Each turn has one or
more integer ids in `[0, vocab_size)`. Blank lines and extra fields are ignored. Split by source
before training. Training can omit the family; each held-out turn needs a family and at least two
tokens. Hold out at least two distinct families. A malformed input, bad pin or corrupt checkpoint
ends the command with exit 1, without writing its result. A valid comparison that loses writes
`passed: false`.

Pin `target_model`, `target_tokenizer`, `vocab_size` and the EXL3 runtime (`runtime: "exl3"`,
the default) in SETTINGS. Use the target's exact token ids. Both checkpoints must match all
four settings. The safetensors file holds `draft_logits`, one F32 square table indexed by current
and next id. Each entry is the log of the transition count, starting with positive `smoothing`
and adding positive `learning_rate` per occurrence (both default to 1). BASE already includes
the smoothing and carries its row count and training `seed` forward. The seed defaults to
`EVALUATION_SEED = 0x0D2AF7E2`. Evaluation always uses this seed. No sampling is needed: take the
highest logit, breaking ties by lowest id.

## Read the result before changing the seat

Draft up to `draft_k` tokens at a time (default 4). Accept the exact matching prefix, then resume
at the target's correction on a mismatch. Count every divergence; `followed_divergences_max`
limits the number followed per turn (unset means all), not the cases scored. Compare accepted
tokens per draft and exact next-token agreement as paired differences per turn. Average within
each source family first. Noise is the sample standard deviation of family means divided by the
square root of the family count. Require positive `gain > 2 * noise` and **NOT-WORSE = A**:
the mean agreement delta less twice its own noise must be at least `-not_worse_margin` (default 0).

Show the OF-577 offer alongside the do-nothing baseline (keep the current drafter, its score and
monthly cost). Name the seat, place (local vault here), training and held-out rows and family
count. This recipe has no price quote: unknown cost is `null`, never zero. Training always asks
for approval. A switch needs explicit opt-in for auto-approval; unknown costs or cases, a new
download or a pricier candidate block it.

Keep the files with the run. Use `train.test` → `train.bind(role="drafter")` → `train.unbind`
for a scored promotion and rollback. Proceed to bind only on approval, a clean held-out split,
a win and matching target pins; never override a loss. If the drafter must be withdrawn,
`train.unbind` restores the previous seat.
