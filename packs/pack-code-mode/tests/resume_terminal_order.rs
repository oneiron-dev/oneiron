//! Resume must not reveal a hidden run or restart a visible one that has ended.
use core_gate::core_body::part_a::{memory, setting};
use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use core_secret::KeyHandle;
use pack_code_mode::forms::{self, CodeSource, Execute, RunAnswer, RunNamed, RunState, RunStatus};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, done, refused};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const TEST: Purpose = Purpose::new("codemode.resume_order");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

#[derive(Default)]
struct Fence {
    starts: AtomicUsize,
}

impl InProgramFence for Fence {
    fn load(&self, _: &[u8], _: &[u8], _: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Guest))
    }
}

// Let an actual held import escape the guest, leaving a nonempty call journal.
struct Guest;

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        if let Some(answer) = answer {
            assert_eq!(answer, ImportAnswer::held());
            return GuestStep::Trapped {
                word: runner::IMPORT_HELD,
            };
        }
        GuestStep::Import {
            import: memory::ERASE,
            args: core_pack_api::ActInput {
                place: Some(home()),
                args: forms::encode(&record_key(RecordId(Id::of(TEST, &[b"target"])))),
                ..Default::default()
            }
            .encode(),
        }
    }
}

struct Fixture {
    vault: Vault,
    fence: Arc<Fence>,
    starter: LetIn,
}

impl Fixture {
    fn new(review: bool) -> Self {
        let fence = Arc::new(Fence::default());
        let build = Build::default()
            .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
            .with_in_program_runner(runner::FENCE_IN_PROGRAM, fence.clone());
        let mut vault = Vault::open(build);
        vault.install(&pack_code_mode::declaration());
        done(
            vault.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(review)),
            &setting::SET,
        );
        let starter = vault.let_in("resume-starter-0001", Some(home()));
        for holder in [
            Holder::person(starter.person),
            pack_holder(&pack_code_mode::PACK),
        ] {
            vault.give(holder, None, &[memory::ERASE], Reach::At(home()));
        }
        Self {
            vault,
            fence,
            starter,
        }
    }

    fn execute(&mut self) -> RunStatus {
        let program = Execute {
            code: "memory.erase()".into(),
            input: vec![],
            imports: vec![memory::ERASE],
            framed: vec![memory::ERASE],
            source: CodeSource::Vault,
            language: ProgramLanguage::Python,
        };
        let answer: RunAnswer =
            self.vault
                .done_by(Some(self.starter.key), verbs::EXECUTE, &program, home());
        self.vault
            .owner(verbs::STATUS, &RunNamed { run: answer.run }, home())
    }

    fn run_rows(&mut self) -> BTreeMap<RowKey, Row> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows.into_iter()
            .filter(|(_, row)| [kinds::RUN, kinds::CALL, kinds::RESULT].contains(&row.kind))
            .collect()
    }

    fn check_resume(
        &mut self,
        seen: &RunStatus,
        caller: Option<KeyHandle>,
        place: Place,
        expected: Name,
    ) {
        let before = self.run_rows();
        assert!(before.contains_key(&record_key(RecordId(seen.run))));
        assert!(before.contains_key(&pack_code_mode::end_key(seen.run)));
        assert_eq!(before.len(), 2 + seen.calls as usize);
        let starts = self.fence.starts.load(Ordering::SeqCst);
        let named = RunNamed { run: seen.run };
        let answer = match caller {
            None => self.vault.owner_answer(verbs::RESUME, &named, place),
            Some(key) => self.vault.call_as(&key, verbs::RESUME, &named, place),
        };
        assert_eq!(refused(answer).word, expected);
        assert_eq!(self.fence.starts.load(Ordering::SeqCst), starts);
        assert_eq!(self.run_rows(), before);
    }
}

#[test]
fn ended_on_held_is_final_only_for_callers_who_can_see_it() {
    let mut f = Fixture::new(false);
    let elsewhere = Place::whole_world(Id::of(TEST, &[b"elsewhere"]));
    let away = f.vault.let_in("resume-away-0001", Some(elsewhere));
    let seen = f.execute();
    assert!(matches!(
        seen.state,
        RunState::EndedOnHeld { held: Some(_) }
    ));
    assert_eq!(seen.calls, 1);
    assert_eq!(f.fence.starts.load(Ordering::SeqCst), 1);
    f.check_resume(&seen, Some(away.key), elsewhere, words::UNKNOWN_RUN);
    f.check_resume(&seen, Some(f.starter.key), home(), words::RUN_ENDED);
    f.check_resume(&seen, None, home(), words::RUN_ENDED);
}

#[test]
fn expired_is_final_for_owner_and_starter() {
    let mut f = Fixture::new(false);
    let seen = runner::with_run_deadline(0, || f.execute());
    assert_eq!(seen.state, RunState::Expired);
    f.check_resume(&seen, Some(f.starter.key), home(), words::RUN_ENDED);
    f.check_resume(&seen, None, home(), words::RUN_ENDED);
}

#[test]
fn awaiting_review_is_still_starter_only() {
    let mut f = Fixture::new(true);
    let seen = f.execute();
    assert_eq!(seen.state, RunState::AwaitingReview);
    assert_eq!(f.fence.starts.load(Ordering::SeqCst), 0);
    f.check_resume(&seen, None, home(), words::NOT_YOUR_RUN);
    f.check_resume(&seen, Some(f.starter.key), home(), words::REVIEW_NEEDED);
}
