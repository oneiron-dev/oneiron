#!/usr/bin/env bash
# on_a_card.sh: the proof, on a card, of the recipe train-language-model-by-a-rust-step (Objective 58 row 6, the
# training step on the card).
#
# THE BOOKING. What this script wants of the card, by its parts (name the parts as arguments; none means the first
# five):
#   parity oracle evaluation   About 0.5 GiB of card memory while this recipe's own program runs: its buffers are
#                              under 64 MiB (the tiny model, one batch, every value of one step kept), the rest is
#                              the driver's context (the 6a proof held 392 MiB, mostly that). Row 3's programs (the
#                              oracle of `oracle`, the evaluation of `evaluation`) are PyTorch, which takes a card
#                              when it sees one and then holds its own context and libraries: that was NOT measured
#                              where this was written (a builder's box has no card); book 2 GiB more for it. The
#                              card need not be held alone for these three.
#   time fence                 The card HELD ALONE for all of both: every run in them is timed. `time` is 18 runs
#                              and their evaluations, and up to 18 more when rounds are made again: two settings
#                              files by three seeds, three runs a round (row 3, this recipe, row 3 again), and
#                              before the larger file's rounds one oracle pair at its sizes, not timed. A run of
#                              the tiny file takes seconds; one of proof/larger-settings.json 39 s or more as its
#                              note reckons, likely one to three minutes: book an hour. This recipe's buffers there
#                              are under 128 MiB (1.25 times the width, 1.5 times the layers of the tiny model).
#                              `fence` is six runs more when a way into the fence is given, and nothing when not.
#   profile                    The card HELD ALONE: it measures times. One run of this recipe's program and none of
#                              row 3's: three spans of 200 steps of proof/larger-settings.json, seconds in all, in
#                              the 0.5 GiB of the first line. It runs ONLY WHEN IT IS NAMED.
#   No argument runs the first five in that order: book the card alone, with 2.5 GiB of its memory.
#
# Run from the worktree root, on a machine with a card (sm_89: the house's RTX 4090), its driver, and row 3's
# library (python3 with PyTorch). It needs NO kernel toolchain and no network: the kernels are the kept built forms
# in components/cuda-kernels/built/, loaded as they stand; the tree's own cargo builds this recipe's program
# (rust/, a workspace of its own) and that is the only build.
#
# What it prints, and what it judges:
#   (a) parity <kernel> <forward|backward> <shape> max_abs_diff <x> tolerance <t> ok|FAILED
#       Each kept kernel of the step against its plain CPU reference in Rust (rust/src/reference.rs) on planted
#       inputs, on two models' sizes: `tiny` (the tiny settings', one layer) and `odd` (vocabulary 43, context 5,
#       3 heads, width 12, batch 3: multiples of nothing, so a kernel wrong at an edge shows). Every slice a kernel
#       only stores is filled with NaN before its launch, as leaf_cuda::parity does, so an element left alone fails.
#       And `refused load: <the driver's words and its log>`: a planted broken module must be refused WITH the
#       driver's own error log.
#   (b) oracle whole_step steps <N> rust_loss <x> oracle_loss <y> abs_diff <d> tolerance <t> ok|FAILED
#       The whole step against row 3's stack, from the same start and on the same batches.
#   (c) the evaluation line of row 3's evaluate.py, unchanged, on this recipe's result, then
#       evaluation held_out_loss <x> unigram_baseline <y> ok|FAILED
#   (d) `run file=<file> seed=<s> ...` as each run ends; then from proof/judge_time.py, for each settings file: the
#       larger file's `oracle larger whole_step steps <N> ... ok|FAILED`; one `round <file> seed <s> make <m>: ...`
#       line for each make of a round (each run's seconds and tokens_a_second, the ratio and the noise; `made again`,
#       `marked noisy`, `unknown`, `FAILED`); and one line `verdict <file>: median ratio <r>, worst seed <s> at <r>,
#       largest noise <n> %: gap: ...` or `...: no gap shown`. Then `hand form: not measured: <why>`.
#       NO BAR ON THE GAP: what is judged is the measurement, as stated below.
#   (f) fence: ... or `fence: not measured: <why>`.
#   (g) profile <kernel> launches a step <n> share of the step's time <p> % (<ms> ms a step, <us> us a launch)
#       One line for each kernel the step launches on proof/larger-settings.json, the largest share first, by the
#       card's own clock; then `profile step: ...` and `profile step with no mark: ...`, the step's time by that
#       clock and by the host's. NOTHING OF IT IS JUDGED: it says where a step's time goes.
#   The program itself prints `launches a step <n>` and, for each kept module, `load <kernel> ptx <ms> ms`: every
#   module is loaded before the timed span.
#
# Exit 0: every part asked for ran and everything judged held. 1: something judged FAILED. 2: a part could not run
# to its end (no card, no driver, no build, no PyTorch; of `time` and `profile`, a card that was not held alone).
set -uo pipefail

# ---------------------------------------------------------------------------------------------------------------
# EVERY NUMBER THIS SCRIPT JUDGES BY, stated here with its reason BEFORE any run. None is tuned after a run: a
# result outside one is a finding about the kernel or the step, not about the number.
# ---------------------------------------------------------------------------------------------------------------
#
# (a) THE TOLERANCES OF THE PARITIES: absolute, on each element a kernel stores. All in fp32.
# The planted inputs lie in [-0.25, 0.25] (the optimizer's second moment in [0.01, 0.25]), so a product of two is at
# most 1/16. u = 2^-24 = 6e-8 is one rounding to nearest, relative. The card's kernels add in the same order as the
# references but FUSE a product into the sum it is added to (fma), where a reference rounds the product first. For a
# sum of n products whose sizes sum to S, the reference is within n * u * S of the exact sum and the card within
# (n - 1) * u * S: the two are within 2 * n * u * S of each other. Every line below is that worst case at the
# largest planted shape (`tiny`: 1024 rows, width 64, vocabulary 256, 64 places, 2 heads of 32).
#
#   take_windows                 0 differing words: it copies tokens.
#   embed_forward, add, multiply, dropout_forward, embed_backward_tokens, embed_backward_places,
#   linear_backward_bias         1e-6. Each is one operation an element, or additions alone in the reference's
#                                order (no product to fuse), all rounded to nearest on both sides: the same bits
#                                are expected. 1e-6 is one unit in the last place of the largest partial sum (below
#                                16), and far below what they tell apart: a mask on the wrong element differs by
#                                1 / keep (over 1), a row added to the wrong entry by a planted value (about 0.1).
#   linear_forward               5e-4: n = 256 inputs, S = 256 / 16 = 16: 2 * 256 * u * 16 = 4.9e-4.
#   linear_backward_input        5e-4: n = 256 outputs, the same sum.
#   linear_backward_weight       8e-3: n = 1024 rows, S = 64: 2 * 1024 * u * 64 = 7.9e-3. The values are sums of
#                                1024 products and spread by about 0.7, so a wrong index is about 1 away.
#   layer_norm_backward_parameters  8e-3: the gain's gradient is the same sum over 1024 rows.
#   layer_norm_forward           2e-4. The mean is additions alone and one division: the same bits. The sum of the
#                                64 squares is a sum of terms of one sign, so both sides are within 64 * u of it
#                                RELATIVELY, 7.7e-6 between them; the root and the reciprocal are rounded to
#                                nearest (sqrt.rn, rcp.rn), so `spread` agrees to 4e-6 of itself. A planted row's
#                                variance is near 0.02 and far above 1e-3, so `spread` is under 32: 1.3e-4.
#                                `normed` is at most sqrt(64) = 8 in size: 3.2e-5. `out` is `normed` times a gain
#                                of at most 0.25. 2e-4 is the next round number; LayerNorm without its epsilon is
#                                1.7e-3 away in `spread`.
#   layer_norm_backward_input    1e-6: the two means are sums of 64 products (S = 4 and S = 1) divided by 64:
#                                within 5e-7 and 1.2e-7; what is stored is that times a planted `spread` of at most
#                                0.25: under 2e-7. Without its mean terms it is about 1e-3 away.
#   attention_forward_weights    5e-5. A score is a sum of 32 products (S = 2) times 1/sqrt(32): within 1.4e-6. Its
#                                exponent below the line's largest is ex2.approx on the card, taken as within 2
#                                units in the last place (2.4e-7), of an argument that moved by at most 2.8e-6;
#                                the sum of at most 64 exponents adds 64 * u on each side. A weight is at most 1 and
#                                agrees to 1e-5 of itself. A line that saw one place too many is 1 / (64 * 65) =
#                                2.4e-4 away at least.
#   attention_forward_mix, attention_backward_weights, attention_backward_softmax, attention_backward_qkv
#                                5e-5: each is a sum of at most 64 products, S = 4: 2 * 64 * u * 4 = 3.1e-5 (the
#                                softmax's gradient is that sum times a weight of at most 0.25).
#   gelu_forward, gelu_backward  1e-6. The card takes the share of a normal below x from Abramowitz and Stegun's
#                                7.1.26 with f32 constants (within 7.5e-8 of it: checked in fp64 over [-6, 6]), in
#                                about ten fp32 operations on numbers of size 1.5 at most and one ex2.approx:
#                                within 5e-7. The planted x and gradient are at most 0.25, so what is stored is
#                                within 1.4e-7.
#   softmax_cross_entropy forward (the loss of a row)   5e-5: the sum of 256 exponents is within 256 * u of itself
#                                on each side (3.1e-5 together), the exponents are ex2.approx (3e-7), and the
#                                logarithm moves by the sum's relative error; lg2.approx adds about 1e-6.
#   softmax_cross_entropy backward (the gradient)       5e-8: it is (share - hit) / rows. At `odd` (15 rows, 43
#                                entries) a share is at most 0.04 and agrees to 5.6e-6 of itself: 1.5e-8 after the
#                                division by 15. At `tiny` it is divided by 1024 and is under 1e-9. The gradients
#                                of `tiny` are about 4e-6 and those of two entries differ by about 1e-6.
#   adamw_step                   2e-7, on the parameter and both moments after one step from planted moments (rate
#                                3e-3, betas 0.9 and 0.95, decay 0.01, the fourth step). The moments are one fused
#                                product each: within 4e-8. The step is at most 9.6e-3 and its divisor at least
#                                0.22, so the parameter is within 4e-8 too. A step WITHOUT the decay is 3e-5 of the
#                                parameter away: 3e-6 at a planted 0.1.
parity_tolerances=(
  take_windows:forward=0
  embed_forward:forward=1e-6 add:forward=1e-6 multiply:backward=1e-6 dropout_forward:forward=1e-6
  embed_backward_tokens:backward=1e-6 embed_backward_places:backward=1e-6 linear_backward_bias:backward=1e-6
  linear_forward:forward=5e-4 linear_backward_input:backward=5e-4 linear_backward_weight:backward=8e-3
  layer_norm_forward:forward=2e-4 layer_norm_backward_input:backward=1e-6
  layer_norm_backward_parameters:backward=8e-3
  attention_forward_weights:forward=5e-5 attention_forward_mix:forward=5e-5
  attention_backward_weights:backward=5e-5 attention_backward_softmax:backward=5e-5
  attention_backward_qkv:backward=5e-5
  gelu_forward:forward=1e-6 gelu_backward:backward=1e-6
  softmax_cross_entropy:forward=5e-5 softmax_cross_entropy:backward=5e-8
  adamw_step:forward=2e-7
)

# (b) THE WHOLE STEP AGAINST THE ORACLE: N and the tolerance.
#
# The oracle is row 3's stack: its model (scripts/model.py), its library's AdamW and its schedule (scripts/train.py),
# driven by proof/oracle.py, which imports row 3's programs as they stand. Both stacks start from ONE file,
# model.safetensors in row 3's form, which row 3's own `weights` writes of row 3's model at the settings' seed; and
# both read the SAME batches: oracle.py writes the window starts of every step's batch, in the order row 3's
# `Batches` hands them out, to one file of u32, and this recipe's program takes that file (--batches) in the place
# of its own order. DROPOUT IS 0 for both, in the proof's settings file (proof/oracle-settings.json): the two
# stacks' random streams differ, so a mask of one is not a mask of the other.
#
#   N = 30 steps of the tiny settings, with the whole schedule in them: the rate climbs over 20 steps of warmup to
#   its top, 3e-3, and falls along the cosine to its floor over the last 10. Thirty times every part of the step
#   works on what it made itself: the forward pass, each gradient, both moments and their corrections, the decay,
#   the schedule's numbers. The number compared is the loss of the batch AFTER the last step with nothing updated
#   (`loss after 30 steps`), in fp32 on both sides.
#
#   The tolerance: 2e-3, absolute, on that loss. NOT BIT FOR BIT: the two stacks round differently. PyTorch's
#   products add in an order of its own; this recipe's kernels add in the order of the index with fused products,
#   and take their exponents, logarithms and the error function from ex2.approx, lg2.approx and a formula. A
#   reckoning, and not a bound, since training feeds its own rounding back: a gradient is a sum of up to 1024
#   terms, so the two stacks' gradients agree to about 1024 * u = 6e-5 of themselves at worst; AdamW's step of a
#   parameter is at most about the rate, and the rates of the 30 steps sum to 0.047, so two parameters drift apart
#   by at most about 6e-5 * 0.047 = 2.8e-6; the loss moves by the gradient times that, and the sizes of the
#   gradient's 120,576 elements sum to a few hundred: about 1e-3 if every drift pushed the same way. 2e-3 is twice
#   that. What it tells apart: over these 30 steps the loss falls by more than a nat from ln(256) = 5.55, and a
#   step wrong in a gradient, a moment, a correction or the schedule ends more than 1e-2 away. What it does NOT
#   tell apart: the decay, which moves this loss by about 5e-4 at these settings; (a) holds the optimizer's kernel
#   to its reference at 2e-7 with the decay in it, and the box's tests hold the reference to the formula.
oracle_steps=30
oracle_tolerance=2e-3

# (c) THE EVALUATION. Row 3's evaluate.py, unchanged, reads this recipe's result (config.json, vocabulary.json and
# model.safetensors in row 3's form) and holds it to its causality case before it hands back a loss. Judged here:
# that it ran to its line, and that the held-out loss is UNDER the unigram baseline it prints beside it (a model
# that does not end under it has learned nothing about order: row 3's own words).

# (d) THE TIME: how it is measured, and what of it is judged. NO BAR ON THE GAP: part (d) is done when the gap is
# named, either way. What passes or fails is the MEASUREMENT (Design's rulings of 24 Dec, 18:16 and 21:00).
#
#   TWO SETTINGS FILES, each handed the same to both programs: the tiny one (settings/tiny.json), and
#   proof/larger-settings.json, one where the card has work to do (width 80, 3 layers and 100,000 steps of the same
#   16 x 64 tokens). Its note reckons why its slower side runs 30 s or more; both programs refuse a name they do not
#   know, so the script hands them a copy without the note.
#   THE SEEDS: 58 (the settings' own), 59 and 60. A run takes a copy of its file with that one number changed.
#   A ROUND is a triple with a twin, of one file and one seed: row 3, this recipe, row 3 again, back to back; two
#   files by three seeds are 18 runs. Its ratio is this recipe's time over the mean of the two row 3 times; its
#   noise is the difference of the two row 3 times over their mean. A round over 2 per cent of noise, or unknown, is
#   made again ONCE; over 2 per cent again, it is marked noisy and counts as it is.
#   THE TIME of a run: its loop's own timer (report.json, `timer.seconds`: from before the first step to after the
#   last, the card done, the checkpoints' writing in it; each recipe times itself the same way), and for this
#   recipe the load times of its modules with it (its report's `modules`, each `load_seconds`): row 3's first loads
#   on a card fall inside its span and cannot leave it without a change of row 3, so the loads count on both sides.
#   Building and reading the data stay outside on both. Each round line prints both parts, the seconds, and the
#   tokens a second over them.
#   THE CARD HELD ALONE: before and after each run the script asks the card's tool for the compute processes on the
#   machine's cards (nvidia-smi --query-compute-apps); between two runs none is the script's own. A round with any
#   other, or with no answer, is unknown.
#   THE LOSS. The tiny file is held to the goal (below): every run of every round, row 3's two and this recipe's
#   one; a round with a run over it is FAILED, not made again. The larger file has no honest held-out goal: its
#   10,524 bytes passed 10,000 times give a held-out loss that says how much was learnt by heart. So before its
#   rounds comes ONE pair, not timed: part (b)'s oracle at its sizes (below); over its tolerance it is FAILED, and
#   no round of the file is timed. Then its runs take the file as it is, each recipe by its own streams, and each
#   is judged at its end: every step taken (the report's `steps` and `tokens`) and the loss a finite number; row
#   3's evaluation of each is printed, not judged. And its slower side, the larger of this recipe's time and row
#   3's mean, must run 30 s or more, as the file states: a round under that is FAILED (the file then gives the card
#   too little work), not made again.
#   THE VERDICT, one line a file: the median ratio of its three rounds, the worst seed's ratio (the largest), the
#   largest noise, and the gap, how far the median lies from 1: named ahead or behind, or `no gap shown` when it is
#   smaller than the largest noise. A file with a FAILED round is FAILED; one with a round unknown again is unknown,
#   and then part (d) could not run to its end.
#   The arithmetic is proof/judge_time.py's: it reads the run lines and prints the round lines and the verdict
#   lines, and its --self-test holds it to stand-in runs with no card.
#   NO HAND FORM is measured: Design's part (5), a hand form beside this recipe in a triple of its own (Rust, hand,
#   Rust), is not built in this row, and the script says so.
#
#   The goal: a held-out loss of 2.6 nats a token or less, by row 3's evaluate.py on row 3's held-out part, after
#   the tiny settings' run on bytes (200 steps of 16 x 64 tokens). Reason: row 3's recipe ends that run at 2.35 on
#   the builders' CPU (its SKILL.md), and the unigram baseline of that part is 3.78. 2.6 is far under what counting
#   bytes gives, so only a model that learned from the text before a byte reaches it; and it leaves 0.25 nats over
#   row 3's 2.35 for what differs between the seeds and between the two recipes, whose orders of the data and
#   dropout masks are their own. It was named before this recipe ran on any card. A run over it is a finding about
#   the goal or the recipe, not a judgment of a time.
#
#   The larger file's oracle pair: N = 30 steps, as in (b), at that file's sizes (width 80, 3 layers; its tokens,
#   batches, optimizer and schedule are the tiny settings'), from one start by --start and on the same batches by
#   --batches, dropout 0, the loss after the 30 steps in fp32 on both sides. The tolerance: 5e-3, absolute, on that
#   loss: (b)'s reckoning made again for these sizes. The gradients are still sums of up to 1024 terms (the rows;
#   the widest product sums 4 x 80 = 320), so the two stacks' gradients agree to about 6e-5 of themselves at worst;
#   the same 30 rates sum to 0.047; two parameters drift apart by at most about 2.8e-6, as in (b). A third block on
#   the way back adds its sums of 320 terms, as the tiny model's two blocks add theirs of 256: the reckoning counts
#   the longest sum, as (b)'s does. The gradient now has 259,280 elements, 2.15 times the tiny's 120,576, and each
#   is up to 1.12 times as large: a gradient on a block's weight comes through the layer above it as a sum over the
#   width of terms of either sign, so it grows as the root of the width, (80 / 64)^0.5. So their sizes sum to about
#   2.4 times (b)'s few hundred: about 2.4e-3 if every drift pushed the same way. 5e-3 is twice that, and half of
#   (b)'s measure of a step wrong in a gradient, a moment, a correction or the schedule, which ends more than 1e-2
#   away: it still tells one apart. As in (b) it does not tell the decay apart (here about 2.4 times (b)'s 5e-4);
#   (a) holds the optimizer's kernel to its reference with the decay in it.
goal_loss=2.6
seeds=(58 59 60)
noise_bar=2
least_seconds=30
larger_oracle_tolerance=5e-3

# (f) THE FENCE: at most 1 per cent of the timed span. It is measured only when the caller gives a way into the
# training unit's fence on the card: RUST_STEP_FENCE, a command that runs its arguments inside the fence (the
# worktree and the run's folders readable and writable in it). Then the tiny run of seed 58 is timed three times
# bare and three times inside the fence, turn by turn, and the cost is the median inside over the median bare.
# Without it nothing is measured and nothing is claimed.
fence_bar=1

# (g) THE PROFILE: where a step's time goes, kernel by kernel (Design's sheet of 25 Dec 00:58, point 3a). It is
# measured before a kernel is remade, it judges nothing, and it runs only when it is named.
#
#   THE FILE: proof/larger-settings.json as part (d) hands it to both programs: its note dropped, its dropout kept.
#   That is the step whose time part (d) names. With its dropout it is 132 launches of 23 kernels; the 112 launches
#   of 21 kernels that the program prints at these sizes in part (d) are of the oracle pair, whose dropout is 0.
#   THE CLOCK is the card's own: CUDA events (the driver's cuEventCreate, cuEventRecord and cuEventElapsedTime),
#   taken through leaf-cuda, the tree's one place for CUDA. The kernel toolchain's own timer (cuda-core's Event,
#   its `elapsed_ms`) is the same three calls of the driver, and this recipe takes no crate of the toolchain. The
#   program records one event on the step's one stream before the step's first launch and one after every launch.
#   The card stamps an event when it has done all that the stream was asked before it, so the time from one event
#   to the next is the card's time for the launch between them, and the times of a step's launches add up to the
#   step's time with nothing left out. The driver states a resolution of about half a microsecond.
#   HOW A LINE IS READ. A launch's time holds its kernel's work and, where the host asked for the launch later than
#   the card was free, the card's wait for the host. So every marked step is taken ALONE (the stream done before
#   it), and `profile step:` prints beside the card's time when the host had asked the step's last launch: asked
#   well before the card was done, the host was ahead, the card waited for nothing and the shares are the kernels'
#   own; asked about when the card was done, the shares hold the host's time too. The events have a cost of their
#   own: `profile step with no mark:` is the same number of steps with no event, back to back as a run takes them,
#   by the host's clock, to hold beside the marked step's time. The driver's own note on its elapsed time holds as
#   well: whatever else is at work on the card lies in it, hence the card held alone.
#   THE STEPS: 200 a span, and three spans one after the other, each on batches of its own, from the weights and on
#   the batches a run of the file starts with: warm (not timed), with no event, marked. A line is then a mean over
#   200 steps, 200 launches of its kernel or more; at the 3 ms a step that part (d) measured a span is under a
#   second.
#   THE DRIVER: leaf-cuda takes cuEventElapsedTime under the name the CUDA 13.4 header gives it,
#   cuEventElapsedTime_v2 (the toolchain's cuda-bindings dates that name to CUDA 12.8). A driver library without
#   it is refused when the card is opened, in words that name the call.
profile_steps=200

# ---------------------------------------------------------------------------------------------------------------
recipe=packs/pack-model-training/skills/train-language-model-by-a-rust-step
row3=packs/pack-model-training/skills/train-language-model
kept=components/cuda-kernels/built
pins=$row3/data/training.pins.json
data=$row3/data/training
cannot() { echo "on_a_card: $*" >&2; exit 2; }

parts=("$@")
[ ${#parts[@]} -gt 0 ] || parts=(parity oracle evaluation time fence)
for part in "${parts[@]}"; do
  case $part in
    parity | oracle | evaluation | time | fence | profile) ;;
    *) cannot "usage: $recipe/proof/on_a_card.sh [parity] [oracle] [evaluation] [time] [fence] [profile]" ;;
  esac
done
asked() { local part; for part in "${parts[@]}"; do [ "$part" = "$1" ] && return 0; done; return 1; }

for file in Cargo.toml leaves/leaf-cuda/Cargo.toml "$recipe/rust/Cargo.toml" "$recipe/rust/Cargo.lock" \
  "$recipe/settings/tiny.json" "$recipe/proof/oracle-settings.json" "$recipe/proof/oracle.py" \
  "$row3/scripts/evaluate.py" "$row3/scripts/train.py" "$pins" "$kept/adamw_step.rust.sm_89.ptx"; do
  [ -f "$file" ] || cannot "$file is not here (run from the worktree root)"
done
grep -q "\"steps\": $oracle_steps," "$recipe/proof/oracle-settings.json" \
  || cannot "$recipe/proof/oracle-settings.json does not hold the $oracle_steps steps stated here"
grep -q '"dropout": 0.0}' "$recipe/proof/oracle-settings.json" \
  || cannot "$recipe/proof/oracle-settings.json does not set the dropout to 0"

# The one build: this recipe's program, by the tree's own cargo, with the network off. No kernel is built.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/$recipe/rust/target}"
CARGO_NET_OFFLINE=true cargo build --locked --offline --release --manifest-path "$recipe/rust/Cargo.toml" \
  || cannot "the recipe's program does not build"
program=$CARGO_TARGET_DIR/release/rust-step
[ -x "$program" ] || cannot "the build left no $program"

work=$(mktemp -d "${TMPDIR:-/tmp}/rust-step-on-a-card.XXXXXX") || cannot "no temporary folder"
trap 'rm -rf -- "$work"' EXIT
failed=0

# One number of a JSON file: number_of FILE NAME [NAME].
number_of() {
  python3 -I -c 'import json, sys
value = json.load(open(sys.argv[1]))
for name in sys.argv[2:]:
    value = value[name]
print(value)' "$@"
}
# A settings file of proof/ as both programs take it, its `note` (the file's reckoning, no setting) dropped:
# settings_copy FILE COPY [STEPS]. With STEPS, the oracle's form of it at its sizes: dropout 0, STEPS steps and one
# checkpoint at their end.
settings_copy() {
  python3 -I -c 'import json, sys
value = json.load(open(sys.argv[1]))
del value["note"]
if len(sys.argv) > 3:
    steps = int(sys.argv[3])
    value["model"]["dropout"] = 0.0
    value["steps"], value["checkpoints"] = steps, {"every": steps, "keep": 1}
with open(sys.argv[2], "w") as copy:
    copy.write(json.dumps(value, indent=2) + "\n")' "$@"
}

# How many compute processes the card's tool lists on the machine's cards, or `unread` when it gives no answer.
# Between two runs of part (d) none is the script's own: any is another's, and the card is not held alone.
others_on_card() {
  local listed
  listed=$(nvidia-smi --query-compute-apps=pid --format=csv,noheader,nounits 2> /dev/null) || { echo unread; return 0; }
  printf '%s\n' "$listed" | grep -c '[0-9]'
}

# One run of a recipe on a settings file of one seed: run_of [--settings FILE] RECIPE SEED FOLDER [a command to run
# it inside]. FILE, the tiny settings when it is not named, holds `"seed": 58,`; FOLDER/settings.json is FILE with
# that one number changed, and both programs are handed that copy. It leaves FOLDER/out (the result) and
# FOLDER/evaluation.json (row 3's evaluation of it).
run_of() {
  local from=$recipe/settings/tiny.json
  if [ "$1" = --settings ]; then
    from=$2
    shift 2
  fi
  local which=$1 seed=$2 folder=$3
  shift 3
  mkdir -p "$folder" || return 2
  sed "s/\"seed\": 58,/\"seed\": $seed,/" "$from" > "$folder/settings.json"
  grep -q "\"seed\": $seed," "$folder/settings.json" || return 2
  if [ "$which" = rust-step ]; then
    "$@" "$program" "$pins" "$data" "$folder/settings.json" "$folder/checkpoints" "$folder/out" --kernels "$kept" \
      || return 2
  else
    "$@" python3 -I -B "$row3/scripts/train.py" "$pins" "$data" "$folder/settings.json" "$folder/checkpoints" \
      "$folder/out" || return 2
  fi
  python3 -I -B "$row3/scripts/evaluate.py" "$folder/out" "$row3/data/held-out.pins.json" "$row3/data/held-out" \
    "$folder/evaluation.json" || return 2
}

if asked parity; then
  echo "on_a_card: (a) each kept kernel against its CPU reference; tolerances absolute, stated before the run"
  "$program" parity "$kept" "${parity_tolerances[@]}"
  case $? in
    0) ;;
    1) echo "on_a_card: a parity FAILED" >&2; failed=1 ;;
    *) cannot "the parities could not run to their end" ;;
  esac
  "$program" refused-load
  case $? in
    0) ;;
    1) echo "on_a_card: the refused load FAILED: the planted broken module was taken, or no log came back" >&2
       failed=1 ;;
    *) cannot "the refused load could not run to its end" ;;
  esac
fi

if asked oracle; then
  echo "on_a_card: (b) the whole step against row 3's stack: $oracle_steps steps, tolerance $oracle_tolerance" \
    "(absolute, on the loss after them; same start, same batches, dropout 0; stated before the run)"
  settings=$recipe/proof/oracle-settings.json
  python3 -I -B "$recipe/proof/oracle.py" start "$row3" "$pins" "$data" "$settings" "$work/start" \
    || cannot "the oracle's start could not be written"
  oracle_line=$(python3 -I -B "$recipe/proof/oracle.py" steps "$row3" "$pins" "$data" "$settings" "$work/start") \
    || cannot "the oracle's steps could not run"
  echo "$oracle_line"
  rust_lines=$("$program" "$pins" "$data" "$settings" "$work/oracle-checkpoints" "$work/oracle-out" \
    --kernels "$kept" --start "$work/start" --batches "$work/start/batches.u32" --loss-after) \
    || cannot "the recipe's steps from the oracle's start could not run"
  echo "$rust_lines"
  oracle_loss=$(echo "$oracle_line" | sed -n "s/^oracle loss after $oracle_steps steps \([^,]*\),.*/\1/p")
  rust_loss=$(echo "$rust_lines" | sed -n "s/^loss after $oracle_steps steps \(.*\)$/\1/p")
  [ -n "$oracle_loss" ] && [ -n "$rust_loss" ] || cannot "a loss after $oracle_steps steps was not printed"
  number='^[0-9]+(\.[0-9]+)?$'
  if [[ $rust_loss =~ $number && $oracle_loss =~ $number ]]; then
    awk -v r="$rust_loss" -v o="$oracle_loss" -v t="$oracle_tolerance" -v n="$oracle_steps" 'BEGIN {
      d = r - o; if (d < 0) d = -d
      held = (d <= t + 0)
      printf "oracle whole_step steps %d rust_loss %s oracle_loss %s abs_diff %.3e tolerance %s %s\n", n, r, o, d, t,
        held ? "ok" : "FAILED"
      exit !held
    }' || { echo "on_a_card: the whole step is FAILED against the oracle" >&2; failed=1; }
  else
    # A loss that is no number (a NaN, an infinity) is outside every tolerance.
    echo "oracle whole_step steps $oracle_steps rust_loss $rust_loss oracle_loss $oracle_loss abs_diff NaN" \
      "tolerance $oracle_tolerance FAILED"
    echo "on_a_card: the whole step is FAILED against the oracle" >&2
    failed=1
  fi
fi

if asked evaluation; then
  echo "on_a_card: (c) row 3's evaluate.py, unchanged, on the result of this recipe's tiny run"
  run_of rust-step 58 "$work/evaluation" || cannot "the tiny run or its evaluation could not run to its end"
  held_out=$(number_of "$work/evaluation/evaluation.json" held_out_loss) || cannot "the evaluation holds no loss"
  unigram=$(number_of "$work/evaluation/evaluation.json" unigram_loss) || cannot "the evaluation holds no baseline"
  if awk -v a="$held_out" -v b="$unigram" 'BEGIN { exit !(a + 0 < b + 0) }'; then verdict=ok; else
    verdict=FAILED
    failed=1
  fi
  echo "evaluation held_out_loss $held_out unigram_baseline $unigram $verdict"
fi

if asked time; then
  echo "on_a_card: (d) the time: settings/tiny.json and proof/larger-settings.json, seeds ${seeds[*]}, each round" \
    "row 3, this recipe, row 3 again with the card held alone; judged by proof/judge_time.py, no bar on the gap"
  judge=$recipe/proof/judge_time.py
  for needed in "$judge" "$recipe/proof/larger-settings.json"; do
    [ -f "$needed" ] || cannot "$needed is not here (run from the worktree root)"
  done
  command -v nvidia-smi > /dev/null || cannot "part time asks nvidia-smi whether the card is held alone: it is not here"
  lines=$work/time.lines
  echo "rules goal_loss=$goal_loss noise_percent=$noise_bar least_seconds=$least_seconds" > "$lines"
  settings_copy "$recipe/proof/larger-settings.json" "$work/larger.json" \
    || cannot "$recipe/proof/larger-settings.json is no settings file with its note"
  for file in tiny larger; do
    given=$recipe/settings/tiny.json
    if [ "$file" = larger ]; then
      given=$work/larger.json
      echo "on_a_card: (d) the larger file's oracle pair, not timed: $oracle_steps steps at its sizes, tolerance" \
        "$larger_oracle_tolerance (absolute, on the loss after them; same start, same batches, dropout 0)"
      settings_copy "$recipe/proof/larger-settings.json" "$work/larger-oracle.json" "$oracle_steps" \
        || cannot "the oracle's form of $recipe/proof/larger-settings.json could not be written"
      python3 -I -B "$recipe/proof/oracle.py" start "$row3" "$pins" "$data" "$work/larger-oracle.json" \
        "$work/larger-start" || cannot "the oracle's start at the larger file's sizes could not be written"
      oracle_said=$(python3 -I -B "$recipe/proof/oracle.py" steps "$row3" "$pins" "$data" "$work/larger-oracle.json" \
        "$work/larger-start") || cannot "the oracle's steps at the larger file's sizes could not run"
      echo "$oracle_said"
      rust_said=$("$program" "$pins" "$data" "$work/larger-oracle.json" "$work/larger-oracle-checkpoints" \
        "$work/larger-oracle-out" --kernels "$kept" --start "$work/larger-start" \
        --batches "$work/larger-start/batches.u32" --loss-after) \
        || cannot "the recipe's steps from the oracle's start at the larger file's sizes could not run"
      echo "$rust_said"
      larger_oracle=$(echo "$oracle_said" | sed -n "s/^oracle loss after $oracle_steps steps \([^,]*\),.*/\1/p")
      larger_rust=$(echo "$rust_said" | sed -n "s/^loss after $oracle_steps steps \(.*\)$/\1/p")
      [ -n "$larger_oracle" ] && [ -n "$larger_rust" ] || cannot "a loss after $oracle_steps steps was not printed"
      echo "oracle file=larger steps=$oracle_steps rust_loss=$larger_rust oracle_loss=$larger_oracle" \
        "tolerance=$larger_oracle_tolerance" >> "$lines"
      python3 -I -B "$judge" oracle "$lines" larger
      case $? in
        0) ;;
        1) echo "on_a_card: the larger file's oracle pair is FAILED, so no round of it is timed" >&2
           continue ;;
        *) cannot "the judge could not read the larger file's oracle pair" ;;
      esac
    fi
    for seed in "${seeds[@]}"; do
      for make in 1 2; do
        for turn in 1 2 3; do
          which=row-3
          [ "$turn" = 2 ] && which=rust-step
          folder=$work/time-$file-$seed-$make-$turn
          before=$(others_on_card)
          run_of --settings "$given" "$which" "$seed" "$folder" \
            || cannot "the run of $which on the $file file with seed $seed could not run to its end"
          after=$(others_on_card)
          run_line=$(python3 -I -B "$judge" run-line "$file" "$seed" "$make" "$turn" "$which" "$folder" "$before" \
            "$after") || cannot "the run of $which on the $file file with seed $seed left no report to read"
          echo "$run_line" >> "$lines"
          echo "$run_line"
        done
        [ "$make" = 1 ] || break
        python3 -I -B "$judge" again "$lines" "$file" "$seed"
        case $? in
          0) break ;;
          3) echo "on_a_card: the round of the $file file with seed $seed is made again, once: it was unknown, or" \
               "over $noise_bar per cent of noise" ;;
          *) cannot "the judge could not read the round of the $file file with seed $seed" ;;
        esac
      done
    done
  done
  python3 -I -B "$judge" verdict "$lines"
  case $? in
    0) ;;
    1) echo "on_a_card: the measurement of the time is FAILED (its verdict above)" >&2
       failed=1 ;;
    4) cannot "the card was not held alone: a round was unknown again when it was made again (its verdict above)" ;;
    *) cannot "the judge could not read the runs of part (d)" ;;
  esac
  echo "hand form: not measured: Design's part (5), a hand form beside this recipe in a triple of its own (Rust," \
    "hand, Rust), is not built in this row, so no hand form takes a shape here"
fi

if asked fence; then
  if [ -z "${RUST_STEP_FENCE:-}" ]; then
    echo "fence: not measured: no way into the training unit's fence was given (RUST_STEP_FENCE is not set)," \
      "and row 1's order path on a card was not proved when this was written. Nothing is claimed of the fence."
  else
    echo "on_a_card: (f) the fence's cost: the tiny run of seed 58, three times bare and three times inside" \
      "($RUST_STEP_FENCE), bar $fence_bar per cent of the timed span (stated before the run)"
    bare=() fenced=() why=
    for turn in 1 2 3; do
      run_of rust-step 58 "$work/fence-bare-$turn" || { why="a bare run failed"; break; }
      bare+=("$(number_of "$work/fence-bare-$turn/out/report.json" timer seconds)")
      # shellcheck disable=SC2086  # the fence is a command and its own arguments
      run_of rust-step 58 "$work/fence-inside-$turn" $RUST_STEP_FENCE \
        || { why="a run inside the fence failed"; break; }
      fenced+=("$(number_of "$work/fence-inside-$turn/out/report.json" timer seconds)")
    done
    if [ -n "$why" ]; then
      echo "fence: not measured: $why. Nothing is claimed of the fence."
    else
      median() { printf '%s\n' "$@" | sort -g | sed -n 2p; }
      awk -v b="$(median "${bare[@]}")" -v f="$(median "${fenced[@]}")" -v bar="$fence_bar" 'BEGIN {
        cost = (f - b) / b * 100
        printf "fence: bare %s s, inside %s s (medians of 3), cost %.2f per cent of the timed span, ", b, f, cost
        printf "bar %s per cent %s\n", bar, (cost <= bar + 0) ? "ok" : "FAILED"
        exit !(cost <= bar + 0)
      }' || { echo "on_a_card: the fence's cost is FAILED" >&2; failed=1; }
    fi
  fi
fi

if asked profile; then
  echo "on_a_card: (g) the profile: proof/larger-settings.json as part (d) times it, three spans of $profile_steps" \
    "steps with the card held alone; each kernel's launches a step and its share of the step's time by the card's" \
    "own clock (CUDA events); nothing of it is judged"
  [ -f "$recipe/proof/larger-settings.json" ] \
    || cannot "$recipe/proof/larger-settings.json is not here (run from the worktree root)"
  command -v nvidia-smi > /dev/null \
    || cannot "part profile asks nvidia-smi whether the card is held alone: it is not here"
  settings_copy "$recipe/proof/larger-settings.json" "$work/profile.json" \
    || cannot "$recipe/proof/larger-settings.json is no settings file with its note"
  before=$(others_on_card)
  "$program" profile "$pins" "$data" "$work/profile.json" "$kept" "$profile_steps" \
    || cannot "the profile could not run to its end"
  after=$(others_on_card)
  [ "$before" = 0 ] && [ "$after" = 0 ] \
    || cannot "the card was not held alone for the profile, so its lines above are no measure: the card's tool" \
      "listed $before compute processes before it and $after after it, and none is the script's own"
fi

[ "$failed" = 0 ] || { echo "on_a_card: FAILED" >&2; exit 1; }
echo "on_a_card: every part asked for (${parts[*]}) ran; all that was judged held"
exit 0
