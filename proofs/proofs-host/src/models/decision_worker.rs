//! A device worker that computes: a program that loads small models by handle and evaluates them, started by the host's
//! real supervisor behind its real fence. A model is one weight, the last four bytes of its file as F32, and says yes
//! to a row `{"x":<number>}` when the weight times the number is more than one half. The same file answers the same
//! text the same way each time.
//!
//! It speaks as the recorded worker does (`wire_01_hello` to `wire_08_model_unload_and_list`): what it writes has the
//! keys of those frames in their order, and it refuses a request or a region that is not, byte for byte, the recorded
//! one with the host's own values in it, or that is not the same for every model.
//!
//! ```text
//! let worker = DecisionWorker::new(Refuses::Nothing);
//! let evaluator = DeviceEvaluator::new(worker.launcher(), worker.runtime(), worker.settings());
//! ```

use super::recorded_worker::compiled;
use crate::a_folder;
use crate::program::script;
use core_pack_api::ContentHash;
use host_node::child::PinnedBuild;
use host_node::child::native::NativeSupervisor;
use host_node::local_models::{PoolSettings, RuntimePins, VerifiedRuntime};
use std::sync::{Arc, OnceLock};
use tempfile::TempDir;

/// The words of its answers, each one id, and the id an answer ends on.
pub const NO: (&str, u32) = ("no", 3);
pub const YES: (&str, u32) = ("yes", 4);
pub const END: u32 = 2;

/// What the worker refuses to load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refuses {
    Nothing,
    /// Every model: its kernel is not the one the host was told of.
    Pins,
    /// A second model: one alone fills three quarters of its room.
    Room,
}

pub struct DecisionWorker {
    folder: TempDir,
    refuses: Refuses,
}

/// The program of the worker, compiled once in a test's process.
fn program() -> &'static [u8] {
    static PROGRAM: OnceLock<Vec<u8>> = OnceLock::new();
    PROGRAM.get_or_init(|| compiled("src/models/decision_worker/program.rs"))
}

/// The pins of a runtime with this kernel. Every other one is the same.
fn pins(kernel: &str) -> RuntimePins {
    let library = "decision-f32/1";
    RuntimePins {
        runtime: format!("neon-decode/0.1.0/decision/cpu/{library}/kernel-sha256:{kernel}"),
        features: "decision".into(),
        backend: "cpu".into(),
        library_version: library.into(),
        kernel_sha256: kernel.into(),
    }
}

impl DecisionWorker {
    pub fn new(refuses: Refuses) -> DecisionWorker {
        let folder = a_folder();
        let path = script(folder.path(), "worker", "");
        std::fs::write(path, program()).expect("the program is written");
        DecisionWorker { folder, refuses }
    }

    fn build(&self) -> PinnedBuild {
        PinnedBuild {
            hash: ContentHash::of(program()),
            program: self.folder.path().join("worker"),
            args: Vec::new(),
        }
    }

    /// The runtime as the host has it approved.
    pub fn runtime(&self) -> VerifiedRuntime {
        let (build, pins) = (self.build(), pins(&"d0".repeat(32)));
        VerifiedRuntime { build, pins }
    }

    /// What starts the worker. Its program is told the pins it holds itself, and the bytes a model fills.
    pub fn launcher(&self) -> Arc<NativeSupervisor> {
        let holds = match self.refuses {
            Refuses::Pins => pins(&"0d".repeat(32)),
            _ => self.runtime().pins,
        };
        let each = match self.refuses {
            Refuses::Room => self.settings().memory_bytes / 4 * 3,
            _ => 1 << 20,
        };
        let holds = format!(
            r#""runtime":"{}","features":"{}","backend":"{}","library_version":"{}","kernel_sha256":"{}""#,
            holds.runtime,
            holds.features,
            holds.backend,
            holds.library_version,
            holds.kernel_sha256
        );
        let told = PinnedBuild {
            args: vec![holds, each.to_string()],
            ..self.build()
        };
        Arc::new(NativeSupervisor::new(vec![told]))
    }

    pub fn settings(&self) -> PoolSettings {
        PoolSettings {
            run_root: Some(self.folder.path().join("runs")),
            ..PoolSettings::default()
        }
    }
}
