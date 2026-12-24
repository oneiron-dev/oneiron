//! A pack's own body with one step of a test's in front of it: for a race between two calls that read the same state,
//! for a row that no verb of this build writes, and for a view that is watched.
//!
//! ```text
//! let steps = Steps::default();
//! let build = Build::default().with_pack(declaration(), Steered::new(body(), steps.clone()));
//! let kept = steps.keep_aside(verbs::TAKE);      // the next take is read and refused, uncommitted
//! ```
//!
//! The Gate judges what a step answers as it judges every answer of the pack's: a step can NOT write a row of another
//! pack, nor commit over a row its own call did not read.

use core_pack_api::MadeOn;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::DocumentId;
use core_pack_api::layout::DocumentCut;
use core_pack_api::leave::WindowCodec;
use core_pack_api::outside::{duplex, named};
use core_pack_api::rows::store::{RowIndex, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, HookPoint, LookUpVerdict,
    Pin, TestRun,
};
use std::sync::{Arc, Mutex, PoisonError};

/// The word a call that is kept aside is refused with.
pub const KEPT_ASIDE: Name = Name::new("proofs.kept_aside");

/// One call of the body, as the Gate makes it.
pub struct SteeredCall<'a> {
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
    name: &'a Name,
    input: &'a [u8],
    body: &'a dyn CompiledBody,
}

impl SteeredCall<'_> {
    /// What the pack's own body answers.
    pub fn answer(&self) -> Result<Answer, Refusal> {
        self.answer_over(self.view)
    }

    /// The same, when it reads `view`.
    pub fn answer_over(&self, view: &dyn View) -> Result<Answer, Refusal> {
        self.body
            .call(self.name, self.cx, view, self.input, self.core)
    }
}

type Step = Box<dyn FnOnce(SteeredCall<'_>) -> Result<Answer, Refusal> + Send>;

/// The step that waits for the next call of a verb: one at a time.
#[derive(Clone, Default)]
pub struct Steps(Arc<Mutex<Option<(Name, Step)>>>);

impl Steps {
    /// The next call of `verb` is answered by `step` instead of the body alone.
    pub fn next(
        &self,
        verb: Name,
        step: impl FnOnce(SteeredCall<'_>) -> Result<Answer, Refusal> + Send + 'static,
    ) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((verb, Box::new(step)));
    }

    /// The next call of `verb` makes in its one act what the body makes of each of `frames` (frames of that verb,
    /// [`crate::frame`]), each read on the call's view: their batches joined, the last one's answer kept. Many acts of
    /// a verb in one commit, each as the body makes it: a vault of many rows in seconds.
    pub fn joining(&self, verb: Name, frames: Vec<Vec<u8>>) {
        self.next(verb, move |call| {
            let each = |made: Answer, frame: &Vec<u8>| -> Result<Answer, Refusal> {
                let one = call
                    .body
                    .call(call.name, call.cx, call.view, frame, call.core)?;
                let batch = made.batch.and(one.batch);
                Ok(Answer { batch, ..one })
            };
            frames.iter().try_fold(Answer::default(), each)
        });
    }

    /// The next call of `verb` is read now and kept aside, uncommitted: it is refused with [`KEPT_ASIDE`], and
    /// [`Aside::commit`] commits it later as it was read.
    pub fn keep_aside(&self, verb: Name) -> Aside {
        let kept = Aside {
            answer: Arc::default(),
            verb: verb.clone(),
            steps: self.clone(),
        };
        let keep = kept.answer.clone();
        self.next(verb, move |call| {
            *keep.lock().unwrap_or_else(PoisonError::into_inner) = Some(call.answer()?);
            Err(Refusal::new(KEPT_ASIDE, "this call is kept aside"))
        });
        kept
    }
}

/// A call kept aside by [`Steps::keep_aside`].
pub struct Aside {
    answer: Arc<Mutex<Option<Answer>>>,
    verb: Name,
    steps: Steps,
}

impl Aside {
    /// The next call of the same verb commits what was read when this one was kept.
    pub fn commit(self) {
        let answer = self
            .answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .expect("a call was kept aside");
        self.steps.next(self.verb, move |call| {
            // The Gate holds a commit to what its own call read.
            let _ = call.answer();
            Ok(answer)
        });
    }
}

/// A pack's body that takes its [`Steps`] first.
pub struct Steered {
    pin: Pin,
    body: Arc<dyn CompiledBody + Send + Sync>,
    steps: Steps,
    /// The files this build holds of the pack, where they are not the body's own.
    files: Option<Vec<(&'static str, &'static [u8])>>,
    /// False for the body as a build before its pack's indexes ([`Steered::keeping_no_index`]).
    indexes: bool,
}

impl Steered {
    pub fn new(body: impl CompiledBody + Send + Sync + 'static, steps: Steps) -> Steered {
        Steered::pinned(body.pin(), body, steps)
    }

    /// The body under the pin of another declaration: an earlier version of the pack.
    pub fn pinned(
        pin: Pin,
        body: impl CompiledBody + Send + Sync + 'static,
        steps: Steps,
    ) -> Steered {
        Steered {
            pin,
            body: Arc::new(body),
            steps,
            files: None,
            indexes: true,
        }
    }

    /// A body a build holds already, under the pin of an earlier declaration (`Build::linked_before`).
    pub(crate) fn of_a_build(pin: Pin, body: Arc<dyn CompiledBody + Send + Sync>) -> Steered {
        let steps = Steps::default();
        Steered {
            pin,
            body,
            steps,
            files: None,
            indexes: true,
        }
    }

    /// The same body as a build before its pack's indexes: it names none (`CompiledBody::row_indexes`), so the Store
    /// keeps none of its tables and its reads scan them, as they did before.
    pub fn keeping_no_index(self) -> Steered {
        Steered {
            indexes: false,
            ..self
        }
    }

    /// The same body in a build that holds these files of the pack and no other: those of an earlier version, or none.
    pub fn shipping(self, files: Vec<(&'static str, &'static [u8])>) -> Steered {
        Steered {
            files: Some(files),
            ..self
        }
    }
}

impl CompiledBody for Steered {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let step = self
            .steps
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take_if(|(verb, _)| verb == name);
        let call = SteeredCall {
            cx,
            view,
            core,
            name,
            input,
            body: &*self.body,
        };
        match step {
            Some((_, step)) => step(call),
            None => call.answer(),
        }
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        self.body.select_power(name, cx, view, input, pick)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.body.hook(hook, cx, view, point)
    }

    fn budget_progress(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.body.budget_progress(hook, cx, view, point)
    }

    fn test_run(&self) -> TestRun {
        self.body.test_run()
    }

    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        self.body.read_look_up(operation, answer)
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.body.reads_input(verb, input)
    }

    fn named_reader(&self, frame: &named::Frame) -> Option<Box<dyn named::Reader>> {
        self.body.named_reader(frame)
    }

    fn session_step(&self, input: duplex::StepInput<'_>) -> Result<duplex::StepOutput, Refusal> {
        self.body.session_step(input)
    }

    fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
        self.files
            .clone()
            .unwrap_or_else(|| self.body.shipped_files())
    }

    fn settles_update(&self, line: DocumentId, at: &DocumentCut) -> Option<(Name, Vec<u8>)> {
        self.body.settles_update(line, at)
    }

    fn made_on(&self, verb: &Name, args: &[u8]) -> Option<MadeOn> {
        self.body.made_on(verb, args)
    }

    fn words_of(&self, view: &dyn View, kept: Id) -> Vec<RowKey> {
        self.body.words_of(view, kept)
    }

    fn window_codec(&self) -> Option<&dyn WindowCodec> {
        self.body.window_codec()
    }

    fn row_indexes(&self) -> Vec<RowIndex> {
        if self.indexes {
            self.body.row_indexes()
        } else {
            Vec::new()
        }
    }
}
