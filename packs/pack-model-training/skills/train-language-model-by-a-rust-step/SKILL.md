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

THIS RECIPE HAS NOT RUN ON A CARD YET. A builder's box has no card. What was proven there is under "The proofs";
the card's part is `proof/on_a_card.sh`, which a job with a card runs. Until it has, take no number of this recipe
on a card as known.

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
- `--steps N`: that many steps in the place of the settings'.
- `--start DIR`: start from `DIR/model.safetensors` (row 3's form) in the place of weights made from the seed.
- `--batches FILE`: the window starts of every step's batch (32 bits each, the low byte first), in the place of this
  recipe's own order.
- `--loss-after`: after the last step, the loss of one batch more with nothing updated.

`rust-step parity DIR <kernel>:<forward|backward>=<tolerance>...`, `rust-step refused-load` and
`rust-step profile PINS DATA SETTINGS DIR STEPS` are the card proof's. A fault ends the program with exit 1 and one
line.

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
- Every launch is blocks of 128 threads along one axis and asks for no shared memory. A kernel that sums (a
  gradient on a weight, say) gives each element it stores to one thread, which goes through what is summed: no two
  threads store one element.
- Every module is loaded before the timed span. The timed span is row 3's: from before the first step to after the
  last with the card done, the checkpoints' writing in it. A checkpoint reads the loss, the parameters and the two
  moments back from the card; nothing else leaves the card inside the span.
- Where a kernel needs an exponent, a logarithm or a root it takes the card's own instructions (`ex2.approx`,
  `lg2.approx`, `sqrt.rn`). GELU's share of a normal below `x` is a formula (Abramowitz and Stegun 7.1.26) within
  1.5e-7 of the error function. Sums are taken in fp32 in the order of the index.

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
it; row 3's are `torch.save` bytes and are not read here. GOING ON WITH A STOPPED RUN IS NOT BUILT: a CHECKPOINTS
folder that already holds checkpoints is refused, so give each run a folder of its own.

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
  recipes reach, for three seeds, beside row 3's; the fence's cost when a way into the fence is given. Its first
  lines say what to book. Every tolerance, the number of steps and the goal's loss stand in it with their reasons
  before any run. It judges nothing of the times.
- `proof/on_a_card.sh profile` (on a card held alone; it runs only when it is named): where a step's time goes on
  `proof/larger-settings.json`. One line for each kernel the step launches, the largest share first,
  `profile <kernel> launches a step <n> share of the step's time <p> % (<ms> ms a step, <us> us a launch)`, by the
  card's own clock: a CUDA event before the step and one after every launch, through `leaf-cuda`. Then the step's
  time by that clock and by the host's, with the events and without. The script says how the lines are read. It
  judges nothing. THE PROFILE HAS NOT RUN ON A CARD YET.
- The references are for proofs. They are plain loops on one CPU thread and are never timed.

## Compute cost

- The tiny setting: 120,576 parameters, 200 steps of 16 x 64 tokens. On a card: not measured yet.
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
