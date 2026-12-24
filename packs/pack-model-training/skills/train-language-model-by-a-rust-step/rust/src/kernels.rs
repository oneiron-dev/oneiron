//! The kernels of the step, by name. A kernel is one small entry of the tree's one kernel crate
//! (`components/cuda-kernels/src/bin/<name>.rs`), kept built as `built/<name>.rust.sm_89.ptx`; its plain CPU
//! reference is the function of the same name in [`crate::reference`]. None of them is a whole layer.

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
