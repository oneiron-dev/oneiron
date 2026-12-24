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
#                              `fence`, when a way into the fence is given (nothing when not), is 15 runs of this
#                              recipe alone: one start inside the fence, then seven turns of a run bare and a run
#                              inside, each 25,000 steps of proof/larger-settings.json, about 36 s: book 15 minutes.
#   profile                    The card HELD ALONE: it measures times. One run of this recipe's program and none of
#                              row 3's: three spans of 200 steps of proof/larger-settings.json, seconds in all, in
#                              the 0.5 GiB of the first line. It runs ONLY WHEN IT IS NAMED.
#   candidate [NAME...]        The card HELD ALONE: it measures times. NO CANDIDATE STANDS NOW (`candidates_all`
#                              below is empty): the part says so and runs nothing. With candidates in the list,
#                              for each remade form of a kernel named (all, when none is named), in order: its
#                              parities, an oracle pair, two runs of the tiny file and a TRIPLE of three runs of
#                              6,000 steps of proof/larger-settings.json (8.7 s each for the step as card run 63s
#                              left it, less as forms are kept): about 50 s a candidate (63e: nine in 428 s),
#                              with the oracle's own steps before them and one profile after them. Row 3's
#                              library is needed for the oracle and the evaluation, as in `time`; 2.5 GiB of the
#                              card's memory. It runs ONLY WHEN IT IS NAMED, and it runs BEFORE `time` when both
#                              are named: `time` then times the step with the forms kept here in place, and says
#                              so.
#   candidate [NAME...] time   ONE call for both, the card held alone throughout: the candidates, then `time`.
#                              With the larger file's runs at 100,000 steps (card run 63s of 25 Dec: row 3 187 to
#                              289 s a run, this recipe 145 s) a round of it is about 10 minutes with its three
#                              evaluations, and a round made again is as much more. Card run 63s, two candidates
#                              and then `time` with five of its six rounds made again, took 3,726 s: book 70
#                              minutes.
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
#   (f) `run side=<warm|bare|inside> turn=<n> ...` as each run of the fence ends (its timed span and its module
#       loads, apart); then from proof/judge_fence.py one line, `(f) fence: MET: ...`, `(f) fence: OVER THE BAR: ...`
#       or `(f) fence: NOT TOLD APART: ...` with the numbers, or `(f) fence: not measured: <why>`.
#   (g) profile <kernel> launches a step <n> share of the step's time <p> % (<ms> ms a step, <us> us a launch)
#       One line for each kernel the step launches on proof/larger-settings.json, the largest share first, by the
#       card's own clock; then `profile step: ...` and `profile step with no mark: ...`, the step's time by that
#       clock and by the host's. NOTHING OF IT IS JUDGED: it says where a step's time goes.
#   (h) for each candidate named: `parity ...` lines of its kernel as in (a); then
#       candidate <name> oracle larger whole_step steps <N> rust_loss <x> oracle_loss <y> abs_diff <d> tolerance <t> ok|FAILED
#       candidate <name> tiny held_out_loss <x> goal <g> ok|FAILED
#       candidate <name> repeat: ... ok|FAILED
#       candidate <name> bits: ... ok|FAILED (after its triple's runs; of a form that states its kernel's bits)
#       `tried name=<name> turn=<1|2|3> ...` as each run of its triple ends, and from proof/judge_time.py
#       candidate <name>: parent <s> s, candidate <s> s, parent again <s> s, <n> steps each, ratio <r> noise <n> %:
#           kept: a gain of <g> %, larger than the noise | put back: ... | FAILED: ... | unknown (...): ...
#       Then `candidates kept: <names>`, and with any kept the profile's lines of (g) with them in place.
#       With no candidate in the list, one line says so and nothing is run.
#       Part (h) runs before part (d) where both are named, and part (d)'s first line then names the forms it
#       times the step with.
#   The program itself prints `launches a step <n>` and, for each kept module, `load <kernel> ptx <ms> ms`: every
#   module is loaded before the timed span.
#
# Exit 0: every part asked for ran and everything judged held. 1: something judged FAILED (of `fence`, its cost OVER
# THE BAR). 2: a part could not run to its end (no card, no driver, no build, no PyTorch; of `time`, `profile` and
# `fence`, a card that was not held alone; of `fence` with a way in given, a run that failed or whose time could not
# be read, or a cost NOT TOLD APART from the noise: nothing is claimed of it).
set -uo pipefail

# ---------------------------------------------------------------------------------------------------------------
# EVERY NUMBER THIS SCRIPT JUDGES BY, stated here with its reason BEFORE any run. None is tuned after a run: a
# result outside one is a finding about the kernel or the step, not about the number.
# ---------------------------------------------------------------------------------------------------------------
#
# (a) THE TOLERANCES OF THE PARITIES: absolute, on each element a kernel stores. All in fp32.
# The planted inputs lie in [-0.25, 0.25] (the optimizer's second moment in [0.01, 0.25]), so a product of two is at
# most 1/16. u = 2^-24 = 6e-8 is one rounding to nearest, relative. The card's kernels FUSE a product into the sum
# it is added to (fma), where a reference rounds the product first. For a sum of n products whose sizes sum to S,
# the reference is within n * u * S of the exact sum and the card within (n - 1) * u * S, in ANY order of its
# additions (n - 1 roundings, each of a partial sum no larger than S): the two are within 2 * n * u * S of each
# other. Every line below is that worst case at the largest planted shape (`tiny`: 1024 rows, width 64, vocabulary
# 256, 64 places, 2 heads of 32).
# THE ORDER. Most kernels add in the order of the index, as their references do. SIX ADD BY LANES (their second
# forms, kept by their triples in card run 63e of 25 Dec): linear_backward_weight, linear_backward_bias,
# layer_norm_backward_parameters, layer_norm_forward, layer_norm_backward_input and, for the sum of a line's
# exponents alone, attention_forward_weights. Each lane of a warp adds its share in the order of the index, then
# the 32 lanes' sums are added pairwise, the same way at every launch. Where a line below was reckoned for the same
# bits by the same order, it is reckoned again for that order, and says so.
#
#   take_windows                 0 differing words: it copies tokens.
#   embed_forward, add, multiply, dropout_forward, embed_backward_tokens, embed_backward_places
#                                1e-6. Each is one operation an element, or additions alone in the reference's
#                                order (no product to fuse), all rounded to nearest on both sides: the same bits
#                                are expected. 1e-6 is one unit in the last place of the largest partial sum (below
#                                16), and far below what they tell apart: a mask on the wrong element differs by
#                                1 / keep (over 1), a row added to the wrong entry by a planted value (about 0.1).
#   linear_backward_bias         3.2e-2 (1e-6 while it added in the reference's order, for the same bits, which no
#                                longer holds: it adds by lanes). A sum of n = 1024 values of 0.25 at most, S =
#                                256: 2 * 1024 * u * 256 = 3.1e-2 at worst. The sums spread by about 4.6 (1024
#                                planted values); one that lacks a lane's rows or holds a wrong column is about 1
#                                away or more, and an output left alone is NaN. Stated before card run 63e, which
#                                measured 1.240e-5 at most; accepted by the lead on 25 Dec.
#   linear_forward               5e-4: n = 256 inputs, S = 256 / 16 = 16: 2 * 256 * u * 16 = 4.9e-4.
#   linear_backward_input        5e-4: n = 256 outputs, the same sum.
#   linear_backward_weight       8e-3: n = 1024 rows, S = 64: 2 * 1024 * u * 64 = 7.9e-3, by lanes as in the
#                                order of the rows. The values are sums of 1024 products and spread by about 0.7,
#                                so a wrong index is about 1 away.
#   layer_norm_backward_parameters  8e-3: the gain's gradient is the same sum over 1024 rows, 2 * 1024 * u * 64 =
#                                7.9e-3, which does not change with the order. THE LEAD'S RULING of 25 Dec: 3.2e-2
#                                was stated for this kernel's way before card run 63e (its bias's gradient is a sum
#                                of 1024 values of 0.25 at most, which linear_backward_bias's line reckons at
#                                3.1e-2 at worst by lanes) and was NOT accepted: the kernel is held to 8e-3. Card
#                                run 63e measured 1.311e-6 and 9.537e-6 on its two outputs.
#   layer_norm_forward           2e-4. By lanes the row's sum is no longer the reference's bits: it is a sum of 64
#                                values of 0.25 at most (S = 16) over 64, and the two sides agree to 2 * 64 * u *
#                                16 / 64 = 1.9e-6. The sum of the 64 squares is a sum of terms of one sign, so both
#                                sides are within 64 * u of it RELATIVELY, 7.7e-6 between them, and it moves by 64
#                                times the square of 1.9e-6 with the mean, which is nothing; the root and the
#                                reciprocal are rounded to nearest (sqrt.rn, rcp.rn), so `spread` agrees to 4e-6 of
#                                itself. A planted row's variance is near 0.02 and far above 1e-3, so `spread` is
#                                under 32: 1.3e-4. `normed` is at most sqrt(64) = 8 in size, 3.2e-5, and moves by
#                                the mean's 1.9e-6 times `spread`, 6.1e-5 more: 9.3e-5. `out` is `normed` times a
#                                gain of at most 0.25. 2e-4 is the next round number; LayerNorm without its epsilon
#                                is 1.7e-3 away in `spread`.
#   layer_norm_backward_input    1e-6: the two means are sums of 64 products (S = 4 and S = 1) divided by 64,
#                                bounded in any order: within 5e-7 and 1.2e-7; what is stored is that times a
#                                planted `spread` of at most 0.25: under 2e-7. Without its mean terms it is about
#                                1e-3 away.
#   attention_forward_weights    5e-5. A score is a sum of 32 products (S = 2) times 1/sqrt(32): within 1.4e-6. Its
#                                exponent below the line's largest is ex2.approx on the card, taken as within 2
#                                units in the last place (2.4e-7), of an argument that moved by at most 2.8e-6;
#                                the sum of at most 64 exponents adds 64 * u on each side, whatever its order (it
#                                is added by lanes). A weight is at most 1 and agrees to 1e-5 of itself. A line
#                                that saw one place too many is 1 / (64 * 65) = 2.4e-4 away at least.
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
  embed_backward_tokens:backward=1e-6 embed_backward_places:backward=1e-6 linear_backward_bias:backward=3.2e-2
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
#   products add in an order of its own; this recipe's kernels add in the order of the index or by lanes (see (a))
#   with fused products, and take their exponents, logarithms and the error function from ex2.approx, lg2.approx
#   and a formula. A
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
#   NO HAND FORM is measured in this part: Design's part (5), a hand form in a triple of its own (Rust, hand,
#   Rust), was a candidate of part (h) (`linear_forward` by hand in PTX, card run 63e of 25 Dec: ratio 1.002, put
#   back), and the script says so.
#   THE STEP THAT IS TIMED is this recipe's as it stands. Where part (h), the candidates, ran before this part in
#   the same call, it is the step with the forms part (h) KEPT in their kernels' places (the program's --remade):
#   the step as it stands once they are put in place, the oracle pair and every run of this recipe alike. The
#   part's first line names them, and each run's report does (`remade`). Nothing else of the part changes: the
#   files, the seeds, the rounds, the goal and the verdict are as above.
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

# (f) THE FENCE: its cost, at most 1 per cent of the timed span, told apart from the noise. It is measured only when
# the caller gives a way into the training unit's fence on the card: RUST_STEP_FENCE, a command that runs its
# arguments inside the fence (the worktree readable and the run's folders, under TMPDIR, readable and writable in
# it), read as a shell reads its words: quotes keep a word whole, nothing is expanded. Without it nothing is
# measured and nothing is claimed.
#
#   WHY SO: the part's first form timed the tiny run of seed 58 three times bare and three times inside (the house's
#   RTX 4090 held alone, 25 Dec 04:19): a cost of 3.40 per cent, but the bare runs alone spread 4.67 per cent, and
#   three turns of a 0.42 s span cannot tell 1 per cent from the noise. Its cost went with the kernels' compile
#   before the span, too: the unit kept no CUDA cache then (module loads 274 to 295 ms inside, 0.9 to 4.3 ms bare),
#   and with a kept cache the fence cost 0.04 per cent. A card unit now keeps its compiled kernels in its order's
#   own scratch: one compile an order.
#   THE SPAN: proof/larger-settings.json as part (d) hands it over (its note dropped, its dropout kept, seed 58),
#   cut to 25,000 steps by the program's --steps: about 36 s a run at the 1.45 ms a step of card run 63s (100,000
#   steps in 144.9 to 145.3 s), over the 30 s a span must last on each side. On that file two runs of one program
#   differed by 0.04 to 0.28 per cent (the triples of card runs 63e and 63s), and its span is the step's own work,
#   two checkpoints in it, where the tiny file writes one every 40 steps.
#   THE TURNS: SEVEN, each a run bare and then a run inside (bare, inside, bare, ...), so that what drifts over the
#   part, the card's warmth or the host's load, falls on both sides alike; the card held alone, as part (d) holds
#   it. Seven a side is the least asked of this part; at the file's noise they tell 1 per cent apart.
#   THE CACHE WARMED FIRST: before the turns, ONE start inside the fence (one step, not timed) compiles the kernels
#   into the order's own cache, so no timed run inside compiles. Each run's module loads are printed beside its
#   span and are not in it: the compile's cost and the fence's cost are told apart.
#   THE OUTCOME is proof/judge_fence.py's, one line: the cost is the median inside over the median bare, less 1;
#   the noise is the bare runs' own spread, their largest less their smallest, over their median. MET when both are
#   within the bar; OVER THE BAR when the cost is over it and the noise within it; NOT TOLD APART when the noise is
#   over it (nothing is claimed either way). A run that failed, a time that cannot be read, a card not held alone,
#   fewer turns or a shorter span than stated here: `not measured`, and nothing is claimed.
#   THE WAY IN this is for: a card unit as hosts/job-unit/src/linux.rs makes one (`held_service_with` for a unit
#   that names a card), so RUST_STEP_FENCE carries its properties: `CardSocketView`'s (`TemporaryFileSystem=`
#   /run:ro, /var/run:ro and /dev/shm:mode=1777,nosuid,nodev; `InaccessiblePaths=-/dev/log -/var/spool`); those of
#   `walls_with_sockets` with `RestrictAddressFamilies=AF_UNIX`, the job host's own journal, mirror and recorder
#   aside (`MemoryMax=`, `TasksMax=` and `LimitFSIZE=` the order's bounds; the order's scratch, here TMPDIR, as
#   `BindPaths=`; the worktree, its entry and inputs, as `BindReadOnlyPaths=`); `device_walls`'
#   (`DevicePolicy=closed`, `DeviceAllow=<node> rw` for the card's node, /dev/nvidiactl and /dev/nvidia-uvm); and,
#   as `KernelCache` has it, `Environment=CUDA_CACHE_PATH=<scratch>/cuda-cache`, a folder the host made before the
#   run (mode 0700, of the unit's account). The unit runs as the account that runs this script: the runs inside
#   write in its run folders.
fence_bar=1
fence_turns=7
fence_steps=25000
fence_least_seconds=30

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

# (h) THE CANDIDATES: remade forms of the kernels that carry the step's time by the profile (Design's sheet of 25
# Dec 00:58, points 3b to 3d and 4). A candidate is one form: the same entry and parameters as the kernel whose
# place it takes, kept beside the kernels (components/cuda-kernels/built/<name>.candidate.sm_89.ptx) and launched
# only where a run names it (the program's --remade). Its source says what it does
# (components/cuda-kernels/src/bin/<name>.rs). This part runs only when it is named.
#
#   THE RULE (the house's triple): a candidate is KEPT only on a gain larger than the noise, by its parent, the
#   candidate, its parent again, back to back, the card held alone; under the noise it is PUT BACK. The parent of
#   the first candidate is the step as it stands; a candidate that is kept is in place in the parent of the next
#   (of two kept forms of one kernel the later one stands), so each is judged beside the step it would join.
#   WHAT WAS JUDGED (25 Dec, the house's RTX 4090 held alone). CARD RUN 63e, nine candidates: seven were KEPT and
#   are the step's own kernels (the gain of each over its parent, of the step's time):
#     linear_backward_weight by lanes 8.94 %, attention_forward_weights by lanes 12.84 %,
#     layer_norm_backward_parameters by lanes 8.38 %, linear_backward_bias by lanes 4.39 %, linear_backward_input
#     with its bounds checked once 2.92 %, layer_norm_forward by lanes 7.69 %, layer_norm_backward_input by lanes
#     6.55 %: the triple's 6,000 steps went from 18.215 s to 10.627 s.
#   Two were PUT BACK and left the tree: linear_forward with its bounds checked once (ratio 1.001) and
#   linear_forward by hand in PTX (1.002).
#   CARD RUN 63s, two candidates of another kind: they change what a warp reads of the card's memory for a
#   product, and not the instructions of a sum.
#     forward_product_by_rows, for linear_forward (a thread takes one output for eight rows): parent 10.641 s,
#     candidate 8.714 s, parent again 10.637 s, ratio 0.819, noise 0.04 %: KEPT, a gain of 18.10 %. It left its
#     parent's weights, byte for byte, and is linear_forward's own form now.
#     weight_gradient_by_shared_tiles, for linear_backward_weight (a block takes a tile of the weight from copies
#     of 64 rows at a time in its shared memory): parent 8.716 s, candidate 9.608 s, parent again 8.703 s, ratio
#     1.103, noise 0.15 %: PUT BACK (it took 10.31 % more). It left the tree.
#   THE CANDIDATES NOW: NONE. `candidates_all` below is empty, and the part, when it is named, says so and runs
#   nothing. Part (d) of card run 63s, with the eight kept forms in place, gave a median ratio of 0.705 beside row
#   3 on the larger file; Design's goal was at most 1.00, and the climb ended there. A next candidate joins by its
#   name in `candidates_all` (the kernel that carries most of the step's time first, by the profile), its case in
#   `Remade` (rust/src/kernels.rs), its source and its kept module; everything below is then asked of it.
#   THE TRIPLE'S RUN: proof/larger-settings.json as part (d) hands it over (its note dropped, its dropout kept, seed
#   58), cut to 6,000 steps by the program's --steps: 8.7 s for the step as it stands (card run 63s). Why so few:
#   the house's cards are shared, and a triple here is the same program three times, with no library to start and
#   nothing else on the card; what a candidate must show is a gain larger than what two runs of its parent differ
#   by, which the triple measures itself (0.06 to 0.28 per cent in the nine triples of 63e, 0.04 and 0.15 in the
#   two of 63s). A run's time is its loop's own timer (report.json, `timer.seconds`): every module is loaded before
#   it on both sides. The arithmetic is proof/judge_time.py's (`candidate`), and its --self-test holds it to
#   stand-in triples.
#   THE LOSS AND THE BYTES HOLD, asked of each candidate BEFORE its triple, with the candidate in place on the forms
#   kept before it; one that fails any is FAILED, is not timed and is put back:
#   - its parities, as in (a): the form against the CPU reference of its kernel, launched as the step launches it,
#     on the `tiny` and the `odd` sizes, at the tolerance stated below;
#   - the oracle pair at the larger file's sizes, as in (d): 30 steps from one start on the same batches, dropout
#     0, within the landed tolerance (5e-3) of row 3's stack, whose own 30 steps are taken once for all candidates;
#   - the tiny file: its run of seed 58 ends at or under the goal by row 3's evaluate.py;
#   - a run repeats bit for bit: a second run of the tiny file leaves the same weights, byte for byte. And in the
#     triple the parent's two runs must leave the same bytes, or the triple is FAILED.
#   THE BYTES OF EACH. A form that adds each sum in the order of the kernel in its place, with fused products as
#   that kernel has them, must store that kernel's bits. So its turn of the triple must leave its parent's weights,
#   byte for byte (`candidate <name> bits: ... ok|FAILED`, and the `bytes` of its three `tried` lines are one);
#   with other bytes it is FAILED and put back, whatever its time. This is asked of the forms listed in
#   `candidates_of_the_same_bits` below (in card run 63s: forward_product_by_rows, which held it). A form that adds
#   in another order than the kernel in its place is AN ORDER-CLASS CHANGE against its parent (in card run 63s:
#   weight_gradient_by_shared_tiles, in the order of the rows where its kernel adds by lanes). A run with it does
#   not leave the bytes of a run without it; bit for bit holds between two runs of the SAME forms, which is what is
#   asked above.
#
#   THE TOLERANCES OF THE CANDIDATES' PARITIES are (a)'s, each for the kernel whose place the form takes: 2 * n *
#   u * S bounds a sum of n fused products in any order.
candidate_steps=6000
candidates_all=()
candidates_of_the_same_bits=()

# ---------------------------------------------------------------------------------------------------------------
recipe=packs/pack-model-training/skills/train-language-model-by-a-rust-step
row3=packs/pack-model-training/skills/train-language-model
kept=components/cuda-kernels/built
pins=$row3/data/training.pins.json
data=$row3/data/training
cannot() { echo "on_a_card: $*" >&2; exit 2; }

usage="usage: $recipe/proof/on_a_card.sh [parity] [oracle] [evaluation] [candidate [NAME...]] [time] [fence] [profile]"
parts=() candidates=()
for word in "$@"; do
  case $word in
    parity | oracle | evaluation | time | fence | profile | candidate) parts+=("$word") ;;
    *) # The names after `candidate` are its candidates.
       [ ${#parts[@]} -gt 0 ] && [ "${parts[${#parts[@]} - 1]}" = candidate ] || cannot "$usage"
       [ ${#candidates_all[@]} -gt 0 ] || cannot "$word is no candidate: none stands now"
       case " ${candidates_all[*]} " in
         *" $word "*) candidates+=("$word") ;;
         *) cannot "$word is no candidate: they are ${candidates_all[*]}" ;;
       esac ;;
  esac
done
[ ${#parts[@]} -gt 0 ] || parts=(parity oracle evaluation time fence)
[ ${#candidates[@]} -gt 0 ] || candidates=(${candidates_all[@]+"${candidates_all[@]}"})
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
# FOLDER/evaluation.json (row 3's evaluation of it). This recipe's program takes `forms_in_place` too: nothing, but
# in part (d) after part (h) kept a form (--remade and the forms kept).
forms_in_place=()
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
      ${forms_in_place[@]+"${forms_in_place[@]}"} || return 2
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

# One run of this recipe's program with remade forms in place, and nothing of row 3's: stack_run FOLDER SETTINGS
# STACK [more arguments of the program]. STACK names the forms, commas between, or is `none` (the step's own
# kernels alone). It leaves FOLDER/out and what the program printed in FOLDER/said.
stack_run() {
  local folder=$1 settings=$2 stack=$3
  shift 3
  local remade=()
  [ "$stack" = none ] || remade=(--remade "$stack")
  mkdir -p "$folder" || return 2
  "$program" "$pins" "$data" "$settings" "$folder/checkpoints" "$folder/out" --kernels "$kept" \
    ${remade[@]+"${remade[@]}"} "$@" > "$folder/said" || { cat "$folder/said"; return 2; }
}

# The forms part (h) kept, commas between, or `none`: part (d) after it times the step with them in place.
stack=none
if asked candidate && [ ${#candidates[@]} -eq 0 ]; then
  echo "on_a_card: (h) the candidates: none stands now, so nothing is tried: the step's kernels are the forms that" \
    "the triples of card runs 63e and 63s kept"
elif asked candidate; then
  echo "on_a_card: (h) the candidates (${candidates[*]}): each remade form in its kernel's place, held to its" \
    "parities, the oracle pair, the tiny goal and a run that repeats bit for bit, then timed in a triple of" \
    "$candidate_steps steps of proof/larger-settings.json (its parent, the candidate, its parent again) with the" \
    "card held alone; kept only on a gain larger than the noise"
  judge=$recipe/proof/judge_time.py
  for needed in "$judge" "$recipe/proof/larger-settings.json"; do
    [ -f "$needed" ] || cannot "$needed is not here (run from the worktree root)"
  done
  command -v nvidia-smi > /dev/null \
    || cannot "part candidate asks nvidia-smi whether the card is held alone: it is not here"
  settings_copy "$recipe/proof/larger-settings.json" "$work/tried.json" \
    || cannot "$recipe/proof/larger-settings.json is no settings file with its note"
  settings_copy "$recipe/proof/larger-settings.json" "$work/tried-oracle.json" "$oracle_steps" \
    || cannot "the oracle's form of $recipe/proof/larger-settings.json could not be written"
  # Row 3's side of the oracle pair, once: the candidates start from its start and read its batches.
  python3 -I -B "$recipe/proof/oracle.py" start "$row3" "$pins" "$data" "$work/tried-oracle.json" \
    "$work/tried-start" || cannot "the oracle's start at the larger file's sizes could not be written"
  oracle_said=$(python3 -I -B "$recipe/proof/oracle.py" steps "$row3" "$pins" "$data" "$work/tried-oracle.json" \
    "$work/tried-start") || cannot "the oracle's steps at the larger file's sizes could not run"
  echo "$oracle_said"
  oracle_loss=$(echo "$oracle_said" | sed -n "s/^oracle loss after $oracle_steps steps \([^,]*\),.*/\1/p")
  [[ $oracle_loss =~ ^[0-9]+(\.[0-9]+)?$ ]] || cannot "the oracle printed no loss after $oracle_steps steps"
  tried=$work/tried.lines
  : > "$tried"
  unknown=0
  for name in "${candidates[@]}"; do
    with=$name
    [ "$stack" = none ] || with=$stack,$name
    held=1
    # Its parities: the form alone, against the reference of its kernel.
    "$program" parity "$kept" --remade "$name" "${parity_tolerances[@]}"
    case $? in
      0) ;;
      1) echo "candidate $name parity: FAILED" && held=0 ;;
      *) echo "candidate $name parity: FAILED: the parities could not run to their end" && held=0 ;;
    esac
    # The oracle pair at the larger file's sizes.
    if [ "$held" = 1 ]; then
      rust_loss=
      stack_run "$work/tried-$name-oracle" "$work/tried-oracle.json" "$with" --start "$work/tried-start" \
        --batches "$work/tried-start/batches.u32" --loss-after \
        && rust_loss=$(sed -n "s/^loss after $oracle_steps steps \(.*\)$/\1/p" "$work/tried-$name-oracle/said")
      if [[ $rust_loss =~ ^[0-9]+(\.[0-9]+)?$ ]]; then
        awk -v c="$name" -v r="$rust_loss" -v o="$oracle_loss" -v t="$larger_oracle_tolerance" \
          -v n="$oracle_steps" 'BEGIN {
            d = r - o; if (d < 0) d = -d
            within = (d <= t + 0)
            printf "candidate %s oracle larger whole_step steps %d rust_loss %s oracle_loss %s abs_diff %.3e ", c, n, r, o, d
            printf "tolerance %s %s\n", t, within ? "ok" : "FAILED"
            exit !within
          }' || held=0
      else
        # No run, or a loss that is no number (a NaN, an infinity): outside every tolerance.
        echo "candidate $name oracle larger whole_step steps $oracle_steps rust_loss ${rust_loss:-none}" \
          "oracle_loss $oracle_loss abs_diff NaN tolerance $larger_oracle_tolerance FAILED"
        held=0
      fi
    fi
    # The tiny file's goal, and a run that repeats bit for bit.
    if [ "$held" = 1 ]; then
      if stack_run "$work/tried-$name-tiny-1" "$recipe/settings/tiny.json" "$with" \
        && stack_run "$work/tried-$name-tiny-2" "$recipe/settings/tiny.json" "$with" \
        && python3 -I -B "$row3/scripts/evaluate.py" "$work/tried-$name-tiny-1/out" "$row3/data/held-out.pins.json" \
          "$row3/data/held-out" "$work/tried-$name-tiny-1/evaluation.json" > /dev/null \
        && tiny_loss=$(number_of "$work/tried-$name-tiny-1/evaluation.json" held_out_loss); then
        if awk -v a="$tiny_loss" -v g="$goal_loss" 'BEGIN { exit !(a + 0 <= g + 0) }'; then
          echo "candidate $name tiny held_out_loss $tiny_loss goal $goal_loss ok"
        else
          echo "candidate $name tiny held_out_loss $tiny_loss goal $goal_loss FAILED"
          held=0
        fi
        if cmp -s "$work/tried-$name-tiny-1/out/model.safetensors" "$work/tried-$name-tiny-2/out/model.safetensors"; then
          echo "candidate $name repeat: two runs of the tiny file left the same weights, byte for byte ok"
        else
          echo "candidate $name repeat: two runs of the tiny file left other weights FAILED"
          held=0
        fi
      else
        echo "candidate $name tiny: FAILED: a run of the tiny file or its evaluation could not run to its end"
        held=0
      fi
    fi
    if [ "$held" = 0 ]; then
      echo "candidate $name: FAILED before its triple (above): not timed, put back"
      failed=1
      continue
    fi
    # Its triple: its parent, the candidate in place, its parent again.
    for turn in 1 2 3; do
      in_place=$stack
      [ "$turn" = 2 ] && in_place=$with
      before=$(others_on_card)
      stack_run "$work/tried-$name-$turn" "$work/tried.json" "$in_place" --steps "$candidate_steps" \
        || cannot "turn $turn of the triple of $name could not run to its end"
      after=$(others_on_card)
      tried_line=$(python3 -I -B "$judge" tried-line "$name" "$turn" "$in_place" "$work/tried-$name-$turn" \
        "$before" "$after") || cannot "turn $turn of the triple of $name left no report to read"
      echo "$tried_line" >> "$tried"
      echo "$tried_line"
      rm -rf -- "$work/tried-$name-$turn/checkpoints"
    done
    # A form that states its kernel's bits: its turn of the triple left its parent's weights.
    same=1
    case " ${candidates_of_the_same_bits[*]} " in
      *" $name "*)
        if cmp -s "$work/tried-$name-1/out/model.safetensors" "$work/tried-$name-2/out/model.safetensors"; then
          echo "candidate $name bits: its turn of the triple left its parent's weights, byte for byte ok"
        else
          echo "candidate $name bits: its turn of the triple left other weights than its parent's FAILED"
          same=0
          failed=1
        fi ;;
    esac
    python3 -I -B "$judge" candidate "$tried" "$name"
    case $? in
      0) if [ "$same" = 1 ]; then stack=$with; else
           echo "candidate $name: FAILED: it does not store its kernel's bits (above): put back"
         fi ;;
      3) ;;
      1) failed=1 ;;
      4) unknown=1 ;;
      *) cannot "the judge could not read the triple of $name" ;;
    esac
  done
  echo "candidates kept: $stack (in the order they were kept; of two forms of one kernel the later one stands)"
  if [ "$stack" != none ]; then
    echo "on_a_card: (h) the profile with the kept forms in place, as (g) takes it; nothing of it is judged"
    before=$(others_on_card)
    "$program" profile "$pins" "$data" "$work/tried.json" "$kept" "$profile_steps" "$stack" \
      || cannot "the profile with the kept forms could not run to its end"
    after=$(others_on_card)
    [ "$before" = 0 ] && [ "$after" = 0 ] || unknown=1
  fi
  [ "$unknown" = 0 ] \
    || cannot "the card was not held alone for a candidate's triple or for the profile (above): what was unknown" \
      "is no measure"
fi

if asked time; then
  echo "on_a_card: (d) the time: settings/tiny.json and proof/larger-settings.json, seeds ${seeds[*]}, each round" \
    "row 3, this recipe, row 3 again with the card held alone; judged by proof/judge_time.py, no bar on the gap"
  if [ "$stack" = none ]; then
    echo "on_a_card: (d) times this recipe's step as it stands: its own kernels, no remade form in place"
  else
    forms_in_place=(--remade "$stack")
    echo "on_a_card: (d) times this recipe's step WITH THE FORMS PART (h) KEPT ABOVE IN PLACE ($stack): the step as" \
      "it stands once they are put in their kernels' places; its oracle pair and every run of it take them"
  fi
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
        "$work/larger-oracle-out" --kernels "$kept" ${forms_in_place[@]+"${forms_in_place[@]}"} \
        --start "$work/larger-start" --batches "$work/larger-start/batches.u32" --loss-after) \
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
  echo "hand form: not measured in this part: Design's part (5), a hand form in a triple of its own (Rust, hand," \
    "Rust), was a candidate of part (h) in card run 63e of 25 Dec (linear_forward by hand in PTX: ratio 1.002, put" \
    "back)"
  forms_in_place=()
fi

# One run of part (f), the fence: fence_run SIDE TURN [the fence's words]. This recipe's program alone, nothing of
# row 3's, on the fence's settings for $fence_steps steps (`warm`, the start that warms the order's kernel cache:
# one step), the card's tool asked before and after it. What the program printed stays in its folder's `said`; its
# line, from proof/judge_fence.py, goes to the part's lines and out. It fails when the run failed.
fence_run() {
  local side=$1 turn=$2 steps=$fence_steps status=0 before after line
  local folder=$work/fence-$side-$turn
  shift 2
  [ "$side" != warm ] || steps=1
  mkdir -p "$folder" || cannot "no folder for the fence's run $side $turn"
  before=$(others_on_card)
  "$@" "$program" "$pins" "$data" "$work/fence.json" "$folder/checkpoints" "$folder/out" --kernels "$kept" \
    --steps "$steps" > "$folder/said" 2>&1 || status=$?
  after=$(others_on_card)
  line=$(python3 -I -B "$judge" run-line "$side" "$turn" "$folder" "$status" "$before" "$after") \
    || cannot "the judge could not write the line of the fence's run $side $turn"
  echo "$line" >> "$fence_lines"
  echo "$line"
  rm -rf -- "$folder/checkpoints"
  [ "$status" = 0 ] || { tail -n 5 "$folder/said" >&2; return 1; }
}

if asked fence; then
  if [ -z "${RUST_STEP_FENCE:-}" ]; then
    echo "(f) fence: not measured: no way into the training unit's fence was given (RUST_STEP_FENCE is not set)," \
      "and row 1's order path on a card was not proved when this was written. Nothing is claimed of the fence."
  else
    judge=$recipe/proof/judge_fence.py
    for needed in "$judge" "$recipe/proof/larger-settings.json"; do
      [ -f "$needed" ] || cannot "$needed is not here (run from the worktree root)"
    done
    command -v nvidia-smi > /dev/null \
      || cannot "part fence asks nvidia-smi whether the card is held alone: it is not here"
    # The fence's words as a shell reads them, nothing expanded: a property of the unit may hold a space.
    python3 -I -c 'import shlex, sys
sys.stdout.write("".join(word + "\0" for word in shlex.split(sys.argv[1])))' "$RUST_STEP_FENCE" > "$work/fence.words" \
      || cannot "RUST_STEP_FENCE does not read as words (a quote left open?)"
    mapfile -d '' -t fence < "$work/fence.words"
    [ ${#fence[@]} -gt 0 ] || cannot "RUST_STEP_FENCE holds no word"
    echo "on_a_card: (f) the fence's cost: one start inside the fence ($RUST_STEP_FENCE) to warm the order's kernel" \
      "cache, then $fence_turns turns of a run bare and a run inside, each $fence_steps steps of" \
      "proof/larger-settings.json, with the card held alone; bar $fence_bar per cent of the timed span, a span of" \
      "$fence_least_seconds s or more (stated before the run); judged by proof/judge_fence.py"
    settings_copy "$recipe/proof/larger-settings.json" "$work/fence.json" \
      || cannot "$recipe/proof/larger-settings.json is no settings file with its note"
    fence_lines=$work/fence.lines
    echo "rules bar_percent=$fence_bar turns=$fence_turns least_seconds=$fence_least_seconds" > "$fence_lines"
    if fence_run warm 0 "${fence[@]}"; then
      for ((turn = 1; turn <= fence_turns; turn++)); do
        fence_run bare "$turn" && fence_run inside "$turn" "${fence[@]}" || break
      done
    fi
    python3 -I -B "$judge" verdict "$fence_lines"
    case $? in
      0) ;;
      1) echo "on_a_card: the fence's cost is OVER THE BAR (its line above)" >&2
         failed=1 ;;
      3) cannot "the fence's cost is not told apart from the noise (its line above): nothing is claimed of it" ;;
      4) cannot "the fence was not measured (its line above): nothing is claimed of it" ;;
      *) echo "(f) fence: not measured: the judge could not read the part's runs. Nothing is claimed of the fence."
         cannot "the judge could not read the runs of part (f)" ;;
    esac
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
