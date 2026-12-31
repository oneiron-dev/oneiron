---
name: train-language-model-by-a-rust-step
description: Trains the small transformer language model of the recipe train-language-model from nothing by a Rust program that owns the whole training step on a card (forward, backward, optimizer) as a list of small kernels loaded built, with no Python inside the timed span. That recipe's evaluate.py judges the result unchanged. Run it as it is, or fork it for a step of your own.
---
# Train a language model by a Rust step on a card

`rust/` is a Rust program, `rust-step`, that trains the model of the recipe `train-language-model` (row 3's recipe,
the folder beside this one): the same transformer, the same settings files, the same data by the same pins, and a
result in the same form. What differs is who takes the step. There PyTorch does; here the program does, on a card:
the forward pass, the backward pass and the optimizer are a list of small kernels that the program launches one
after the other. No Python and no tensor library runs between the first step and the last.

From the worktree root, on a machine with a card and its driver:

```sh
recipe=packs/pack-model-training/skills/train-language-model-by-a-rust-step
row3=packs/pack-model-training/skills/train-language-model
export CARGO_TARGET_DIR=$PWD/$recipe/rust/target
cargo build --locked --offline --release --manifest-path $recipe/rust/Cargo.toml
$CARGO_TARGET_DIR/release/rust-step $row3/data/training.pins.json $row3/data/training $recipe/settings/tiny.json run/checkpoints run/out
python3 -I -B $row3/scripts/evaluate.py run/out $row3/data/held-out.pins.json $row3/data/held-out run/evaluation.json
```

The program prints
`launches a step 93 (23 kernels, none a whole layer, in blocks of 128 threads with no shared memory)`, one
`load <kernel> ptx <ms> ms` for each kernel, then row 3's line with its own device:
`steps 0 to 200, <s> s, <n> tokens a second, training loss <l>, rust step on a card sm_89`.
`evaluate.py` then prints its line, as for a result of row 3's `train.py`.

ON A CARD (the house's RTX 4090, held alone, 25 Dec 2026; a builder's box has no card, and every card number here
is of a job that ran `proof/on_a_card.sh`). With its first kernels the step was, by the part `time`, ahead of row
3's recipe on the tiny file (median ratio 0.815, at a largest noise of 18.13 per cent) and BEHIND it on
`proof/larger-settings.json` (median ratio 1.579 at a noise of 3.33 per cent: 3.03 ms a step against row 3's 1.89 to
1.97 ms). The part `profile` said which kernels carried that time, and eight of them were remade and KEPT by their
triples (card runs 63e and 63s, "The remade kernels" below): 6,000 steps of the larger file went from 18.215 s to
8.714 s. WITH THE EIGHT IN PLACE the part `time` ran again (card run 63s): on the larger file the step takes 0.705
times row 3's time (the median ratio of three seeds; the worst seed 0.747; the largest noise 18.73 per cent), AHEAD
BY 29.5 PER CENT, and on the tiny file 0.302 times (the largest noise 4.57 per cent), ahead by 69.8 per cent. What
was proven in a box is under "The proofs".

## The files

- `rust/`: the program. A crate with a `[workspace]` and a `Cargo.lock` of its own: the tree's build never builds
  it, and the tree builds where this folder is absent. It takes the tree's one host crate for CUDA,
  `leaves/leaf-cuda`, by path, and nothing else of a card.
  - `src/kernels.rs`: the kernels of the step by name, and the parameters of each.
  - `src/plan.rs`: the step as a list of launches, and the model's tensors in one flat buffer.
  - `src/on_card.rs`: the list on a card. `src/on_cpu.rs` and `src/reference.rs`: the same list on the plain CPU
    reference of every kernel, for proofs.
  - `src/profile.rs`: where a step's time goes on a card, kernel by kernel.
  - `src/settings.rs`, `src/data.rs`, `src/result.rs`: row 3's settings, data and result.
  - `src/main.rs`: the command. `tests/step_on_the_cpu.rs`: the proofs that need no card.
- `settings/tiny.json` and `settings/tiny-ids.json`: row 3's two settings files of those names, byte for byte.
- `proof/on_a_card.sh`: the proof on a card. `proof/reference_run.sh OUT`: a run of six steps on the CPU reference.
  `proof/oracle.py` and `proof/oracle-settings.json`: row 3's stack as the oracle of the whole step.
- The data is NOT copied here: the commands above name row 3's `data/` folder and its lists of pins by path.
- The kernels are not here either. They are device code in Rust in the tree's one kernel crate,
  `components/cuda-kernels/src/bin/<kernel>.rs`, and are kept built as text,
  `components/cuda-kernels/built/<kernel>.rust.sm_89.ptx`. The program loads the kept text at run time
  (`--kernels DIR`, by default `components/cuda-kernels/built` under the folder it is started in). Where it runs
  there is no kernel toolchain and no compiler: the driver takes the text as it stands.

## The command

`rust-step PINS DATA SETTINGS CHECKPOINTS OUT` takes row 3's five arguments in row 3's order. Options:

- `--kernels DIR`: the folder of the kept built kernels.
- `--card INDEX`: the card, 0 when it is left out.
- `--reference`: the step on its CPU reference, with no card. For proofs only: its seconds are never a time to
  compare.
- `--steps N`: stop at step N, without rescaling the learning-rate schedule in the settings.
- `--start DIR`: start from `DIR/model.safetensors` (row 3's form) in the place of weights made from the seed.
- `--batches FILE`: the window starts of every step's batch (32 bits each, the low byte first), in the place of this
  recipe's own order.
- `--loss-after`: after the last step, the loss of one batch more with nothing updated.
- `--remade NAMES`: remade forms of kernels that are still candidates, commas between, each in its kernel's place
  for this run ("The remade kernels" below). Not with `--reference`. No candidate stands now, so every name is
  refused.

`rust-step parity DIR [--remade NAMES] <kernel>:<forward|backward>=<tolerance>...`, `rust-step refused-load` and
`rust-step profile PINS DATA SETTINGS DIR STEPS [NAMES]` are the card proof's. A fault ends the program with exit 1
and one line.

## The step

- One step is 15 launches and 39 more for each layer when the model drops anything (93 for the tiny settings), 13
  and 33 when its dropout is 0. The program prints the count as `launches a step <n>`.
- No kernel is a whole layer. A layer is: LayerNorm, a product with a weight, the attention weights, their dropout,
  the mix, a product, a dropout, an addition; then LayerNorm, a product, GELU, a product, a dropout, an addition.
  Each of those is one launch of one small kernel, and each has its own kernels for the way back.
- All the model's parameters lie in one buffer on the card, in the order of `Layout` (`src/plan.rs`); so do their
  gradients and each of the optimizer's two moments. The optimizer is one launch a step for the whole model.
- Dropout is part of the step: the kernel `dropout_forward` makes the mask itself. An element is kept when the
  number a 32-bit mixer gives its index and the mask's key is under `1 - dropout`. The host makes the key from the
  seed, the step and the mask's place in the step, so no random state lives on the card and a run gives the same
  masks again.
- Every launch is blocks of 128 threads along one axis and asks for no shared memory. No two threads store one
  element, and no kernel uses an atomic. Six kernels that sum share the sum out over the 32 lanes of a warp and
  are launched in whole warps, a warp for each tile, row or line they store (`LANES` and the tiles in
  `src/kernels.rs`; "The remade kernels" below); `linear_forward` gives a thread one output for eight rows
  (`FORWARD_ROWS`); every other kernel gives each element it stores to one thread.
- Every module is loaded before the timed span. The timed span is row 3's: from before the first step to after the
  last with the card done, the checkpoints' writing in it. A checkpoint reads the loss, the parameters and the two
  moments back from the card; nothing else leaves the card inside the span.
- Where a kernel needs an exponent, a logarithm or a root it takes the card's own instructions (`ex2.approx`,
  `lg2.approx`, `sqrt.rn`). GELU's share of a normal below `x` is a formula (Abramowitz and Stegun 7.1.26) within
  1.5e-7 of the error function. Sums are taken in fp32: in the order of the index, or, in the six kernels by
  lanes, each lane's share in the order of the index and then the 32 lanes' sums pairwise (lanes 16 apart, then 8,
  4, 2 and 1). Either way the order is the same at every launch, so a run repeats bit for bit.

## The remade kernels

The profile of 25 Dec named eight kernels that carried 86.5 per cent of the step's time. Each got a remade form,
and `linear_forward` a second one written by hand in PTX. Each was judged by the house's triple, `proof/on_a_card.sh
candidate`: its parent, the candidate, its parent again, back to back with the card held alone, 6,000 steps of the
larger file each; kept only on a gain larger than the noise (what the parent's two runs differ by), and in place in
the parent of the next. Before its triple each was held to its parities, to the oracle pair at the larger file's
sizes (inside 5e-3), to the tiny file's goal (2.3812 against 2.6) and to a run that repeats byte for byte.

MEASURED (card run 63e, 25 Dec 2026, the house's RTX 4090 held alone, at commit 03f13fe03b; no check failed):

| Kernel | Its remade form | Verdict | Gain of the step's time | us a launch, before and after |
|---|---|---|---|---|
| `linear_backward_weight` | a warp takes 4 outputs by 4 inputs, its 32 lanes share out the rows | KEPT | 8.94 % | 52.84, 31.76 |
| `linear_forward` | the same sum, its bounds asked once a thread | put back | none (ratio 1.001) | 46.02, as before |
| `attention_forward_weights` | a warp takes a line of weights, its lanes share out the places | KEPT | 12.84 % | 132.61, 12.65 |
| `layer_norm_backward_parameters` | a warp takes 4 columns, its lanes share out the rows | KEPT | 8.38 % | 40.60, 11.87 |
| `linear_backward_bias` | a warp takes 8 outputs, its lanes share out the rows | KEPT | 4.39 % | 22.16, 13.85 |
| `linear_backward_input` | the same sum, its bounds asked once a thread | KEPT | 2.92 % | 16.99, 12.16 |
| `layer_norm_forward` | a warp takes a row, its lanes share out the columns | KEPT | 7.69 % | 25.76, 3.86 |
| `layer_norm_backward_input` | a warp takes a row, its lanes share out the columns | KEPT | 6.55 % | 20.75, 3.46 |
| `linear_forward` | the same sum written by hand in PTX, eight products a turn | put back | none (ratio 1.002) | 45.81, as before |

- THE SEVEN KEPT FORMS ARE THE STEP'S OWN KERNELS NOW: each is `components/cuda-kernels/src/bin/<kernel>.rs`, kept
  built as `built/<kernel>.rust.sm_89.ptx`, and a run launches it with no option. The bytes kept are the bytes
  that ran in 63e. The two put back are not kept in the tree (they are in the history, at commit 03f13fe03b);
  `linear_forward.rs` says what they were.
- A kernel `by lanes` is still blocks of 128 threads with no shared memory, and still one thread stores an element.
  What it shares out is the sum: lane `l` of a warp takes every 32nd row, column or place from `l`, and the 32
  lanes' sums are added through the warp (`shfl.sync`), lanes 16 apart, then 8, 4, 2 and 1. No atomic is used, so
  the order is the same at every launch and a run repeats bit for bit. IT IS NOT THE FIRST FORMS' ORDER (an
  order-class change): a run now does not leave the bytes a run left before 63e's forms were put in place.
  `linear_backward_input` adds in its first form's order and stores its first form's bits.
- THE PROFILE WITH THE SEVEN IN PLACE (63e, measured): 1.9382 ms a step by the card's clock (it was 3.2129), 1.7698
  ms back to back by the host's. `linear_forward` then carried 30.73 per cent (0.5956 ms, 13 launches of 45.81 us),
  `linear_backward_weight` 21.30, `linear_backward_bias` 8.57, `linear_backward_input` 8.15; every other was under
  4.3.

TWO CANDIDATES MORE, of another kind, for the two kernels that then carried the time. Both forms of
`linear_forward` that were put back changed its instructions and gained nothing, while `linear_backward_input`, the
same count of products, took a quarter of its time. What differed was what a warp reads: in `linear_forward` a
warp's 32 lanes read 32 values of the weight that lie a whole row apart for 32 products, and in the weight's
gradient by lanes 32 values a row apart at each of 8 reads a turn. The two candidates changed that and not the
sums. That was a reading of the profile (inferred), not a measure of the card's cache; the triples decided.

MEASURED (card run 63s, 25 Dec 2026, the house's RTX 4090 held alone, at commit 3e76e33f38; no check failed). Each
was held before its triple as the nine were: its parities, the oracle pair at the larger file's sizes (2.817503 on
both sides, inside 5e-3), the tiny file's goal (2.3812 against 2.6) and a run that repeats byte for byte.

| Candidate | Kernel | What changes | Parent, candidate, parent again (6,000 steps) | Verdict |
|---|---|---|---|---|
| `forward_product_by_rows` | `linear_forward` | a thread takes one output for 8 rows and reads a value of the weight once for the 8 | 10.641 s, 8.714 s, 10.637 s: ratio 0.819, noise 0.04 % | KEPT: a gain of 18.10 % |
| `weight_gradient_by_shared_tiles` | `linear_backward_weight` | a block takes a tile of 8 outputs by 16 inputs, an element a thread, from copies of 64 rows at a time in its shared memory | 8.716 s, 9.608 s, 8.703 s: ratio 1.103, noise 0.15 % | put back: it took 10.31 % more |

- `forward_product_by_rows` IS `linear_forward`'S OWN FORM NOW: `components/cuda-kernels/src/bin/linear_forward.rs`,
  kept built as `built/linear_forward.rust.sm_89.ptx` (the bytes that ran in 63s), and a run launches it with no
  option, `ceil(rows / 8) * outputs` threads. It adds in the first form's order and stores the first form's bits:
  in 63s its turn of the triple left its parent's weights, byte for byte. A launch of it took 21.11 us where the
  first form took 45.81.
- `weight_gradient_by_shared_tiles` is not kept in the tree (it is in the history, at commit 3e76e33f38);
  `linear_backward_weight.rs` says what it was. It was the one form here with shared memory and a barrier, and it
  added in the order of the rows where the kernel by lanes does not (an order-class change: its turn of the triple
  left other weights than its parent's, as was said before the run).
- THE PROFILE WITH THE EIGHT IN PLACE (63s, measured): 1.6159 ms a step by the card's clock (3.2129 with the first
  kernels, 1.9382 with seven), 1.4513 ms back to back by the host's. WHAT CARRIES THE TIME NOW:
  `linear_backward_weight` 25.55 per cent (0.4129 ms, 13 launches of 31.76 us), `linear_forward` 16.98,
  `linear_backward_bias` 10.29, `linear_backward_input` 9.76, `layer_norm_backward_parameters` 5.12,
  `softmax_cross_entropy` 4.16; every other is under 3.7.
- THE TIME BESIDE ROW 3 WITH THE EIGHT IN PLACE (63s, the part `time`, measured). It ran in the same call after
  the candidates, with `forward_product_by_rows` in its kernel's place by `--remade`: the same module and the same
  launch as the step's own now. Three seeds a file; a round is row 3, this recipe, row 3 again.
  - `proof/larger-settings.json` (100,000 steps): median ratio 0.705, worst seed 59 at 0.747, largest noise 18.73
    per cent: the step takes 0.705 times row 3's time, ahead by 29.5 per cent. Design's goal for this climb was a
    median ratio of at most 1.00. Every round was over 2 per cent of noise at first and was made again; two stayed
    over it and are marked noisy (seed 58 at 18.73 per cent, seed 59 at 2.19). The round that stands, seed 60: row
    3 205.94 s, this recipe 144.92 s, row 3 again 205.01 s, noise 0.45 per cent. Over all its runs row 3 took 187.3
    to 288.8 s and this recipe 144.9 to 145.3 s (1.45 ms a step).
  - `settings/tiny.json`: median ratio 0.302, worst seed 59 at 0.304, largest noise 4.57 per cent (that round is
    marked noisy): ahead by 69.8 per cent. Held-out losses: row 3's 2.3536 to 2.3613, this recipe's 2.3629 to
    2.3816, the goal 2.6.
  - The oracle pair at the larger file's sizes: 2.817503 on both sides (tolerance 5e-3). The larger file's held-out
    losses are printed and not judged (7.72 to 8.10 for this recipe, 7.76 to 8.11 for row 3).
  - The part has not run again since the form moved into `linear_forward.rs`. What a box holds of that move: the
    kernel crate builds the kept bytes, and the list launches `linear_forward` with the threads the candidate was
    launched with.
- NO CANDIDATE STANDS NOW. `Remade` (`src/kernels.rs`) and `candidates_all` (`proof/on_a_card.sh`) are empty:
  `--remade` refuses every name, and `proof/on_a_card.sh candidate` says that none stands and runs nothing. A next
  candidate joins both lists, with its source in the kernel crate and its module kept as
  `built/<name>.candidate.sm_89.ptx`. One that is kept moves into its kernel's file and out of the lists; one that
  is put back leaves the tree, and its verdict stays in this section.

## Settings

The settings files are row 3's, and are read as row 3 reads them: the same names, the same defaults, a name that is
not known refused. What this program does not build, it refuses in words, before any step:

- `optimizer`: `AdamW` alone, with `lr`, `betas`, `weight_decay` and `eps` (the library's defaults when left out).
- `half_precision` true: the step computes in fp32.
- `tokenizer` `merges`: no vocabulary is learned here. Encode the files with row 3's `scripts/tokenizer.py` and train
  on the ids (`"method": "ids"`).
- `threads` and `deterministic` are read and change nothing: the step has no threads of a library, and it has one
  way to compute.

## Data and the result

- PINS and DATA are row 3's: a file that is missing, or whose length or hash is not its pin's, ends the run.
- The windows are row 3's: `context` tokens side by side, none reaching from one file into the next. The ORDER of
  the windows in a pass is this recipe's own. It follows from the seed and the pass alone, each window at most once
  a pass, but it is not the order of row 3's library: a run here and a run there read the same windows in
  different batches. `--batches` hands an order in.
- OUT holds `model.safetensors`, `vocabulary.json` and `config.json` in row 3's form, tensor by tensor under row
  3's names, so row 3's `evaluate.py` and anything else that reads a result of row 3 reads this one. `report.json`
  holds the device, the settings as used, the count of parameters, the launches a step, each module's load time,
  the hashes of the three files and the loop's timer (`seconds`, `steps`, `tokens`, `tokens_a_second`).
- The weights start as row 3's do in kind (normal with deviation 0.02, biases 0, LayerNorm at 1 and 0), from this
  program's own stream: the same seed does not give row 3's numbers.

## Checkpoints

A checkpoint is written every `every` steps and at the end, and the newest `keep` stay, as in row 3. Its form is
this recipe's own: a header, the parameters and the optimizer's two moments as F32, then the SHA-256 of all of
it; row 3's are `torch.save` bytes and are not read here. To resume, give the same CHECKPOINTS folder, settings, pins and any
`--batches` and `--start` inputs. The newest checkpoint must be intact and match the run. The report gives
`from_step` as the number already completed; the timer counts only the new steps and tokens.

## The proofs

- In a box with no card, `cargo test --locked --offline --manifest-path rust/Cargo.toml`: the CPU reference of every
  forward kernel against a plain formula on planted inputs; of every backward kernel against finite differences,
  within 2e-3 (a step of 1/64; the reason is beside the number in the test), kernel by kernel and through the whole
  list on a small model; a planted wrong gradient fails that check; the count of the launches; every kernel of the
  step kept built for sm_89 with its entry and parameters as the step hands them; the reference step lowers the
  loss on the tiny settings; the result's bytes are row 3's form.
- `proof/reference_run.sh OUT` (from the worktree root): six steps on the reference into `OUT/out`, which row 3's
  `evaluate.py` then reads.
- `proof/on_a_card.sh` (from the worktree root, on a card): each kept kernel against its reference on outputs
  filled with NaN; a planted broken module refused with the driver's log; the whole step against row 3's stack from
  one start and the same batches, with dropout 0; row 3's evaluation of a result; the time to a held-out loss both
  recipes reach, for three seeds, beside row 3's; the fence's cost when a way into the fence is given ("The fence's
  cost" below). Its first lines say what to book. Every tolerance, the number of steps and the goal's loss stand in
  it with their reasons before any run. It judges nothing of the times.
- `proof/on_a_card.sh profile` (on a card held alone; it runs only when it is named): where a step's time goes on
  `proof/larger-settings.json`. One line for each kernel the step launches, the largest share first,
  `profile <kernel> launches a step <n> share of the step's time <p> % (<ms> ms a step, <us> us a launch)`, by the
  card's own clock: a CUDA event before the step and one after every launch, through `leaf-cuda`. Then the step's
  time by that clock and by the host's, with the events and without. The script says how the lines are read. It
  judges nothing. It ran on 25 Dec 2026 (the house's RTX 4090, held alone) on the step's first kernels: 3.2129 ms
  a step by the card's clock, with the host ahead of the card, so the time is the kernels' own. Eight kernels
  carried 86.5 per cent of it: `linear_backward_weight` 21.38, `linear_forward` 18.62, `attention_forward_weights`
  12.38, `layer_norm_backward_parameters` 8.85, `linear_backward_bias` 8.28, `linear_backward_input` 6.88,
  `layer_norm_forward` 5.61 and `layer_norm_backward_input` 4.52 per cent; every other was under 2.2. The profile
  of the step as it stands is under "The remade kernels".
- `proof/on_a_card.sh candidate [NAME...]` (on a card held alone; it runs only when it is named): the triples of the
  remade forms that are still candidates ("The remade kernels" above). Named with `time` in one call, it runs
  first, and `time` then times the step with the forms it kept in place and says so. No candidate stands now: the
  part says so and runs nothing.
- The references are for proofs. They are plain loops on one CPU thread and are never timed.

## The fence's cost

`proof/on_a_card.sh fence`, given `RUST_STEP_FENCE` (a way into the training unit's fence on the card), measures what
the fence costs the step's timed span against a bar of 1 per cent stated before the run, and tells that cost apart
from the noise. Its arithmetic is `proof/judge_fence.py`, whose `--self-test` needs no card.

- THE SPAN: `proof/larger-settings.json` as the part `time` hands it over, cut to 25,000 steps by `--steps`: about
  36 s a run at the 1.45 ms a step of card run 63s, over the 30 s a side the measure asks. Two runs of one program
  on that file differed by 0.04 to 0.28 per cent in the triples of card runs 63e and 63s, where the tiny file's
  span of 0.42 s spread by 4.67 per cent on its own (25 Dec 04:19): too much to see 1 per cent.
- THE TURNS: seven, each a run bare and then a run inside, alternating, so that what drifts over the part falls on
  both sides alike, with the card held alone. Seven a side is the least the measure asks, and at that file's noise
  they tell 1 per cent apart: 15 runs with the start below, about 15 minutes of the card.
- THE CACHE: before the turns, one start inside the fence warms the order's own kernel cache, so no timed run
  compiles; each run's module loads are printed beside its span and are not in it.
- THE OUTCOME, one line `(f) fence: ...`: the cost is the median inside over the median bare, less 1; the noise is
  the bare runs' own spread, their largest less their smallest, over their median. MET when both are within the
  bar; OVER THE BAR when the cost is over it and the noise within it; NOT TOLD APART when the noise is over it, and
  then nothing is claimed either way. A run that failed, a time that cannot be read or a card not held alone:
  `not measured`, and nothing is claimed.
- THE WAY IN: the walls of a card unit of `hosts/job-unit/src/linux.rs`, with a `cuda-cache` folder the host made
  in the order's scratch and `CUDA_CACHE_PATH` naming it; part (f) of the script says what `RUST_STEP_FENCE`
  carries.
- MEASURED (the house's card run of 25 Dec 08:07 for this row, at commit 6d97e41040, on its RTX 4090 held alone
  throughout: no other process on it before or after any of the 15 runs, nor in the house's samples every 0.5 s;
  07:58:45 to 08:07:23, 517.7 s in all; the script exited 0): MET. The cost -0.04 per cent (median inside 36.3919 s
  over median bare 36.4049 s) and the noise 0.75 per cent (the bare runs' own spread, 36.2232 to 36.4961 s, over
  their median), both within the bar of 1 per cent stated before the run; 7 turns of about 36.4 s a side, bare and
  inside alternating. The module loads, apart from the timed span: the warm start 319.2 ms, the median bare 0.9 ms,
  the median inside 2.7 ms. The part's first form, the tiny run three times on each side, was by this arithmetic
  NOT TOLD APART both times: a cost of 3.40 per cent at a noise of 4.67 per cent in a unit that kept no compiled
  kernels (25 Dec 04:19, at 858fea0227), and a cost of +0.68 per cent at a noise of 5.82 per cent with the order's
  kernel cache (25 Dec 07:36, at 85ac30af2b).

## Compute cost

- The tiny setting: 120,576 parameters, 200 steps of 16 x 64 tokens. On a card (25 Dec 2026): 0.815 times row 3's
  time with the step's first kernels, 0.302 times with the eight kept forms (card run 63s). The larger file of the
  proof (width 80, 3 layers): 3.03 ms a step and 1.579 times row 3's time with the first kernels; 1.45 ms a step
  and 0.705 times row 3's time with the eight kept forms (card run 63s).
- The card's memory: every value of one step is kept (the forward pass's for the way back), so memory grows with
  `batch` x `context` x `width` x `layers`, and with `batch` x `heads` x `context` x `context` for the attention
  weights. The tiny setting is under 64 MiB beside the driver's own context.
- One card, one process. No network and no money.

## Fork it

Copy the folder. Change one thing at a time, run the tests, and judge the change by row 3's paired evaluation.

- A kernel of your own: add `src/bin/<kernel>.rs` to `components/cuda-kernels`, build it there
  (`bash components/cuda-kernels/build.sh`) and keep the text; give it a name and its parameters in
  `src/kernels.rs`, a plain reference in `src/reference.rs`, and a place in the list in `src/plan.rs`. Add its
  formula and its finite differences to the tests, and a tolerance with its reason to `proof/on_a_card.sh`.
- The model: the list in `Plan::of` and the tensors in `Layout::of`. Keep row 3's names, or row 3's `evaluate.py`
  no longer reads the result.
- The optimizer: the kernel `adamw_step` and `adamw_numbers`. The schedule: `share_of_rate` in `src/settings.rs`.
- The order of the data: `order` and `batches` in `src/data.rs`.
