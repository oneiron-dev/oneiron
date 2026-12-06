// PORTED FROM crates/oneiron-agent-runtime/src/code_sandbox/wasmtime_runtime/mod.rs @ fc850abbb26
//! The output a step of the fence inside the program streams, held for the step's answer when its caller keeps no
//! body store, and the typed `step_deadline` stop: a step cut at its deadline is not done and did not fail, and every
//! host call that finished in it took effect (FIX 7665).

use std::collections::BTreeMap;

/// The typed stop a step answers when its time allowance is spent.
pub const STEP_DEADLINE: &str = "step_deadline";
/// Ceiling on the bytes held for one step (Rule 5: the guest chooses them; the old code held them with no bound).
pub const MAX_HELD_OUTPUT_BYTES: usize = 64 * 1024 * 1024;

/// Where one streamed frame goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepStream {
    Console,
    Finish { start: bool },
    Store { start: bool },
    File(String),
}

/// A step's answer: whether it finished, what the caller reads, the console lines beside a finished answer, files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepOutcome {
    pub done: bool,
    pub observation: String,
    pub console: String,
    pub outputs: Vec<(String, Vec<u8>)>,
}

/// The frames of one step, held.
#[derive(Debug, Clone, Default)]
pub struct HeldOutput {
    console: Vec<u8>,
    finish: Vec<u8>,
    files: Vec<(String, Vec<u8>)>,
    file_index: BTreeMap<String, usize>,
    held_bytes: usize,
}

impl HeldOutput {
    /// Holds one frame. A `finish` frame that starts the answer drops the answer held so far.
    ///
    /// # Errors
    /// `store needs a result store` (a stored value is a result of the run; with no store there is nowhere to keep
    /// it); `held step output exceeds 64 MiB`.
    pub fn take(&mut self, target: StepStream, frame: &[u8]) -> Result<(), &'static str> {
        if let StepStream::Finish { start: true } = target {
            self.held_bytes -= self.finish.len();
            self.finish.clear();
        }
        let held = self
            .held_bytes
            .checked_add(frame.len())
            .filter(|held| *held <= MAX_HELD_OUTPUT_BYTES);
        let held = held.ok_or("held step output exceeds 64 MiB")?;
        match target {
            StepStream::Console => self.console.extend_from_slice(frame),
            StepStream::Finish { .. } => self.finish.extend_from_slice(frame),
            StepStream::Store { .. } => return Err("store needs a result store"),
            StepStream::File(path) => match self.file_index.get(&path) {
                Some(&at) => self.files[at].1.extend_from_slice(frame),
                None => {
                    self.file_index.insert(path.clone(), self.files.len());
                    self.files.push((path, frame.to_vec()));
                }
            },
        }
        self.held_bytes = held;
        Ok(())
    }

    /// A step stopped by its deadline: its console lines so far, then the `step_deadline` stop naming its finished
    /// host calls, and its files. Not done, and not a failure.
    ///
    /// # Errors
    /// `streamed observation is not UTF-8`.
    pub fn into_deadline_outcome(
        self,
        finished_calls: &[&str],
    ) -> Result<StepOutcome, &'static str> {
        let mut observation =
            String::from_utf8(self.console).map_err(|_| "streamed observation is not UTF-8")?;
        if !observation.is_empty() && !observation.ends_with('\n') {
            observation.push('\n');
        }
        observation.push_str(&step_deadline_observation(finished_calls));
        Ok(StepOutcome {
            done: false,
            observation,
            console: String::new(),
            outputs: self.files,
        })
    }

    /// The step's answer with what was held: a finished step answers its `finish` text and its console lines ride
    /// beside it (FIX 6885); an unfinished one answers its console lines. What the step answered itself wins.
    ///
    /// # Errors
    /// `streamed observation is not UTF-8`; `streamed console is not UTF-8`.
    pub fn into_outcome(self, mut outcome: StepOutcome) -> Result<StepOutcome, &'static str> {
        let (text, console) = if outcome.done {
            (self.finish, self.console)
        } else {
            (self.console, Vec::new())
        };
        if outcome.observation.is_empty() {
            outcome.observation =
                String::from_utf8(text).map_err(|_| "streamed observation is not UTF-8")?;
        }
        if outcome.console.is_empty() && !console.is_empty() {
            outcome.console =
                String::from_utf8(console).map_err(|_| "streamed console is not UTF-8")?;
        }
        outcome.outputs.extend(self.files);
        Ok(outcome)
    }
}

/// The caller's note of a `step_deadline` stop: each finished host call once, in the order first seen, with its
/// count when it ran more than once. The names come from the fixed list of imports, so the search stays short.
#[must_use]
pub fn step_deadline_observation(finished_calls: &[&str]) -> String {
    let mut counted: Vec<(&str, usize)> = Vec::new();
    for &name in finished_calls {
        match counted.iter().position(|(seen, _)| *seen == name) {
            Some(at) => counted[at].1 += 1,
            None => counted.push((name, 1)),
        }
    }
    let finished = if counted.is_empty() {
        "none".to_owned()
    } else {
        counted
            .iter()
            .map(|(name, count)| {
                if *count == 1 {
                    (*name).to_owned()
                } else {
                    format!("{name} x{count}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "{STEP_DEADLINE}: this step used its time allowance and stopped at a safe point; it did not fail. Host \
         calls that finished in it took effect and keep their answers in this run: {finished}. Continue from them \
         in the next step without repeating a write that finished, and keep each step's host work short."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_7665_a_step_cut_at_its_deadline_is_not_done_and_names_its_finished_calls() {
        let mut held = HeldOutput::default();
        held.take(StepStream::Console, b"line").unwrap();
        held.take(StepStream::File("/mnt/outputs/a".into()), b"x")
            .unwrap();
        let outcome = held
            .into_deadline_outcome(&["search", "put", "search"])
            .unwrap();
        assert!(!outcome.done);
        assert!(outcome.observation.starts_with("line\nstep_deadline: "));
        assert!(
            outcome
                .observation
                .contains("took effect and keep their answers in this run: search x2, put.")
        );
        assert_eq!(
            outcome.outputs,
            [("/mnt/outputs/a".to_owned(), b"x".to_vec())]
        );
        assert!(step_deadline_observation(&[]).contains("in this run: none."));
    }

    #[test]
    fn fix_6885_a_finished_step_answers_its_finish_text_with_its_console_beside_it() {
        let mut held = HeldOutput::default();
        held.take(StepStream::Console, b"log").unwrap();
        held.take(StepStream::Finish { start: true }, b"old")
            .unwrap();
        held.take(StepStream::Finish { start: true }, b"ne")
            .unwrap();
        held.take(StepStream::Finish { start: false }, b"w")
            .unwrap();
        let outcome = held
            .clone()
            .into_outcome(StepOutcome {
                done: true,
                ..StepOutcome::default()
            })
            .unwrap();
        assert_eq!(
            (outcome.observation.as_str(), outcome.console.as_str()),
            ("new", "log")
        );
        let unfinished = held.into_outcome(StepOutcome::default()).unwrap();
        assert_eq!(
            (unfinished.observation.as_str(), unfinished.console.as_str()),
            ("log", "")
        );
    }

    #[test]
    fn frames_of_one_file_join_and_a_store_frame_needs_a_store() {
        let mut held = HeldOutput::default();
        held.take(StepStream::File("a".into()), b"1").unwrap();
        held.take(StepStream::File("b".into()), b"2").unwrap();
        held.take(StepStream::File("a".into()), b"3").unwrap();
        assert_eq!(
            held.take(StepStream::Store { start: true }, b"v"),
            Err("store needs a result store")
        );
        let outcome = held.into_outcome(StepOutcome::default()).unwrap();
        assert_eq!(
            outcome.outputs,
            [
                ("a".to_owned(), b"13".to_vec()),
                ("b".to_owned(), b"2".to_vec())
            ]
        );
    }

    #[test]
    fn text_that_is_not_utf8_is_refused_and_the_held_bytes_have_a_ceiling() {
        let mut held = HeldOutput::default();
        held.take(StepStream::Console, &[0xff]).unwrap();
        assert_eq!(
            held.clone().into_deadline_outcome(&[]),
            Err("streamed observation is not UTF-8")
        );
        let done = StepOutcome {
            done: true,
            observation: "answer".into(),
            ..StepOutcome::default()
        };
        assert_eq!(
            held.into_outcome(done),
            Err("streamed console is not UTF-8")
        );
        let mut full = HeldOutput::default();
        full.take(StepStream::Console, &vec![b'a'; MAX_HELD_OUTPUT_BYTES])
            .unwrap();
        assert_eq!(
            full.take(StepStream::Console, b"a"),
            Err("held step output exceeds 64 MiB")
        );
        // A restarted answer frees what it replaced.
        let mut restarted = HeldOutput::default();
        restarted
            .take(
                StepStream::Finish { start: true },
                &vec![b'a'; MAX_HELD_OUTPUT_BYTES],
            )
            .unwrap();
        assert_eq!(
            restarted.take(StepStream::Finish { start: true }, b"b"),
            Ok(())
        );
    }
}
