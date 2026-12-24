#!/usr/bin/env bash
# on_a_card.sh: the proof of the fused cross-entropy kernel on a card (Objective 58 row 6, first half).
#
# Run from the worktree root, on a machine with a card (sm_89: the house's RTX 4090) and its driver. It needs NO
# kernel toolchain (only components/cuda-kernels/build.sh does, the one the setting ONEIRON_CUDA_RUST_HOME names):
# it uses the two kept forms as they stand in the tree,
#   components/cuda-kernels/built/fused_cross_entropy.rust.sm_89.ptx   (the Rust form, as build.sh built it)
#   components/cuda-kernels/hand/fused_cross_entropy.hand.sm_89.ptx    (the form written by hand)
# and builds, with the tree's own cargo, the program of leaves/leaf-cuda that loads them
# (leaves/leaf-cuda/examples/fused_cross_entropy_on_a_card.rs).
#
# The program opens the card, loads EACH form, launches it on THREE shapes (rows x width x vocabulary):
#   16 x 64 x 64        every size a multiple of the kernel's steps
#   40 x 128 x 43       a vocabulary that is no multiple of the kernel's block of 8 (and rows no multiple of 16)
#   256 x 256 x 8192    the widest
# compares each with the CPU reference (leaf_cuda::reference, plain fp32) and prints, per form and shape,
#   parity <form> <shape> max_abs_diff <x> tolerance <t> ok|FAILED
# then times each form: 20 warm launches, then 200 timed ones (each a launch and the wait for it), and prints
#   time <form> <shape> median <m> us spread <p10>-<p90> us
# It prints the times and JUDGES NOTHING of them.
#
# Exit 0: every parity held. 1: a parity failed. 2: it could not run to its end (no card, no driver, no build).
set -uo pipefail

# THE TOLERANCE, stated here with its reason before any run. It is never tuned after a run: a parity outside it is
# a finding about the kernel, not about this number.
#
#   3e-3, absolute, on the loss of a row.
#
# Reason (bf16 inputs, fp32 accumulation). Every line is a worst case, taken at the widest shape (width 256,
# vocabulary 8192):
# - The inputs add nothing. The program rounds its planted values to bf16 once; the card reads those bits and the
#   CPU reference reads the same bits widened to fp32, which is exact. A product of two bf16 values is exact in
#   fp32 too (8 bits by 8 bits of mantissa).
# - The fp32 accumulation of a logit, a sum of `width` products. The reference adds them in order, rounding to
#   nearest each time; the tensor cores add them 16 at a step in an order of their own and may cut instead of
#   round. A sum of n terms differs from the exact sum by at most (n - 1) * u * (the sum of the terms' sizes),
#   u = 2^-24 for rounding to nearest and 2^-23 for cutting. The planted inputs lie in [-0.25, 0.25], so a product
#   is at most 2^-4 and the sizes sum to at most 16:
#       reference   255 * 2^-24 * 16 < 2.5e-4          card   255 * 2^-23 * 16 < 4.9e-4
#   so a logit of the card is within 7.4e-4 of the reference's. The loss is the log-sum-exp of the logits minus the
#   target's logit; the log-sum-exp moves by at most the largest move of a logit and the target's logit by its own:
#   at most 2 * 7.4e-4 < 1.5e-3.
# - The fp32 accumulation of the sum of exponents, which moves the loss by its relative error. The reference adds
#   8192 values of exp(logit - top) in order: 8191 * 2^-24 < 4.9e-4. On the card a lane keeps the sum over the 2048
#   logits it holds of a row; at each it multiplies what it has by exp(top before - top after) and adds one exp. The
#   kernels take exp as ex2.approx, taken here as within 2 units in the last place (2^-22), and a step rounds once
#   (2^-24): 2048 * (2^-22 + 2^-24) < 6.2e-4.
# - The fold of the four lanes of a row, lg2.approx and the last additions (of numbers below 16): below 1e-5.
# Together below 2.7e-3; 3e-3 is the next round number.
#
# What it still tells apart: the losses of the planted rows differ from one another by about 0.1, and one entry of
# the vocabulary left out, or one beyond its edge taken in, moves a loss by about 1 / vocabulary: 1.5e-2 at 64
# entries, 2.3e-2 at 43. So a kernel that mixed up rows, entries or targets is far outside it at every shape, and
# one that is wrong at the vocabulary's edge is far outside it at the two small shapes (which is why the vocabulary
# that is no multiple of the block is a small one).
tolerance=3e-3

kept=components/cuda-kernels
rust_form=$kept/built/fused_cross_entropy.rust.sm_89.ptx
hand_form=$kept/hand/fused_cross_entropy.hand.sm_89.ptx
for file in Cargo.toml leaves/leaf-cuda/Cargo.toml "$rust_form" "$hand_form"; do
  [ -f "$file" ] || { echo "on_a_card: $file is not here (run from the worktree root)" >&2; exit 2; }
done

echo "on_a_card: tolerance $tolerance (absolute, per row; bf16 inputs, fp32 accumulation; stated before the run)"
CARGO_NET_OFFLINE=true cargo run --locked --offline --release -p leaf-cuda --example fused_cross_entropy_on_a_card -- \
  "$tolerance" "rust=$rust_form" "hand=$hand_form"
status=$?
case $status in
  0) exit 0 ;;
  1) echo "on_a_card: a parity FAILED" >&2; exit 1 ;;
  *) echo "on_a_card: could not run to the end (exit $status of the build or the program)" >&2; exit 2 ;;
esac
