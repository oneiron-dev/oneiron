//! A sandbox is a pack body, not a caller program. Only the Gate drives the
//! runner. A guest can return bytes or ask for an ordinary nested act.

use super::GateCalls;
use crate::types::ReadState;
use crate::verbs::PinnedSource;
use core_base::register::{Name, Refusal};
use core_pack_api::runner::{self, ImportAnswer, RunnerResume, RunnerStart, RunnerStep};
use core_pack_api::{ActInput, Answer, ContentHash, CoreCalls, PortCall, VerbDecl};

// A pack start must be distinguishable from every Code Mode text input, including
// JSON that looks like a call. The tag cannot start UTF-8. It conveys no authority.
const PACK_INPUT: u8 = 0xff;

/// Read the Gate's verb and arguments at the host's JS fence. Ordinary snippets use text.
pub fn sandboxed_input(input: &[u8]) -> Option<(Name, &[u8])> {
    postcard::from_bytes(input.strip_prefix(&[PACK_INPUT])?).ok()
}

impl GateCalls<'_> {
    pub(crate) fn run_sandboxed(
        &self,
        read: &ReadState,
        verb: &VerbDecl,
        code: ContentHash,
        input: &[u8],
    ) -> Result<Answer, Refusal> {
        // Only bytes held by a row at this act's snapshot, never an unbound staged part.
        let source = PinnedSource::load(code, |hash| {
            self.gate.borrow().store.blob_at(&read.snapshot, hash)
        })?;
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| {
            Refusal::new(
                core_pack::words::INPUT_FRAME,
                "a sandboxed verb needs the act's input frame",
            )
        })?;
        let data = postcard::to_allocvec(&(PACK_INPUT, &verb.name, frame.args.as_slice()))
            .expect("a tag, name and bytes encode");
        let imports = read.verbs.sandbox_imports(&self.pack, code, verb)?;
        let start = RunnerStart::new(
            source.stage(self)?,
            data,
            runner::FENCE_JS_IN_PROGRAM,
            imports,
        );
        let (mut step, mut trap) = self.sandbox_step(runner::START, &start.encode())?;
        loop {
            match step {
                RunnerStep::Done { output } => {
                    return Ok(Answer {
                        output,
                        ..Answer::default()
                    });
                }
                RunnerStep::Trapped { word } => {
                    let mut why = format!("the sandboxed body of {} stopped", verb.name);
                    if let Some(detail) = trap.map(runner::TrapText::into_bytes)
                        && !detail.is_empty()
                    {
                        why.push_str(": ");
                        why.push_str(&String::from_utf8_lossy(&detail));
                    }
                    return Err(Refusal::new(word, why));
                }
                RunnerStep::OutOfBudget { setting } => {
                    return Err(Refusal::new(
                        setting,
                        format!("the sandboxed body of {} ran out of budget", verb.name),
                    ));
                }
                RunnerStep::Import {
                    instance,
                    step: number,
                    import,
                    args,
                } => {
                    // The port checks membership and replay. Frame only arguments: the
                    // guest cannot supply an actor, grant, check-in or different place.
                    let place = read
                        .tables
                        .verbs
                        .get(&import)
                        .filter(|v| v.decl.place == core_pack_api::PlaceFrom::Input)
                        .map(|_| self.place);
                    let frame = ActInput {
                        place,
                        args,
                        ..ActInput::default()
                    };
                    let inner = self.call_verb(&import, &frame.encode());
                    let import_answer = match ImportAnswer::from_inner_call(inner) {
                        Ok(answer) => answer,
                        Err(held) => return Ok(Answer::waiting_on(held)),
                    };
                    let resume = RunnerResume {
                        instance,
                        step: number,
                        import_answer,
                    };
                    (step, trap) = self.sandbox_step(runner::RESUME, &resume.encode())?;
                }
            }
        }
    }

    fn sandbox_step(
        &self,
        operation: Name,
        request: &[u8],
    ) -> Result<(RunnerStep, Option<runner::TrapText>), Refusal> {
        let call = PortCall::new(runner::PORT, operation);
        let (answer, trap) = runner::with_trap_text(|| self.call_port(&call, request, None));
        let step = RunnerStep::read(&answer.answered()?).ok_or_else(|| {
            Refusal::new(
                crate::words::INPUT_UNREADABLE,
                "unreadable sandbox runner step",
            )
        })?;
        Ok((step, trap))
    }
}
