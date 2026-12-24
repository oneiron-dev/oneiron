//! The step as a LIST OF SMALL KERNELS: every launch the host makes for one training step, in order, with the
//! buffers each reads and stores. The same list is launched on a card (`on_card`) and run on the CPU reference
//! (`on_cpu`), so what is proved of the list on the CPU is proved of the list the card is given.
//!
//! No kernel is a whole layer: a layer is two LayerNorms, four products with a weight, the attention's weights and
//! its mix, a GELU and two additions, each a launch of its own, and as many again on the way back.

use crate::kernels::{self, BIAS_TILE, Kernel, Kind, LANES, NORM_TILE, Remade};
use crate::planted::Stream;
use crate::reference;

/// The sizes of the model and of a batch.
#[derive(Debug, Clone, PartialEq)]
pub struct Sizes {
    pub vocabulary: usize,
    pub context: usize,
    pub layers: usize,
    pub heads: usize,
    pub width: usize,
    pub dropout: f32,
    pub batch: usize,
}

impl Sizes {
    /// The places of one batch: each is a row of the step's matrices.
    pub fn rows(&self) -> usize {
        self.batch * self.context
    }
}

/// What the optimizer keeps the same at every step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moments {
    pub beta_one: f32,
    pub beta_two: f32,
    pub epsilon: f32,
}

/// How a tensor starts when nothing is read: as the oracle's model does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Normal numbers of standard deviation 0.02: the weight of a Linear or of an Embedding.
    Normal,
    Zeros,
    Ones,
}

/// One tensor of the model in the one flat buffer of parameters: its name and shape as `model.safetensors` holds
/// them, and where it starts in the buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tensor {
    pub name: String,
    pub shape: Vec<usize>,
    pub first: usize,
    pub start: Start,
}

impl Tensor {
    pub fn len(&self) -> usize {
        self.shape.iter().product()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Every tensor of the model, side by side in one flat buffer. The gradients and the optimizer's two moments lie in
/// buffers of the same layout, so one launch of the optimizer steps every parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub tensors: Vec<Tensor>,
    pub elements: usize,
}

impl Layout {
    pub fn of(sizes: &Sizes) -> Layout {
        let width = sizes.width;
        let mut layout = Layout {
            tensors: Vec::new(),
            elements: 0,
        };
        layout.push("tokens.weight", &[sizes.vocabulary, width], Start::Normal);
        layout.push("places.weight", &[sizes.context, width], Start::Normal);
        for block in 0..sizes.layers {
            let named = |part: &str| format!("blocks.{block}.{part}");
            layout.norm(&named("attention_norm"), width);
            layout.linear(&named("attention"), width, 3 * width);
            layout.linear(&named("attention_out"), width, width);
            layout.norm(&named("network_norm"), width);
            layout.linear(&named("network"), width, 4 * width);
            layout.linear(&named("network_out"), 4 * width, width);
        }
        layout.norm("norm", width);
        layout
    }

    fn push(&mut self, name: &str, shape: &[usize], start: Start) {
        let tensor = Tensor {
            name: name.to_owned(),
            shape: shape.to_vec(),
            first: self.elements,
            start,
        };
        self.elements += tensor.len();
        self.tensors.push(tensor);
    }

    fn norm(&mut self, name: &str, width: usize) {
        self.push(&format!("{name}.weight"), &[width], Start::Ones);
        self.push(&format!("{name}.bias"), &[width], Start::Zeros);
    }

    fn linear(&mut self, name: &str, inputs: usize, outputs: usize) {
        self.push(&format!("{name}.weight"), &[outputs, inputs], Start::Normal);
        self.push(&format!("{name}.bias"), &[outputs], Start::Zeros);
    }

    /// The tensor of that name.
    pub fn tensor(&self, name: &str) -> Option<&Tensor> {
        self.tensors.iter().find(|tensor| tensor.name == name)
    }

    /// The parameters of a model that starts from nothing, as the oracle's model starts: normal numbers of
    /// standard deviation 0.02 in every weight of a Linear or an Embedding, zeros in every bias, ones and zeros in
    /// every LayerNorm. The numbers follow from the seed; they are this recipe's own, not the oracle's library's.
    pub fn starting(&self, seed: u64) -> Vec<f32> {
        let mut stream = Stream::new(seed);
        let mut parameters = Vec::with_capacity(self.elements);
        for tensor in &self.tensors {
            parameters.extend((0..tensor.len()).map(|_| match tensor.start {
                Start::Normal => 0.02 * stream.normal(),
                Start::Zeros => 0.0,
                Start::Ones => 1.0,
            }));
        }
        parameters
    }
}

/// A run of elements of one buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub buffer: usize,
    pub first: usize,
    pub len: usize,
}

/// One argument of a launch, as the list holds it. Most are the same at every step; five follow from the step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Argument {
    /// A run of a buffer of f32 that the kernel reads.
    Floats(Span),
    /// A run of a buffer of f32 that the kernel stores every element of.
    FloatsOut(Span),
    /// A run of a buffer of f32 that the kernel reads and stores in place.
    FloatsUpdated(Span),
    /// An empty slice of f32: a product with a weight that adds no bias.
    NoFloats,
    /// A run of a buffer of u32 that the kernel reads.
    Words(Span),
    /// A run of a buffer of u32 that the kernel stores every element of.
    WordsOut(Span),
    U32(u32),
    F32(f32),
    /// The window starts of the step's batch: a run of the buffer of all starts that moves with the step.
    Batch,
    /// The key of the dropout mask at that place of the step: it follows from the seed and the step.
    DropoutKey(u32),
    /// The optimizer's three numbers of the step ([`reference::adamw_numbers`]).
    Shrink,
    Stride,
    Root,
}

/// An argument as one step fixes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fixed {
    Floats(Span),
    NoFloats,
    Words(Span),
    U32(u32),
    F32(f32),
}

impl Argument {
    /// Whether the argument is of that kind of parameter.
    fn fits(&self, kind: Kind) -> bool {
        matches!(
            (self, kind),
            (Argument::Floats(_) | Argument::NoFloats, Kind::Floats)
                | (Argument::FloatsOut(_), Kind::FloatsOut(_))
                | (Argument::FloatsUpdated(_), Kind::FloatsUpdated)
                | (Argument::Words(_) | Argument::Batch, Kind::Words)
                | (Argument::WordsOut(_), Kind::WordsOut)
                | (Argument::U32(_) | Argument::DropoutKey(_), Kind::U32)
                | (
                    Argument::F32(_) | Argument::Shrink | Argument::Stride | Argument::Root,
                    Kind::F32
                )
        )
    }

    /// The argument at one step.
    pub fn at(&self, moment: &Moment) -> Fixed {
        match *self {
            Argument::Floats(span) | Argument::FloatsOut(span) | Argument::FloatsUpdated(span) => {
                Fixed::Floats(span)
            }
            Argument::NoFloats => Fixed::NoFloats,
            Argument::Words(span) | Argument::WordsOut(span) => Fixed::Words(span),
            Argument::Batch => Fixed::Words(moment.batch),
            Argument::U32(number) => Fixed::U32(number),
            Argument::DropoutKey(site) => {
                Fixed::U32(reference::dropout_key(moment.seed, moment.step, site))
            }
            Argument::F32(number) => Fixed::F32(number),
            Argument::Shrink => Fixed::F32(moment.shrink),
            Argument::Stride => Fixed::F32(moment.stride),
            Argument::Root => Fixed::F32(moment.root),
        }
    }
}

/// What changes from one step to the next: the batch, the dropout masks' keys and the optimizer's three numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moment {
    /// The run of the buffer of window starts that is this step's batch.
    pub batch: Span,
    pub seed: u64,
    /// The step, counted from 0.
    pub step: u64,
    pub shrink: f32,
    pub stride: f32,
    pub root: f32,
}

/// One launch: a kernel, its arguments in the order of its parameters, and how many threads it asks for: one for
/// each element the kernel stores, or, where the kernel shares a sum out over the lanes of a warp, a warp for each
/// tile, row or line it stores ([`LANES`]), or, of a product with a weight, one for each output of each eight rows
/// ([`kernels::FORWARD_ROWS`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    pub kernel: Kernel,
    pub arguments: Vec<Argument>,
    pub threads: usize,
}

/// The list of one step's launches, and the buffers they work on.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub sizes: Sizes,
    pub layout: Layout,
    /// The number of elements of each buffer of f32, and of each buffer of u32.
    pub floats: Vec<usize>,
    pub words: Vec<usize>,
    /// Every launch of one step, in order: the forward pass, the loss, the backward pass, the optimizer.
    pub launches: Vec<Launch>,
    /// How many of the launches make the loss: the forward pass and the loss, with no gradient used and no update.
    pub forward: usize,
    /// The buffers of f32 a run reads or writes from outside: the parameters, the gradients and the optimizer's two
    /// moments (each in the layout), and the loss of each row.
    pub parameters: usize,
    pub gradients: usize,
    pub first: usize,
    pub second: usize,
    pub loss: usize,
    /// The buffers of u32 a run writes from outside: all tokens of the training part end to end, and the window
    /// starts of every step's batch.
    pub tokens: usize,
    pub starts: usize,
}

#[derive(Default)]
struct Builder {
    floats: Vec<usize>,
    words: Vec<usize>,
    launches: Vec<Launch>,
    sites: u32,
}

impl Builder {
    fn floats(&mut self, len: usize) -> Span {
        self.floats.push(len);
        Span {
            buffer: self.floats.len() - 1,
            first: 0,
            len,
        }
    }

    fn words(&mut self, len: usize) -> Span {
        self.words.push(len);
        Span {
            buffer: self.words.len() - 1,
            first: 0,
            len,
        }
    }

    fn launch(&mut self, kernel: Kernel, threads: usize, arguments: &[Argument]) {
        let kinds = kernel.parameters();
        assert!(
            kinds.len() == arguments.len()
                && arguments
                    .iter()
                    .zip(kinds)
                    .all(|(argument, kind)| argument.fits(*kind)),
            "the list hands {} other arguments than its parameters",
            kernel.name()
        );
        self.launches.push(Launch {
            kernel,
            arguments: arguments.to_vec(),
            threads,
        });
    }

    /// Dropout on `input` when the model drops anything: what comes out, and the mask for the way back.
    fn dropped(&mut self, input: Span, keep: f32) -> (Span, Option<Span>) {
        if keep >= 1.0 {
            return (input, None);
        }
        let (mask, out) = (self.floats(input.len), self.floats(input.len));
        let site = self.sites;
        self.sites += 1;
        self.launch(
            Kernel::DropoutForward,
            input.len,
            &[
                Argument::Floats(input),
                Argument::FloatsOut(mask),
                Argument::FloatsOut(out),
                Argument::DropoutKey(site),
                Argument::F32(keep),
            ],
        );
        (out, Some(mask))
    }

    /// The gradient before a dropout, from the gradient after it.
    fn undropped(&mut self, gradient: Span, mask: Option<Span>) -> Span {
        let Some(mask) = mask else {
            return gradient;
        };
        let out = self.floats(gradient.len);
        self.launch(
            Kernel::Multiply,
            gradient.len,
            &[
                Argument::Floats(gradient),
                Argument::Floats(mask),
                Argument::FloatsOut(out),
            ],
        );
        out
    }

    fn add(&mut self, left: Span, right: Span) -> Span {
        let out = self.floats(left.len);
        self.add_into(left, right, out);
        out
    }

    fn add_into(&mut self, left: Span, right: Span, out: Span) {
        self.launch(
            Kernel::Add,
            out.len,
            &[
                Argument::Floats(left),
                Argument::Floats(right),
                Argument::FloatsOut(out),
            ],
        );
    }
}

/// What the forward pass of one LayerNorm leaves for the way back.
#[derive(Clone, Copy)]
struct Normed {
    out: Span,
    normed: Span,
    spread: Span,
}

/// What the forward pass of one block leaves for the way back.
struct Block {
    attention_norm: Normed,
    qkv: Span,
    weights: Span,
    weights_mask: Option<Span>,
    weights_read: Span,
    seen: Span,
    projected_mask: Option<Span>,
    network_norm: Normed,
    hidden: Span,
    active: Span,
    back_mask: Option<Span>,
}

impl Plan {
    /// The list for a model of those sizes, over a training part of `tokens` tokens and `starts` window starts (the
    /// batches of every step, one after the other).
    pub fn of(sizes: &Sizes, moments: Moments, tokens: usize, starts: usize) -> Plan {
        let layout = Layout::of(sizes);
        let (rows, width, context) = (sizes.rows(), sizes.width, sizes.context);
        let (heads, vocabulary) = (sizes.heads, sizes.vocabulary);
        let lines = sizes.batch * heads * context;
        let keep = 1.0 - sizes.dropout;
        let number = |size: usize| Argument::U32(size as u32);
        let mut list = Builder::default();

        let parameters = list.floats(layout.elements);
        let gradients = list.floats(layout.elements);
        let first = list.floats(layout.elements);
        let second = list.floats(layout.elements);
        let tokens = list.words(tokens);
        let starts = list.words(starts);
        let read = list.words(rows);
        let following = list.words(rows);
        let part = |buffer: Span, name: &str| {
            let tensor = layout.tensor(name).expect("a tensor of the layout");
            Span {
                buffer: buffer.buffer,
                first: tensor.first,
                len: tensor.len(),
            }
        };
        let held = |name: &str| Argument::Floats(part(parameters, name));
        let into = |name: &str| Argument::FloatsOut(part(gradients, name));

        // LayerNorm forward: one warp a row.
        let norm = |list: &mut Builder, input: Span, name: &str| {
            let stored = Normed {
                out: list.floats(input.len),
                normed: list.floats(input.len),
                spread: list.floats(input.len / width),
            };
            list.launch(
                Kernel::LayerNormForward,
                LANES * (input.len / width),
                &[
                    Argument::Floats(input),
                    held(&format!("{name}.weight")),
                    held(&format!("{name}.bias")),
                    Argument::FloatsOut(stored.out),
                    Argument::FloatsOut(stored.normed),
                    Argument::FloatsOut(stored.spread),
                    number(width),
                ],
            );
            stored
        };
        // LayerNorm backward: the gradients on its gain and bias (one warp for each tile of columns), then on its
        // input (one warp a row).
        let norm_back = |list: &mut Builder, gradient: Span, stored: Normed, name: &str| {
            list.launch(
                Kernel::LayerNormBackwardParameters,
                LANES * width.div_ceil(NORM_TILE),
                &[
                    Argument::Floats(gradient),
                    Argument::Floats(stored.normed),
                    into(&format!("{name}.weight")),
                    into(&format!("{name}.bias")),
                    number(width),
                ],
            );
            let out = list.floats(gradient.len);
            list.launch(
                Kernel::LayerNormBackwardInput,
                LANES * (gradient.len / width),
                &[
                    Argument::Floats(gradient),
                    Argument::Floats(stored.normed),
                    Argument::Floats(stored.spread),
                    held(&format!("{name}.weight")),
                    Argument::FloatsOut(out),
                    number(width),
                ],
            );
            out
        };
        // A product with a weight, and its bias: one thread for each output of each eight rows of what it stores.
        let linear =
            |list: &mut Builder, input: Span, name: &str, inputs: usize, outputs: usize| {
                let out = list.floats(input.len / inputs * outputs);
                list.launch(
                    Kernel::LinearForward,
                    kernels::forward_product_threads(input.len / inputs, outputs),
                    &[
                        Argument::Floats(input),
                        held(&format!("{name}.weight")),
                        held(&format!("{name}.bias")),
                        Argument::FloatsOut(out),
                        number(inputs),
                        number(outputs),
                    ],
                );
                out
            };
        // Its way back: the gradients on the weight (one warp for each tile of it), on the bias (one warp for each
        // tile of outputs) and on its input (one thread an element).
        let linear_back = |list: &mut Builder,
                           gradient: Span,
                           input: Span,
                           name: &str,
                           inputs: usize,
                           outputs: usize| {
            list.launch(
                Kernel::LinearBackwardWeight,
                kernels::weight_gradient_threads(inputs, outputs),
                &[
                    Argument::Floats(gradient),
                    Argument::Floats(input),
                    into(&format!("{name}.weight")),
                    number(inputs),
                    number(outputs),
                ],
            );
            list.launch(
                Kernel::LinearBackwardBias,
                LANES * outputs.div_ceil(BIAS_TILE),
                &[
                    Argument::Floats(gradient),
                    into(&format!("{name}.bias")),
                    number(outputs),
                ],
            );
            let out = list.floats(input.len);
            list.launch(
                Kernel::LinearBackwardInput,
                out.len,
                &[
                    Argument::Floats(gradient),
                    held(&format!("{name}.weight")),
                    Argument::FloatsOut(out),
                    number(inputs),
                    number(outputs),
                ],
            );
            out
        };

        // FORWARD. The batch, the two embeddings, then the blocks.
        list.launch(
            Kernel::TakeWindows,
            rows,
            &[
                Argument::Words(tokens),
                Argument::Batch,
                Argument::WordsOut(read),
                Argument::WordsOut(following),
                number(context),
            ],
        );
        let embedded = list.floats(rows * width);
        list.launch(
            Kernel::EmbedForward,
            embedded.len,
            &[
                Argument::Words(read),
                held("tokens.weight"),
                held("places.weight"),
                Argument::FloatsOut(embedded),
                number(width),
                number(context),
            ],
        );
        let (mut stream, embedded_mask) = list.dropped(embedded, keep);
        let mut blocks = Vec::new();
        for block in 0..sizes.layers {
            let named = |part: &str| format!("blocks.{block}.{part}");
            let attention_norm = norm(&mut list, stream, &named("attention_norm"));
            let qkv = linear(
                &mut list,
                attention_norm.out,
                &named("attention"),
                width,
                3 * width,
            );
            let weights = list.floats(lines * context);
            // One warp a line of weights.
            list.launch(
                Kernel::AttentionForwardWeights,
                LANES * lines,
                &[
                    Argument::Floats(qkv),
                    Argument::FloatsOut(weights),
                    number(heads),
                    number(context),
                    number(width),
                ],
            );
            let (weights_read, weights_mask) = list.dropped(weights, keep);
            let seen = list.floats(rows * width);
            list.launch(
                Kernel::AttentionForwardMix,
                seen.len,
                &[
                    Argument::Floats(weights_read),
                    Argument::Floats(qkv),
                    Argument::FloatsOut(seen),
                    number(heads),
                    number(context),
                    number(width),
                ],
            );
            let projected = linear(&mut list, seen, &named("attention_out"), width, width);
            let (projected, projected_mask) = list.dropped(projected, keep);
            let middle = list.add(stream, projected);
            let network_norm = norm(&mut list, middle, &named("network_norm"));
            let hidden = linear(
                &mut list,
                network_norm.out,
                &named("network"),
                width,
                4 * width,
            );
            let active = list.floats(hidden.len);
            list.launch(
                Kernel::GeluForward,
                active.len,
                &[Argument::Floats(hidden), Argument::FloatsOut(active)],
            );
            let back = linear(&mut list, active, &named("network_out"), 4 * width, width);
            let (back, back_mask) = list.dropped(back, keep);
            stream = list.add(middle, back);
            blocks.push(Block {
                attention_norm,
                qkv,
                weights,
                weights_mask,
                weights_read,
                seen,
                projected_mask,
                network_norm,
                hidden,
                active,
                back_mask,
            });
        }

        // The last LayerNorm, the scores of every token by the table that also reads tokens (no bias), the loss
        // of each row and the gradient of the mean loss on the scores.
        let last_norm = norm(&mut list, stream, "norm");
        let scores = list.floats(rows * vocabulary);
        list.launch(
            Kernel::LinearForward,
            kernels::forward_product_threads(rows, vocabulary),
            &[
                Argument::Floats(last_norm.out),
                held("tokens.weight"),
                Argument::NoFloats,
                Argument::FloatsOut(scores),
                number(width),
                number(vocabulary),
            ],
        );
        let loss = list.floats(rows);
        let scores_gradient = list.floats(scores.len);
        list.launch(
            Kernel::SoftmaxCrossEntropy,
            rows,
            &[
                Argument::Floats(scores),
                Argument::Words(following),
                Argument::FloatsOut(loss),
                Argument::FloatsOut(scores_gradient),
                number(vocabulary),
            ],
        );
        let forward = list.launches.len();

        // BACKWARD. The token table is used twice: its gradient through the scores waits for the one through the
        // embedding.
        let scoring_gradient = list.floats(vocabulary * width);
        list.launch(
            Kernel::LinearBackwardWeight,
            kernels::weight_gradient_threads(width, vocabulary),
            &[
                Argument::Floats(scores_gradient),
                Argument::Floats(last_norm.out),
                Argument::FloatsOut(scoring_gradient),
                number(width),
                number(vocabulary),
            ],
        );
        let gradient = list.floats(rows * width);
        list.launch(
            Kernel::LinearBackwardInput,
            gradient.len,
            &[
                Argument::Floats(scores_gradient),
                held("tokens.weight"),
                Argument::FloatsOut(gradient),
                number(width),
                number(vocabulary),
            ],
        );
        let mut gradient = norm_back(&mut list, gradient, last_norm, "norm");
        for (block, stored) in blocks.iter().enumerate().rev() {
            let named = |part: &str| format!("blocks.{block}.{part}");
            // The network's branch: stream = middle + dropped(network_out(gelu(network(norm(middle))))).
            let branch = list.undropped(gradient, stored.back_mask);
            let branch = linear_back(
                &mut list,
                branch,
                stored.active,
                &named("network_out"),
                4 * width,
                width,
            );
            let hidden_gradient = list.floats(branch.len);
            list.launch(
                Kernel::GeluBackward,
                branch.len,
                &[
                    Argument::Floats(branch),
                    Argument::Floats(stored.hidden),
                    Argument::FloatsOut(hidden_gradient),
                ],
            );
            let branch = linear_back(
                &mut list,
                hidden_gradient,
                stored.network_norm.out,
                &named("network"),
                width,
                4 * width,
            );
            let branch = norm_back(
                &mut list,
                branch,
                stored.network_norm,
                &named("network_norm"),
            );
            let middle = list.add(gradient, branch);
            // The attention's branch: middle = stream + dropped(attention_out(mix(dropped(weights(qkv)), qkv))).
            let branch = list.undropped(middle, stored.projected_mask);
            let seen_gradient = linear_back(
                &mut list,
                branch,
                stored.seen,
                &named("attention_out"),
                width,
                width,
            );
            let weights_gradient = list.floats(lines * context);
            list.launch(
                Kernel::AttentionBackwardWeights,
                weights_gradient.len,
                &[
                    Argument::Floats(seen_gradient),
                    Argument::Floats(stored.qkv),
                    Argument::FloatsOut(weights_gradient),
                    number(heads),
                    number(context),
                    number(width),
                ],
            );
            let weights_gradient = list.undropped(weights_gradient, stored.weights_mask);
            let scores_gradient = list.floats(lines * context);
            list.launch(
                Kernel::AttentionBackwardSoftmax,
                lines,
                &[
                    Argument::Floats(weights_gradient),
                    Argument::Floats(stored.weights),
                    Argument::FloatsOut(scores_gradient),
                    number(context),
                ],
            );
            let qkv_gradient = list.floats(stored.qkv.len);
            list.launch(
                Kernel::AttentionBackwardQkv,
                qkv_gradient.len,
                &[
                    Argument::Floats(scores_gradient),
                    Argument::Floats(stored.weights_read),
                    Argument::Floats(seen_gradient),
                    Argument::Floats(stored.qkv),
                    Argument::FloatsOut(qkv_gradient),
                    number(heads),
                    number(context),
                    number(width),
                ],
            );
            let branch = linear_back(
                &mut list,
                qkv_gradient,
                stored.attention_norm.out,
                &named("attention"),
                width,
                3 * width,
            );
            let branch = norm_back(
                &mut list,
                branch,
                stored.attention_norm,
                &named("attention_norm"),
            );
            gradient = list.add(middle, branch);
        }
        let gradient = list.undropped(gradient, embedded_mask);
        let reading_gradient = list.floats(vocabulary * width);
        list.launch(
            Kernel::EmbedBackwardTokens,
            reading_gradient.len,
            &[
                Argument::Floats(gradient),
                Argument::Words(read),
                Argument::FloatsOut(reading_gradient),
                number(width),
            ],
        );
        list.add_into(
            scoring_gradient,
            reading_gradient,
            part(gradients, "tokens.weight"),
        );
        list.launch(
            Kernel::EmbedBackwardPlaces,
            context * width,
            &[
                Argument::Floats(gradient),
                into("places.weight"),
                number(width),
                number(context),
            ],
        );

        // THE OPTIMIZER: one launch steps every parameter.
        list.launch(
            Kernel::AdamwStep,
            layout.elements,
            &[
                Argument::FloatsUpdated(parameters),
                Argument::Floats(gradients),
                Argument::FloatsUpdated(first),
                Argument::FloatsUpdated(second),
                Argument::Shrink,
                Argument::F32(moments.beta_one),
                Argument::F32(moments.beta_two),
                Argument::Stride,
                Argument::Root,
                Argument::F32(moments.epsilon),
            ],
        );

        Plan {
            sizes: sizes.clone(),
            floats: list.floats,
            words: list.words,
            launches: list.launches,
            forward,
            parameters: parameters.buffer,
            gradients: gradients.buffer,
            first: first.buffer,
            second: second.buffer,
            loss: loss.buffer,
            tokens: tokens.buffer,
            starts: starts.buffer,
            layout,
        }
    }

    /// The same list with remade forms in their kernels' places: every launch of a form's kernel asks for the
    /// threads the form takes ([`Remade::threads`]). Nothing else of the list changes: the launches, their order,
    /// their arguments and the buffers are the step's own.
    pub fn with(mut self, remade: &[Remade]) -> Plan {
        for launch in &mut self.launches {
            let Some(form) = remade.iter().find(|form| form.kernel() == launch.kernel) else {
                continue;
            };
            let numbers: Vec<usize> = launch
                .arguments
                .iter()
                .filter_map(|argument| match argument {
                    Argument::U32(number) => Some(*number as usize),
                    _ => None,
                })
                .collect();
            launch.threads = form.threads(launch.threads, &numbers);
        }
        self
    }

    /// The kernels the step launches, each once, in the order of their first launch.
    pub fn kernels(&self) -> Vec<Kernel> {
        let mut kernels = Vec::new();
        for launch in &self.launches {
            if !kernels.contains(&launch.kernel) {
                kernels.push(launch.kernel);
            }
        }
        kernels
    }

    /// The moment of a step whose batch is the `batch`-th of the buffer of starts.
    pub fn moment(&self, batch: usize, seed: u64, step: u64, numbers: [f32; 3]) -> Moment {
        Moment {
            batch: Span {
                buffer: self.starts,
                first: batch * self.sizes.batch,
                len: self.sizes.batch,
            },
            seed,
            step,
            shrink: numbers[0],
            stride: numbers[1],
            root: numbers[2],
        }
    }
}
