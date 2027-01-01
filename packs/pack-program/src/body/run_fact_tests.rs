use super::*;
use crate::forms::Tree;
use crate::tests::fixture::{Host as Bench, sent};
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::rows::scope::Moment;
use core_pack_api::run_evidence::{FinishFact, ProducerFact, StartFact};
use proofs_host::{decode, models::id};

// Fragment numbers are the Gate's wire contract for joining measurements.
const REQUEST: u64 = 1;
const REQUIREMENT: u64 = 2;
const ACTION: u64 = 3;
const RESULT: u64 = 4;
const CUT: u64 = 5;
const NOT_STARTED: u64 = 6;
const ORDINARY: u64 = 7;
const PASSED: u64 = 8;
const FAILED: u64 = 9;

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
        let at = Moment(self.rows.0.len() as u64);
        let (output, changes) = self.invoke(&verb, actor, act, at, args)?;
        assert_eq!(self.owners.take(), u32::from(verb == verbs::RUN));
        assert_eq!(self.request.borrow().is_some(), verb == verbs::RUN);
        assert_eq!(changes, puts);
        Ok(output)
    }

    fn start(&mut self, act: Id, args: &RunArgs) -> StartFact {
        let output = self.call(verbs::RUN, act, args, 2).unwrap();
        assert_eq!(output, out(&Started { work: args.work.clone(), state: State::Running }));
        let request = self.request.take().unwrap();
        assert_eq!(request.command, args.command);
        assert_eq!(request.env, args.env);
        assert!(request.tree && request.fenced && !request.owners);
        let facts = self.facts.take();
        let plans: Vec<_> = facts.into_iter().map(|fact| {
            let ProducerFact::Start(plan) = fact else { panic!("expected Start") };
            assert!(plan.plan.is_some() && plan.attempt.work.is_none());
            plan
        }).collect();
        let request = *plans.iter().find(|p| p.attempt.generation == REQUEST).unwrap();
        for part in plans {
            assert_eq!((part.attempt.attempt, part.task), (request.attempt.attempt, request.task));
            assert!(matches!(part.attempt.generation, REQUEST | REQUIREMENT));
        }
        request
    }

    fn finish(&mut self, act: Id, outcome: OutsideOutcome, puts: usize) -> Vec<FinishFact> {
        let told = OutcomeTold { act, request: 0, port: PORT, outcome };
        let output = self.call(verbs::OUTCOME, id("outcome"), &told, puts).unwrap();
        assert_eq!(output, out(&()));
        self.facts.take().into_iter().map(|fact| {
            let ProducerFact::Finish(finish) = fact else { panic!("expected Finish") };
            assert_eq!((finish.spent, finish.attempt.work), (None, None));
            finish
        }).collect()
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
        fence_proved: false,
    }
}

fn digest(facts: &[FinishFact], generation: u64) -> Option<Id> {
    facts.iter().find(|f| f.attempt.generation == generation).expect("missing fragment").result
}

#[test]
fn a_late_outcome_follows_only_its_original_receipt() {
    let mut bench = Bench::default();
    let args = asked();
    let first = bench.start(id("first"), &args);
    let next = bench.start(id("next"), &args);
    assert_eq!(first.plan, next.plan);
    assert_eq!(first.task, Some(id("task")));
    assert_ne!(first.attempt.attempt, next.attempt.attempt);
    assert!(bench.finish(id("absent"), sent(ended()), 0).is_empty());
    let late = bench.finish(id("first"), sent(ended()), 1);
    for part in &late {
        assert_eq!((part.attempt.attempt, part.task), (first.attempt.attempt, first.task));
    }
    assert_eq!(digest(&late, PASSED), None);
    let all = bench.call(verbs::RECEIPTS, id("history"), &args.work, 0).unwrap();
    let receipts: Vec<RunSeen> = decode(&all);
    assert_eq!(receipts.len(), 2);
    assert_eq!(receipts[0].receipt, Some(id("first").to_hex()));
    assert!(receipts[0].passed);
    let seen: RunSeen = decode(&bench.call(verbs::READ, id("inspect"), &args.work, 0).unwrap());
    assert_eq!(seen, receipts[1]);
    assert_eq!(seen.receipt, Some(id("next").to_hex()));
    assert_eq!(seen.state, State::Running);
    assert!(bench.facts.take().is_empty());
    assert!(bench.finish(id("first"), sent(ended()), 1).is_empty());
}

fn observe(args: &RunArgs, answer: ProcessAnswer) -> (Id, Vec<FinishFact>) {
    let mut bench = Bench::default();
    let start = bench.start(id("run"), args);
    (start.plan.unwrap(), bench.finish(id("run"), sent(answer), 1))
}

#[test]
fn request_action_and_result_vary_independently() {
    let (base, facts) = observe(&asked(), ended());
    let action = digest(&facts, ACTION).unwrap();
    let result = digest(&facts, RESULT).unwrap();
    let mut answer = ended();
    answer.tree.as_mut().unwrap().commit = "def".into();
    let (same, changed) = observe(&asked(), answer.clone());
    assert_eq!(same, base);
    assert_ne!(digest(&changed, ACTION).unwrap(), action);
    assert_eq!(digest(&changed, RESULT), Some(result));
    answer.tree.as_mut().unwrap().changed = true;
    assert_eq!(digest(&observe(&asked(), answer).1, ACTION), None);
    let ordinary = RunArgs {
        work: format!("label {}", id("task").to_hex()),
        ..asked()
    };
    let (same, plain) = observe(&ordinary, ended());
    assert_eq!(same, base);
    assert_eq!(digest(&plain, ACTION), Some(action));
    assert!(plain.iter().all(|f| f.task.is_none()));
    assert_eq!(digest(&plain, ORDINARY), None);
    let mut failed = ended();
    failed.exit = Some(1);
    let (same, failed) = observe(&asked(), failed);
    assert_eq!(same, base);
    assert!(digest(&failed, FAILED).is_some());
    assert_ne!(digest(&failed, RESULT), Some(result));
    for args in [
        RunArgs { command: "another".into(), ..asked() },
        RunArgs { env: vec![], ..asked() },
    ] {
        let (different, changed) = observe(&args, ended());
        assert_ne!(different, base);
        assert_ne!(digest(&changed, ACTION).unwrap(), action);
        assert_eq!(digest(&changed, RESULT), Some(result));
    }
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
        fence_proved: false,
        ..ended()
    };
    for (outcome, part) in [
        (OutsideOutcome::NotConfirmed, CUT),
        (OutsideOutcome::Sent { answer: vec![] }, CUT),
        (
            OutsideOutcome::Failed {
                word: Name::new("gate.send_failed"),
            },
            NOT_STARTED,
        ),
        (sent(refused), NOT_STARTED),
    ] {
        let mut bench = Bench::default();
        bench.start(id("run"), &asked());
        let finish = bench.finish(id("run"), outcome, 1);
        assert_eq!(finish.len(), 1);
        assert_eq!(digest(&finish, part), None);
    }
}
