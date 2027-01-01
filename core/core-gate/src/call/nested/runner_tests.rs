use super::*;
use core_base::register::Name;
use core_pack_api::ContentHash;

#[derive(Default)]
struct OneImport(BTreeSet<RunnerInstance>);

impl LocalRunner for OneImport {
    fn start(
        &mut self,
        _act: [u8; 32],
        instance: RunnerInstance,
        start: &RunnerStart,
        _code: &[u8],
    ) -> RunnerStep {
        assert!(self.0.insert(instance));
        RunnerStep::Import {
            instance,
            step: 1,
            import: SEARCH,
            args: start.input.clone(),
        }
    }
    fn resume(&mut self, _act: [u8; 32], _resume: &RunnerResume) -> RunnerStep {
        RunnerStep::Done { output: Vec::new() }
    }
    fn drop_guest(&mut self, _act: [u8; 32], drop: &RunnerDrop) {
        assert!(self.0.remove(&drop.instance));
    }
}

const SEARCH: Name = Name::new("code.tool.search");
const ACT: [u8; 32] = [1; 32];

fn request(input: &[u8]) -> RunnerStart {
    RunnerStart::new(
        ContentHash::of(b"code"),
        input.to_vec(),
        Name::new("test.fence"),
        vec![SEARCH],
    )
}

fn handle(n: usize) -> [u8; 32] {
    *Id::of(Purpose::new("test.runner_slot"), &[&n.to_le_bytes()]).as_bytes()
}

#[derive(Default)]
struct Guests {
    bindings: Bindings,
    local: OneImport,
}

impl Guests {
    fn slot(&mut self, n: usize) -> &mut Binding {
        self.bindings.slots.get_mut(&handle(n)).expect("bound")
    }

    fn bind(&mut self, n: usize, input: &[u8]) -> Result<(RunnerInstance, RunnerStep), RunnerStep> {
        let start = request(input);
        let call = CallId::of(&[b"an act"]);
        let instance =
            self.bindings
                .start(handle(n), (ACT, call), &start, &[0; 32], &mut self.local)?;
        let step = self.local.start(ACT, instance, &start, b"code");
        Ok((instance, step))
    }

    fn start(&mut self, n: usize, input: &[u8]) -> Result<RunnerInstance, RunnerStep> {
        let (instance, step) = self.bind(n, input)?;
        assert_eq!(
            self.slot(n).after(step),
            RunnerStep::Import {
                instance,
                step: 1,
                import: SEARCH,
                args: input.to_vec()
            }
        );
        self.bindings.forget_past_the_bounds(&mut self.local);
        Ok(instance)
    }

    fn replay_denied(&mut self, n: usize, input: &[u8]) {
        assert_eq!(
            self.start(n, input),
            Err(RunnerStep::Trapped {
                word: runner::REPLAY_DIVERGED
            })
        );
    }
}

#[test]
fn past_the_bound_of_slots_the_oldest_is_forgotten_and_its_rerun_diverges() {
    let mut guests = Guests::default();
    let oldest = guests.start(0, b"in").unwrap();
    for n in 1..=MAX_RUNNER_SLOTS {
        guests.start(n, b"in").unwrap();
        let count = (n + 1).min(MAX_RUNNER_SLOTS);
        assert_eq!(guests.bindings.slots.len(), count);
        assert_eq!(guests.local.0.len(), count);
    }
    assert!(!guests.local.0.contains(&oldest));
    guests.replay_denied(0, b"in");
    assert_eq!(guests.local.0.len(), MAX_RUNNER_SLOTS);
    guests.start(1, b"in").unwrap();
}

#[test]
fn past_the_bound_of_steps_the_oldest_slot_is_forgotten() {
    let mut guests = Guests::default();
    let instance = guests.start(0, b"in").unwrap();
    let slot = guests.slot(0);
    for step in 2..=MAX_RUNNER_STEPS as u32 {
        let import = RunnerStep::Import {
            instance,
            step,
            import: SEARCH,
            args: Vec::new(),
        };
        assert_eq!(slot.after(import.clone()), import);
    }
    guests.bindings.forget_past_the_bounds(&mut guests.local);
    assert!(guests.local.0.contains(&instance));
    let next = guests.start(1, b"in").unwrap();
    assert_eq!(guests.local.0, BTreeSet::from([next]));
    assert!(!guests.bindings.slots.contains_key(&handle(0)));
    assert_eq!(guests.slot(1).instance, next);
    guests.replay_denied(0, b"in");
}

#[test]
fn only_a_read_that_answered_forgets_its_slots_at_its_end() {
    for (answered, kept, left) in [
        (true, false, 0),
        (false, false, 1),
        (true, true, 1),
        (false, true, 1),
    ] {
        let mut guests = Guests::default();
        guests.start(0, b"in").unwrap();
        guests
            .bindings
            .end_act(ACT, (answered, kept), Some(&mut guests.local));
        assert!(guests.local.0.is_empty());
        assert_eq!(guests.bindings.slots.len(), left, "{answered} {kept}");
    }
}

#[test]
fn a_start_with_another_request_on_a_slot_with_kept_steps_diverges() {
    let mut guests = Guests::default();
    let first = guests.start(0, b"in").unwrap();
    guests.replay_denied(0, b"other");
    assert!(guests.local.0.is_empty());
    assert_ne!(guests.start(0, b"in").unwrap(), first);
}

#[test]
fn a_replay_is_told_what_its_steps_were_asked_under() {
    let said = |n: u8| RunValues {
        unix_ms: n.into(),
        seed: [n; 32],
    };
    let mut guests = Guests::default();
    let (_, step) = guests.bind(0, b"in").unwrap();
    let slot = guests.slot(0);
    assert_eq!([slot.told(said(1)), slot.told(said(2))], [said(1), said(2)]);
    assert_eq!(slot.after(step.clone()), step);
    guests.start(0, b"in").unwrap();
    assert_eq!(guests.slot(0).told(said(3)), said(2));
}

#[test]
fn an_import_the_start_does_not_name_ends_the_guest() {
    let mut guests = Guests::default();
    let instance = guests.start(0, b"in").unwrap();
    let other = guests.start(1, b"in").unwrap();
    let slot = guests.slot(0);
    let write = Name::new("code.tool.write");
    for (instance, step, import, word) in [
        (instance, 2, write, runner::IMPORT_NOT_NAMED),
        (other, 2, SEARCH, runner::IMPORT_NOT_NAMED),
        (instance, 1, SEARCH, runner::REPLAY_DIVERGED),
    ] {
        let step = RunnerStep::Import {
            instance,
            step,
            import,
            args: Vec::new(),
        };
        assert_eq!(slot.after(step), RunnerStep::Trapped { word });
        assert_eq!(slot.waits, Some(1));
        assert_eq!(slot.steps.len(), 1);
    }
}
