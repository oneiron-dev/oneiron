//! A kept job's end in a real vault beside the real `talk` and build cache, with a stand-in for the host: the one wake
//! of its starter and the store of its step, when the home stops in the middle of them and when the Owner is asked.

use core_gate::types::LocalPort;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::pack_holder;
use pack_program::forms::{JobAsked, ProcessAnswer, RunAsked, RunRead, RunSeen, StartSeen, State};
use pack_program::{HOST, PACK, PATH, PORT, body, declaration, verbs};
use pack_talk::forms::{ReadRoomArgs, RoomPage, TurnMark};
use pack_talk::verbs::READ_ROOM;
use proofs_host::{Answer, Build, LetIn, Route, Service, Steered, Steps, Vault, log_place};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// The one input of a step as the host reads it: its digest, which a test changes.
#[derive(Default)]
struct Input(AtomicU8);

impl LocalPort for Input {
    fn call(&self, _: &Name, _: &[u8]) -> Result<Vec<u8>, Refusal> {
        let platform: Vec<(String, String)> = Vec::new();
        let read = vec![([self.0.load(Ordering::SeqCst); 32], 1u64)];
        Ok(postcard::to_allocvec(&(platform, read)).expect("plain data"))
    }
}

/// A resident in its room, on a machine where every program ends at once with exit 0.
struct Home {
    vault: Vault,
    steps: Steps,
    input: Arc<Input>,
    resident: LetIn,
    room: Id,
    _programs: Service,
}

impl Home {
    fn new() -> Home {
        let programs = Service::start(vec![Route::new("POST", PATH, |_| {
            let ended = ProcessAnswer {
                exit: Some(0),
                millis: 1,
                out: vec!["done".into()],
                err: Vec::new(),
                tree: None,
                fence: None,
                refused: None,
                admitted: None,
            };
            Answer::new(200, serde_json::to_vec(&ended).expect("plain data"))
        })]);
        let (steps, input) = (Steps::default(), Arc::<Input>::default());
        let port = input.clone();
        let build = Build::default()
            .with_pack(pack_talk::declaration(), pack_talk::body())
            .with_pack(pack_build_cache::declaration(), pack_build_cache::body())
            .with_pack(declaration(), Steered::new(body(), steps.clone()))
            .reaching(HOST, &programs)
            .opening_with(move |opening| {
                opening.ports.local.insert(PORT, port.clone());
            });
        let mut vault = Vault::open(build);
        vault.install(&pack_talk::declaration());
        vault.install(&pack_build_cache::declaration());
        vault.install(&declaration());
        let resident = vault.let_in("resident", Some(log_place()));
        let room = vault.make_room(log_place(), &[resident.person]);
        Home {
            vault,
            steps,
            input,
            resident,
            room,
            _programs: programs,
        }
    }

    /// The resident starts the step as a job.
    fn start(&mut self, work: &str) -> StartSeen {
        let inputs = vec!["src".into()];
        let asked = RunAsked {
            work: work.into(),
            worktree: "/wt".into(),
            command: "make".into(),
            expect: String::new(),
            env: Vec::new(),
            job: Some(JobAsked { inputs }),
        };
        let resident = Some(self.resident.key);
        self.vault
            .done_by(resident, verbs::RUN, &asked, log_place())
    }

    /// How the run stands, and what its end could not do.
    fn read(&mut self, work: &str) -> (State, Vec<String>) {
        let asked = RunRead {
            work: work.into(),
            output: None,
        };
        let resident = Some(self.resident.key);
        let seen: RunSeen = self
            .vault
            .done_by(resident, verbs::READ, &asked, log_place());
        (seen.state, seen.job.expect("a kept job").undone)
    }

    /// Whom each job end in the room wakes, the first first.
    fn wakes(&mut self) -> Vec<Vec<Id>> {
        let asked = ReadRoomArgs {
            room: self.room,
            after: None,
            rows: None,
            order: None,
            limit: None,
        };
        let resident = Some(self.resident.key);
        let page: RoomPage = self.vault.done_by(resident, READ_ROOM, &asked, log_place());
        let ends = page.turns.into_iter().map(|turn| turn.row);
        ends.filter(|row| row.mark == Some(TurnMark::JobEnd))
            .map(|row| row.addressed_to)
            .collect()
    }
}

/// The home stops when the wake is written and the run's end is not kept yet, and up again it finds an input changed.
#[test]
fn an_end_told_again_after_a_stop_wakes_the_starter_once() {
    let mut home = Home::new();
    home.vault.never_ask_for_reversible_work();
    home.start("long");
    home.steps.next(verbs::OUTCOME, |call| {
        call.answer()?;
        resume_unwind(Box::new("the home stopped"))
    });
    let stopped = catch_unwind(AssertUnwindSafe(|| home.vault.ticks(8)));
    assert!(stopped.is_err());
    home.input.0.store(1, Ordering::SeqCst);
    home.vault.reopen();
    let once = [[home.resident.person.0]];
    assert_eq!(home.read("long").0, State::Running);
    assert_eq!(home.wakes(), once);

    home.vault.ticks(8);
    let (state, undone) = home.read("long");
    assert_eq!(state, State::Ended);
    assert_eq!(home.wakes(), once);
    let not_woken = undone.iter().any(|line| line.starts_with("not woken"));
    assert!(!not_woken, "{undone:?}");
}

/// Both writes of the end are the pack's own work; under an Owner's row that asks for the pack's reversible work, the
/// run's end is kept all the same, and his yes does both.
#[test]
fn what_an_end_asks_the_owner_for_is_done_at_his_yes() {
    let mut home = Home::new();
    home.vault
        .always_ask_for_reversible_work_of(pack_holder(&PACK).id);
    home.start("long");
    home.vault.ticks(8);
    let waits = "program.not_answered: the call waits for the Owner's yes";
    let undone = ["not woken", "not stored"].map(|what| format!("{what}: {waits}"));
    assert_eq!(home.read("long"), (State::Ended, undone.to_vec()));
    assert!(home.wakes().is_empty());

    let (_, refused) = home.vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(home.wakes(), [[home.resident.person.0]]);
    let again = home.start("again").job.expect("a kept job");
    assert!(again.served.is_some(), "{again:?}");
}
