//! The kernels of the step, by name. A kernel is one small entry of the tree's one kernel crate
//! (`components/cuda-kernels/src/bin/<name>.rs`), kept built as `built/<name>.rust.sm_89.ptx`; its plain CPU
//! reference is the function of the same name in [`crate::reference`]. None of them is a whole layer.
//!
//! Eight of them are their SECOND forms, each kept by a triple on a card (card runs 63e and 63s of 25 Dec 2026):
//! six share a sum out over the lanes of a warp and are launched in whole warps ([`LANES`] and the three tiles
//! below), `linear_forward` gives a thread one output for eight rows ([`FORWARD_ROWS`]), and
//! `linear_backward_input` takes its first form's launch.
//!
//! And the REMADE FORMS that are still candidates ([`Remade`]): each in its kernel's place only where a run names
//! it. None stands now.

/// One kernel of the step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kernel {
    TakeWindows,
    EmbedForward,
    EmbedBackwardTokens,
    EmbedBackwardPlaces,
    DropoutForward,
    Multiply,
    Add,
    LayerNormForward,
    LayerNormBackwardInput,
    LayerNormBackwardParameters,
    LinearForward,
    LinearBackwardInput,
    LinearBackwardWeight,
    LinearBackwardBias,
    AttentionForwardWeights,
    AttentionForwardMix,
    AttentionBackwardWeights,
    AttentionBackwardSoftmax,
    AttentionBackwardQkv,
    GeluForward,
    GeluBackward,
    SoftmaxCrossEntropy,
    AdamwStep,
}

/// Which way a kernel, or one of its outputs, runs in the step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Direction {
    Forward,
    Backward,
}

impl Direction {
    pub fn word(self) -> &'static str {
        match self {
            Direction::Forward => "forward",
            Direction::Backward => "backward",
        }
    }
}

/// One parameter of a kernel, as the host hands it over. A slice is two words of the launch (its start and its
/// number of elements); a number is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A slice of f32 the kernel reads.
    Floats,
    /// A slice of f32 the kernel stores every element of, reading none: an output of that direction.
    FloatsOut(Direction),
    /// A slice of f32 the kernel reads and stores in place (the optimizer's state).
    FloatsUpdated,
    /// A slice of u32 the kernel reads.
    Words,
    /// A slice of u32 the kernel stores every element of.
    WordsOut,
    U32,
    F32,
}

impl Kind {
    /// The types the kernel's PTX declares for this parameter, in order.
    pub fn declared(self) -> &'static [&'static str] {
        match self {
            Kind::U32 => &[".u32"],
            Kind::F32 => &[".f32"],
            _ => &[".u64", ".u64"],
        }
    }
}

use Direction::{Backward, Forward};
use Kind::{F32, Floats, FloatsOut, FloatsUpdated, U32, Words, WordsOut};

impl Kernel {
    /// Every kernel of the step.
    pub const ALL: [Kernel; 23] = [
        Kernel::TakeWindows,
        Kernel::EmbedForward,
        Kernel::EmbedBackwardTokens,
        Kernel::EmbedBackwardPlaces,
        Kernel::DropoutForward,
        Kernel::Multiply,
        Kernel::Add,
        Kernel::LayerNormForward,
        Kernel::LayerNormBackwardInput,
        Kernel::LayerNormBackwardParameters,
        Kernel::LinearForward,
        Kernel::LinearBackwardInput,
        Kernel::LinearBackwardWeight,
        Kernel::LinearBackwardBias,
        Kernel::AttentionForwardWeights,
        Kernel::AttentionForwardMix,
        Kernel::AttentionBackwardWeights,
        Kernel::AttentionBackwardSoftmax,
        Kernel::AttentionBackwardQkv,
        Kernel::GeluForward,
        Kernel::GeluBackward,
        Kernel::SoftmaxCrossEntropy,
        Kernel::AdamwStep,
    ];

    /// The kernel's entry in its built module, and the stem of its files in the kernel crate.
    pub fn name(self) -> &'static str {
        match self {
            Kernel::TakeWindows => "take_windows",
            Kernel::EmbedForward => "embed_forward",
            Kernel::EmbedBackwardTokens => "embed_backward_tokens",
            Kernel::EmbedBackwardPlaces => "embed_backward_places",
            Kernel::DropoutForward => "dropout_forward",
            Kernel::Multiply => "multiply",
            Kernel::Add => "add",
            Kernel::LayerNormForward => "layer_norm_forward",
            Kernel::LayerNormBackwardInput => "layer_norm_backward_input",
            Kernel::LayerNormBackwardParameters => "layer_norm_backward_parameters",
            Kernel::LinearForward => "linear_forward",
            Kernel::LinearBackwardInput => "linear_backward_input",
            Kernel::LinearBackwardWeight => "linear_backward_weight",
            Kernel::LinearBackwardBias => "linear_backward_bias",
            Kernel::AttentionForwardWeights => "attention_forward_weights",
            Kernel::AttentionForwardMix => "attention_forward_mix",
            Kernel::AttentionBackwardWeights => "attention_backward_weights",
            Kernel::AttentionBackwardSoftmax => "attention_backward_softmax",
            Kernel::AttentionBackwardQkv => "attention_backward_qkv",
            Kernel::GeluForward => "gelu_forward",
            Kernel::GeluBackward => "gelu_backward",
            Kernel::SoftmaxCrossEntropy => "softmax_cross_entropy",
            Kernel::AdamwStep => "adamw_step",
        }
    }

    /// The kernel of that name.
    pub fn named(name: &str) -> Option<Kernel> {
        Kernel::ALL.into_iter().find(|kernel| kernel.name() == name)
    }

    /// The kernel's file among the kept built forms: `<name>.rust.sm_89.ptx`.
    pub fn kept_file(self) -> String {
        format!("{}.rust.sm_89.ptx", self.name())
    }

    /// The kernel's parameters, in the order of its entry. `softmax_cross_entropy` runs both ways in one launch:
    /// the loss of each row forward, the gradient of the mean loss on the scores backward.
    pub fn parameters(self) -> &'static [Kind] {
        match self {
            // tokens, starts, read, following, context
            Kernel::TakeWindows => &[Words, Words, WordsOut, WordsOut, U32],
            // read, tokens, places, out, width, context
            Kernel::EmbedForward => &[Words, Floats, Floats, FloatsOut(Forward), U32, U32],
            // gradient, read, out, width
            Kernel::EmbedBackwardTokens => &[Floats, Words, FloatsOut(Backward), U32],
            // gradient, out, width, context
            Kernel::EmbedBackwardPlaces => &[Floats, FloatsOut(Backward), U32, U32],
            // input, mask, out, key, keep
            Kernel::DropoutForward => &[Floats, FloatsOut(Forward), FloatsOut(Forward), U32, F32],
            // left, right, out
            Kernel::Multiply => &[Floats, Floats, FloatsOut(Backward)],
            Kernel::Add => &[Floats, Floats, FloatsOut(Forward)],
            // input, gain, bias, out, normed, spread, width
            Kernel::LayerNormForward => &[
                Floats,
                Floats,
                Floats,
                FloatsOut(Forward),
                FloatsOut(Forward),
                FloatsOut(Forward),
                U32,
            ],
            // gradient, normed, spread, gain, out, width
            Kernel::LayerNormBackwardInput => {
                &[Floats, Floats, Floats, Floats, FloatsOut(Backward), U32]
            }
            // gradient, normed, gain_out, bias_out, width
            Kernel::LayerNormBackwardParameters => &[
                Floats,
                Floats,
                FloatsOut(Backward),
                FloatsOut(Backward),
                U32,
            ],
            // input, weight, bias, out, inputs, outputs
            Kernel::LinearForward => &[Floats, Floats, Floats, FloatsOut(Forward), U32, U32],
            // gradient, weight, out, inputs, outputs
            Kernel::LinearBackwardInput => &[Floats, Floats, FloatsOut(Backward), U32, U32],
            // gradient, input, out, inputs, outputs
            Kernel::LinearBackwardWeight => &[Floats, Floats, FloatsOut(Backward), U32, U32],
            // gradient, out, outputs
            Kernel::LinearBackwardBias => &[Floats, FloatsOut(Backward), U32],
            // qkv, out, heads, context, width
            Kernel::AttentionForwardWeights => &[Floats, FloatsOut(Forward), U32, U32, U32],
            // weights, qkv, out, heads, context, width
            Kernel::AttentionForwardMix => &[Floats, Floats, FloatsOut(Forward), U32, U32, U32],
            // gradient, qkv, out, heads, context, width
            Kernel::AttentionBackwardWeights => {
                &[Floats, Floats, FloatsOut(Backward), U32, U32, U32]
            }
            // gradient, weights, out, context
            Kernel::AttentionBackwardSoftmax => &[Floats, Floats, FloatsOut(Backward), U32],
            // scores_gradient, weights, gradient, qkv, out, heads, context, width
            Kernel::AttentionBackwardQkv => &[
                Floats,
                Floats,
                Floats,
                Floats,
                FloatsOut(Backward),
                U32,
                U32,
                U32,
            ],
            // input, out
            Kernel::GeluForward => &[Floats, FloatsOut(Forward)],
            // gradient, input, out
            Kernel::GeluBackward => &[Floats, Floats, FloatsOut(Backward)],
            // scores, following, loss, gradient, vocabulary
            Kernel::SoftmaxCrossEntropy => {
                &[Floats, Words, FloatsOut(Forward), FloatsOut(Backward), U32]
            }
            // parameters, gradients, first, second, shrink, beta_one, beta_two, stride, root, epsilon
            Kernel::AdamwStep => &[
                FloatsUpdated,
                Floats,
                FloatsUpdated,
                FloatsUpdated,
                F32,
                F32,
                F32,
                F32,
                F32,
                F32,
            ],
        }
    }

    /// The ways the kernel runs: the directions of what it stores. The optimizer's update counts as forward.
    pub fn directions(self) -> Vec<Direction> {
        let mut ways: Vec<Direction> = self
            .parameters()
            .iter()
            .filter_map(|kind| match kind {
                FloatsOut(way) => Some(*way),
                WordsOut | FloatsUpdated => Some(Forward),
                _ => None,
            })
            .collect();
        ways.sort();
        ways.dedup();
        ways
    }

    /// The types the kernel's PTX declares for its parameters, in order.
    pub fn declared(self) -> Vec<&'static str> {
        self.parameters()
            .iter()
            .flat_map(|kind| kind.declared().iter().copied())
            .collect()
    }
}

/// The lanes of a warp. A kernel that shares a sum out over them is launched in whole warps: one warp for each
/// line of attention weights (`attention_forward_weights`), for each row of a LayerNorm (`layer_norm_forward`,
/// `layer_norm_backward_input`), and for each tile of the three kernels below. The kernels' sources count the same.
pub const LANES: usize = 32;
/// The edge of a warp's tile in `linear_backward_weight`: 4 outputs by 4 inputs.
pub const WEIGHT_TILE: usize = 4;
/// The outputs a warp takes in `linear_backward_bias`.
pub const BIAS_TILE: usize = 8;
/// The columns a warp takes in `layer_norm_backward_parameters`.
pub const NORM_TILE: usize = 4;

/// The threads `linear_backward_weight` is launched with: a warp for each tile of the weight.
pub fn weight_gradient_threads(inputs: usize, outputs: usize) -> usize {
    LANES * outputs.div_ceil(WEIGHT_TILE) * inputs.div_ceil(WEIGHT_TILE)
}

/// The rows a thread of `linear_forward` takes: it stores one output for each of them.
pub const FORWARD_ROWS: usize = 8;

/// The threads `linear_forward` is launched with: one for each output of each 8 rows of what it stores.
pub fn forward_product_threads(rows: usize, outputs: usize) -> usize {
    rows.div_ceil(FORWARD_ROWS) * outputs
}

/// A REMADE FORM of one kernel of the step: the same entry and the same parameters, and the same numbers within the
/// kernel's stated tolerance, made to take less of the step's time (the profile names what carries it).
///
/// Each is a CANDIDATE. The step launches the kernel as it stands until a triple on a card (its parent, the
/// candidate, its parent again, back to back, the card alone: `proof/on_a_card.sh candidate <name>`) shows a gain
/// larger than the noise; `--remade <names>` puts the forms named in their kernels' places for one run. A form's
/// source is `components/cuda-kernels/src/bin/<name>.rs` and says how it works. A form that is kept moves into its
/// kernel's file and leaves this list; one that is put back leaves the tree.
///
/// NONE STANDS NOW: the list is empty. Eleven were judged on a card (card runs 63e and 63s of 25 Dec 2026): eight
/// were kept and are their kernels, three were put back (the recipe's SKILL.md has each verdict). The next
/// candidate joins as a case of this type: its name, its kernel and the threads its launch asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remade {}

impl Remade {
    /// Every remade form, the kernel that carries most of the step's time first (by the profile).
    pub const ALL: [Remade; 0] = [];

    /// The form's name: a candidate of the card proof, and the stem of its files in the kernel crate.
    pub fn name(self) -> &'static str {
        match self {}
    }

    /// The kernel the form takes the place of: its entry is that kernel's, with that kernel's parameters.
    pub fn kernel(self) -> Kernel {
        match self {}
    }

    /// The form's kept file, in the folder of the kept built kernels: `<name>.candidate.sm_89.ptx`.
    pub fn kept_file(self) -> String {
        format!("{}.candidate.sm_89.ptx", self.name())
    }

    /// Whether the form's blocks hold a tile in shared memory (static: its module declares it, and the launch asks
    /// for none). No kernel of the step does.
    pub fn shared_memory(self) -> bool {
        match self {}
    }

    /// The threads a launch of the form asks for. `standing` is what the kernel's own launch asks for and
    /// `numbers` the launch's whole numbers in the order of the kernel's parameters. The form's source counts the
    /// same tiles.
    pub fn threads(self, _standing: usize, _numbers: &[usize]) -> usize {
        match self {}
    }

    /// The form of that name.
    pub fn named(name: &str) -> Option<Remade> {
        Remade::ALL.into_iter().find(|remade| remade.name() == name)
    }

    /// The forms `names` asks for, by their names with commas between (none for an empty text). A name that is no
    /// form's is refused. Of two forms of one kernel the one named later stands, in the earlier one's place.
    pub fn stack(names: &str) -> Result<Vec<Remade>, String> {
        let mut stack: Vec<Remade> = Vec::new();
        for name in names.split(',').filter(|name| !name.is_empty()) {
            let remade = Remade::named(name).ok_or_else(|| {
                let known: Vec<&str> = Remade::ALL.iter().map(|remade| remade.name()).collect();
                if known.is_empty() {
                    format!("{name} is no remade form of a kernel: no candidate stands now")
                } else {
                    format!(
                        "{name} is no remade form of a kernel: they are {}",
                        known.join(", ")
                    )
                }
            })?;
            match stack
                .iter_mut()
                .find(|known| known.kernel() == remade.kernel())
            {
                Some(known) => *known = remade,
                None => stack.push(remade),
            }
        }
        Ok(stack)
    }
}
