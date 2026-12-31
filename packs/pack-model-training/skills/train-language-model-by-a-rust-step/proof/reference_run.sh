#!/usr/bin/env bash
# reference_run.sh OUT: the recipe's program on its CPU REFERENCE, with no card, for a proof in a box.
#
# Run from the worktree root. It builds this recipe's program with the tree's own cargo (network off) and runs it
# with --reference on the tiny bytes settings (settings/tiny.json) and row 3's training part, by row 3's pins, for
# 6 steps instead of the settings' 200. It writes OUT/out: config.json, vocabulary.json and model.safetensors in
# row 3's form, and report.json; the run's checkpoint goes to OUT/checkpoints. Row 3's evaluate.py reads OUT/out
# unchanged:
#   python3 -I -B packs/pack-model-training/skills/train-language-model/scripts/evaluate.py OUT/out \
#     packs/pack-model-training/skills/train-language-model/data/held-out.pins.json \
#     packs/pack-model-training/skills/train-language-model/data/held-out OUT/evaluation.json
# The reference is plain loops on one CPU thread: it is for proofs only, and its seconds are never a time to
# compare. Six steps take some seconds. A model of six steps has learned next to nothing: this proves the form of
# the result and that the step runs, not a loss.
#
# Exit 0: the result is written. 1: the run faulted (one line). 2: it could not start (not the worktree root, no
# build).
set -uo pipefail
[ $# -eq 1 ] || { echo "usage: reference_run.sh OUT (from the worktree root)" >&2; exit 2; }
out=$1
recipe=packs/pack-model-training/skills/train-language-model-by-a-rust-step
row3=packs/pack-model-training/skills/train-language-model
for file in "$recipe/rust/Cargo.toml" "$recipe/settings/tiny.json" "$row3/data/training.pins.json"; do
  [ -f "$file" ] || { echo "reference_run: $file is not here (run from the worktree root)" >&2; exit 2; }
done
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/$recipe/rust/target}"
CARGO_NET_OFFLINE=true cargo build --quiet --locked --offline --release --manifest-path "$recipe/rust/Cargo.toml" \
  || { echo "reference_run: the recipe's program does not build" >&2; exit 2; }
# A run does not go on from another's checkpoints: this one's folder is its own, and is emptied first.
rm -rf -- "$out/checkpoints"
"$CARGO_TARGET_DIR/release/rust-step" "$row3/data/training.pins.json" "$row3/data/training" \
  "$recipe/settings/tiny.json" "$out/checkpoints" "$out/out" --reference --steps 6
