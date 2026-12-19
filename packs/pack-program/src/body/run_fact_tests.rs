//! Drive the real entries, journalling the request in memory only.
use super::run_fact::Part;
use super::*;
use crate::forms::Tree;
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{BlobHash, ByteRange, Stamp, Want};
use core_pack_api::run_evidence::{FinishFact, ProducerFact, StartFact};
use core_pack_api::{BoundEnvelope, PortAnswer, RequestKey};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.program"), &[label.as_bytes()])
}

#[derive(Default)]
struct Bench {
    rows: BTreeMap<RowKey, Row>,
    facts: RefCell<Vec<ProducerFact>>,
    request: RefCell<Option<ProcessRequest>>,
    owners: Cell<u32>,
    refuse: bool,
}

impl View for Bench {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.rows.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.rows
            .iter()
            .filter(|(k, _)| k.table == *table && k.key.starts_with(prefix))
            .map(|(k, r)| (k.key.clone(), r.clone()))
            .collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

impl CoreCalls for Bench {
    fn note_run_fact(&self, fact: ProducerFact) {
        assert!(!out(&fact).windows(7).any(|w| w == b"private"));
        self.facts.borrow_mut().push(fact);
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        self.owners.set(self.owners.get() + 1);
        Ok(Vec::new())
    }
    fn call_port(
        &self,
        call: &PortCall,
        bytes: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        assert_eq!(call, &PortCall::new(PORT, PORT_RUN));
        assert!(bound.is_none());
        let frame = RequestFrame::read(bytes).unwrap();
        let request = serde_json::from_slice(&frame.body).unwrap();
        assert!(self.request.replace(Some(request)).is_none());
        if self.refuse {
            return PortAnswer::Refused(Refusal::new(Name::new("test.refused"), "private reason"));
        }
        PortAnswer::Journalled(RequestKey {
            act: id("send"),
            number: 0,
        })
    }
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!()
    }
    fn call_as_caller(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!()
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        unreachable!()
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
    fn memory(&self) -> &dyn MemoryCalls {
        unreachable!()
    }
}

impl Bench {
    fn call(
        &mut self,
        verb: Name,
        act: Id,
        args: &impl serde::Serialize,
        puts: usize,
    ) -> Result<Vec<u8>, Refusal> {
        let actor = if verb == verbs::OUTCOME {
            pack_holder(&crate::PACK)
        } else {
            Holder::person(id(&format!("caller {act}")))
        };
        let at = Moment(self.rows.len() as u64);
        let cx = ActContext {
            actor,
            for_whom: actor,
            place: Place::whole_world(id("world")),
            settings: Default::default(),
            at,
            act,
            scope: ScopeValue::nothing(actor.id, at),
        };
        let input = ActInput {
            args: out(args),
            ..ActInput::default()
        };
        let answer = ProgramBody.call(&verb, &cx, self, &input.encode(), self)?;
        assert_eq!(self.owners.take(), u32::from(verb == verbs::RUN));
        assert_eq!(self.request.borrow().is_some(), verb == verbs::RUN);
        assert_eq!(answer.batch.wants.len(), puts);
        let stamp = Stamp {
            who: actor.id,
            when: at,
            basis: act,
            machine: id("machine"),
        };
        for want in answer.batch.wants {
            let Want::Put(draft) = want else {
                panic!("only puts")
            };
            let (key, row) = draft.stamped(&stamp);
            self.rows.insert(key, row);
        }
        Ok(answer.output)
    }

    fn start(&mut self, act: Id, args: &RunArgs) -> Vec<StartFact> {
        let output = self.call(verbs::RUN, act, args, 2).unwrap();
        assert_eq!(
            output,
            out(&Started {
                work: args.work.clone(),
                state: State::Running
            })
        );
        let request = self.request.take().unwrap();
        assert_eq!(request.command, args.command);
        assert_eq!(request.env, args.env);
        assert!(request.tree && request.fenced && !request.owners);
        self.facts
            .take()
            .into_iter()
            .map(|fact| {
                let ProducerFact::Start(start) = fact else {
                    panic!("expected Start")
                };
                start
            })
            .collect()
    }

    fn finish(&mut self, act: Id, outcome: OutsideOutcome, puts: usize) -> Vec<FinishFact> {
        let told = OutcomeTold {
            act,
            request: 0,
            port: PORT,
            outcome,
        };
        let output = self
            .call(verbs::OUTCOME, id("outcome"), &told, puts)
            .unwrap();
        assert_eq!(output, out(&()));
        self.facts
            .take()
            .into_iter()
            .map(|fact| {
                let ProducerFact::Finish(finish) = fact else {
                    panic!("expected Finish")
                };
                assert_eq!(finish.spent, None);
                finish
            })
            .collect()
    }
}

fn asked() -> RunArgs {
    RunArgs {
        work: format!(" {} ", id("task").to_hex().to_uppercase()),
        worktree: "/private/tree".into(),
        command: "  private check  ".into(),
        expect: "details  \n\n  green\t\n".into(),
        env: vec![("OPTION".into(), "private value".into())],
    }
}

fn ended() -> ProcessAnswer {
    ProcessAnswer {
        exit: Some(0),
        millis: 50,
        out: vec!["private output".into(), "details".into(), "  green".into()],
        err: vec!["private diagnostic".into()],
        tree: Some(Tree {
            commit: "abc".into(),
            changed: false,
        }),
        fence: None,
        admitted: None,
        refused: None,
    }
}

fn sent(answer: ProcessAnswer) -> OutsideOutcome {
    let far = FarAnswer {
        status: 200,
        body: serde_json::to_vec(&answer).unwrap(),
        ..FarAnswer::default()
    };
    OutsideOutcome::Sent {
        answer: far.encode(),
    }
}

fn digest(facts: &[FinishFact], part: Part) -> Option<Id> {
    let tag = part as u64;
    facts
        .iter()
        .find(|f| f.attempt.generation == tag)
        .expect("missing fragment")
        .result
}

fn request(facts: &[StartFact]) -> Id {
    facts
        .iter()
        .find(|f| f.attempt.generation == Part::Request as u64)
        .unwrap()
        .plan
        .unwrap()
}

#[test]
fn a_late_outcome_follows_only_its_original_receipt() {
    let mut bench = Bench::default();
    let args = asked();
    let first = bench.start(id("first"), &args);
    let next = bench.start(id("next"), &args);
    assert_eq!(request(&first), request(&next));
    let locator = first[0].attempt.attempt;
    assert!(
        first
            .iter()
            .all(|s| s.task == Some(id("task")) && s.attempt.attempt == locator)
    );
    assert_ne!(locator, next[0].attempt.attempt);
    assert!(bench.finish(id("absent"), sent(ended()), 0).is_empty());
    let late = bench.finish(id("first"), sent(ended()), 1);
    assert!(
        late.iter()
            .all(|f| f.attempt.attempt == locator && f.task == Some(id("task")))
    );
    assert_eq!(digest(&late, Part::CandidatePassed), None);
    let key = receipt_key(&args.work, 1, &id("first").to_stored());
    let receipt = receipt_of_row(&bench.get(&key).unwrap()).unwrap();
    assert!(passed(&receipt.run));
    let read = bench
        .call(verbs::READ, id("inspect"), &args.work, 0)
        .unwrap();
    let seen: RunSeen = postcard::from_bytes(&read).unwrap();
    assert_eq!(seen.receipt, Some(id("next").to_hex()));
    assert_eq!(seen.state, State::Running);
    assert!(bench.facts.take().is_empty());
    assert!(bench.finish(id("first"), sent(ended()), 1).is_empty());
}

#[test]
fn start_covers_exactly_the_suffixes_that_the_required_test_accepts() {
    let args = asked();
    let mut bench = Bench::default();
    let start = bench.start(id("start"), &args);
    let key = receipt_key(&args.work, 1, &id("start").to_stored());
    let run = receipt_of_row(&bench.get(&key).unwrap()).unwrap().run;
    let checks = |facts: &[StartFact]| {
        facts
            .iter()
            .filter(|s| s.attempt.generation == Part::Requirement as u64)
            .map(|s| s.plan.unwrap())
            .collect::<Vec<_>>()
    };
    let candidates = checks(&start);
    assert_eq!(candidates.len(), 3);
    for (cmd, expected) in [
        ("private check", ""),
        ("private check", "  green  "),
        ("private check", "details\n  green"),
        ("private check", "green"),
        ("private check", "details"),
        ("other", "  green"),
    ] {
        let test = Required::of(&[cmd.into(), expected.into()]).unwrap();
        let other = RunArgs {
            command: cmd.into(),
            expect: expected.into(),
            ..args.clone()
        };
        let fingerprints = checks(&Bench::default().start(id("other"), &other));
        assert_eq!(
            candidates.contains(fingerprints.last().unwrap()),
            test.is_run_of(&run)
        );
    }
}

fn observe(args: &RunArgs, answer: ProcessAnswer) -> (Id, Vec<FinishFact>) {
    let mut bench = Bench::default();
    let start = bench.start(id("run"), args);
    (request(&start), bench.finish(id("run"), sent(answer), 1))
}

#[test]
fn request_action_and_result_vary_independently() {
    let (base, facts) = observe(&asked(), ended());
    let action = digest(&facts, Part::Action).unwrap();
    let result = digest(&facts, Part::Result).unwrap();
    let mut answer = ended();
    answer.tree.as_mut().unwrap().commit = "def".into();
    let (same, changed) = observe(&asked(), answer.clone());
    assert_eq!(same, base);
    assert_ne!(digest(&changed, Part::Action).unwrap(), action);
    assert_eq!(digest(&changed, Part::Result), Some(result));
    answer.tree.as_mut().unwrap().changed = true;
    assert_eq!(digest(&observe(&asked(), answer).1, Part::Action), None);
    let ordinary = RunArgs {
        work: format!("label {}", id("task").to_hex()),
        ..asked()
    };
    let (same, plain) = observe(&ordinary, ended());
    assert_eq!(same, base);
    assert_eq!(digest(&plain, Part::Action), Some(action));
    assert!(plain.iter().all(|f| f.task.is_none()));
    for args in [
        RunArgs {
            command: "another".into(),
            ..asked()
        },
        RunArgs {
            env: vec![],
            ..asked()
        },
    ] {
        let (different, changed) = observe(&args, ended());
        assert_ne!(different, base);
        assert_ne!(digest(&changed, Part::Action).unwrap(), action);
        assert_eq!(digest(&changed, Part::Result), Some(result));
    }
}

#[test]
fn the_same_raw_output_can_pass_or_fail_only_the_candidate_expectation() {
    let (_, good) = observe(&asked(), ended());
    let wrong = RunArgs {
        expect: "other".into(),
        ..asked()
    };
    let (_, bad) = observe(&wrong, ended());
    assert_eq!(digest(&good, Part::CandidatePassed), None);
    let failure = digest(&bad, Part::CandidateFailed).unwrap();
    assert_eq!(digest(&good, Part::Action), digest(&bad, Part::Action));
    assert_eq!(digest(&good, Part::Result), digest(&bad, Part::Result));
    assert_ne!(digest(&bad, Part::Result), Some(failure));
    let later = ProcessAnswer {
        millis: 500,
        ..ended()
    };
    assert_eq!(
        digest(&observe(&wrong, later).1, Part::CandidateFailed),
        Some(failure)
    );
    let red = ProcessAnswer {
        exit: Some(1),
        ..ended()
    };
    assert_ne!(
        digest(&observe(&asked(), red.clone()).1, Part::CandidateFailed).unwrap(),
        failure
    );
    let plain = RunArgs {
        work: "ordinary".into(),
        ..asked()
    };
    assert_eq!(digest(&observe(&plain, red).1, Part::Ordinary), None);
}

#[test]
fn refusal_before_journalling_is_silent_and_no_answer_is_not_a_failed_check() {
    let mut bench = Bench {
        refuse: true,
        ..Bench::default()
    };
    assert!(bench.call(verbs::RUN, id("refused"), &asked(), 0).is_err());
    assert!(bench.facts.take().is_empty());
    let refused = ProcessAnswer {
        refused: Some("private refusal".into()),
        ..ended()
    };
    for (outcome, part) in [
        (OutsideOutcome::NotConfirmed, Part::Cut),
        (OutsideOutcome::Sent { answer: vec![] }, Part::Cut),
        (
            OutsideOutcome::Failed {
                word: Name::new("gate.send_failed"),
            },
            Part::NotStarted,
        ),
        (sent(refused), Part::NotStarted),
    ] {
        let mut bench = Bench::default();
        bench.start(id("run"), &asked());
        let finish = bench.finish(id("run"), outcome, 1);
        assert_eq!(finish.len(), 1);
        assert_eq!(digest(&finish, part), None);
    }
}
