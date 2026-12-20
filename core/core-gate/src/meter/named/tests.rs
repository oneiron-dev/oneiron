use super::*;
use crate::{
    host::named::Line,
    open::{OpenArgs, Start, StoreAt},
    tick::{self, CoreCommit},
};
use core_line::{HoldRequest, LineSpec, Unit};
use core_pack_api::outside::named::{Price, Usage};
use std::path::Path;

fn at(n: u64) -> Times {
    Times {
        authority: Moment(n),
        recording: Moment(n),
    }
}

fn open(dir: &Path) -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::Folder(dir.join("rows")),
        keystore: core_secret::Keystore::open(&dir.join("keys")).unwrap(),
        compiled: vec![],
        bodies: vec![],
        ports: Default::default(),
        start: Start::OwnersKey,
        first_person: "0".into(),
        times: at(1000),
    })
    .unwrap()
}

fn spec(gate: &Gate) -> LineSpec {
    LineSpec {
        payer: gate.first_person().unwrap().0,
        issuer: Some(MachineId(gate.machine)),
        unit: Unit::new(UnitClass::Cash, Name::new("test.cash")),
        place: core_vault::log::log_place(),
    }
}

fn setup(dir: &Path) -> (Gate, LineId) {
    let mut gate = open(dir);
    let view = gate.store.snapshot();
    let spec = spec(&gate);
    let (line, batch) =
        core_line::open_line(&view, &effect::this_machine(&gate), &spec, spec.payer).unwrap();
    let plan = CoreCommit::new(&gate, crate::core_body::part_b::line::OPEN, b"open").batch(batch);
    tick::land(&mut gate, plan, at(1001)).unwrap();
    (gate, line)
}

struct Flight {
    judged: judge::Judged,
    header: ActHeader,
    quote: Quote,
    intent: IntentKey,
    facts: Facts,
    issuer: IssuerFacts,
    issued: Issued,
}

fn flight(gate: &Gate, line: LineId, n: u8) -> Flight {
    let spec = spec(gate);
    let times = at(1100 + u64::from(n));
    let call = CallId::of(&[&[n]]);
    let req = CallReq {
        call,
        verb: crate::core_body::part_b::line::OPEN,
        input: core_pack_api::ActInput {
            args: postcard::to_allocvec(&spec).unwrap(),
            ..Default::default()
        }
        .encode(),
        presented: gate.present_signing_key(call, times).unwrap(),
        place: spec.place,
        for_whom: None,
    };
    let (mut header, _, judged) =
        call::for_meter(gate, &gate.read_state(times), &req, times).unwrap();
    header.origin = Origin::Nested {
        outer: CallId::of(&[b"outer"]),
        chain: vec![],
        fills: None,
        in_fill: 0,
        audience: vec![],
        bound: vec![],
        read: vec![],
        carried: None,
    };
    let intent = IntentKey { call, number: 0 };
    let issued = Issued {
        scope: spec.place,
        amount: 7,
        unit: spec.unit,
        evidence: vec![n],
    };
    let quote = Quote {
        request: IssuerRequest {
            issuer: MachineId(gate.machine),
            generation: 1,
            hold: HoldRequest {
                line,
                amount: issued.amount,
                unit: issued.unit.clone(),
                held_for: HeldFor::Act(call.0),
            },
        },
        effect: intent.sent_under(),
        client: MachineId(gate.machine),
        person: spec.payer,
        provider: "0".into(),
        account: "1".into(),
        parents: vec![],
        mode: Mode::Measured,
        quantum_ms: 1000,
        units: 1,
        restrictions: vec![],
    };
    let issuer = IssuerFacts {
        line: Line {
            provider: quote.provider.clone(),
            payer: spec.payer,
            class: issued.unit.class,
            unit: issued.unit.name.clone(),
            cap: None,
        },
        place: spec.place,
        account: Some(quote.account.clone()),
        person: Some(quote.person),
        tree: None,
        project: None,
        purpose: None,
        ancestors: vec![],
        at: times.authority,
        active_uses: vec![],
        amount: issued.amount,
    };
    let facts = Facts {
        sent_under: quote.effect,
        key: Name::new("test.servers"),
        name: n.to_string(),
        digest: intent.id(),
        transport: Transport::Json,
        quote: RequestQuote {
            model: "0".into(),
            context_tokens: 500,
            max_output_tokens: 100,
        },
        reported: Reported::default(),
    };
    Flight {
        judged,
        header,
        quote,
        intent,
        facts,
        issuer,
        issued,
    }
}

impl Flight {
    fn propose(&self, gate: &Gate) -> Result<(Batch, Admission), Refusal> {
        prepare(
            gate,
            &self.judged,
            &self.quote,
            self.intent,
            &self.facts,
            &self.issuer,
            &self.issued,
        )
    }

    fn join(&self, gate: &Gate) -> (CommitPlan, Admission) {
        let (batch, admission) = self.propose(gate).unwrap();
        let request = effect::OutsideRequest::new(Name::new("test.port"), vec![]);
        let journal = effect::journal(
            &gate.store.snapshot(),
            &self.header,
            &[request],
            Some(admission.lease.hold),
            self.judged.times,
        )
        .unwrap();
        (
            plan(
                self.header.clone(),
                ReceiptEnd::IntentWritten,
                batch.and(journal),
            ),
            admission,
        )
    }

    fn reserve(&self, gate: &mut Gate) -> Admission {
        let (plan, admission) = self.join(gate);
        let receipt = commit::commit_at(gate, plan, self.judged.times)
            .unwrap()
            .receipt;
        assert_eq!(receipt.id, admission.receipt);
        assert_eq!(receipt.outer, Some(CallId::of(&[b"outer"])));
        assert!(receipt.changed.contains(&self.intent.row_key()));
        assert!(
            receipt
                .changed
                .contains(&core_line::hold_key(&admission.lease.hold))
        );
        admission
    }
}

fn reading(gate: &Gate, lease: &Lease) -> Reading {
    gate.read_metered(lease.effect, at(2000)).unwrap().unwrap()
}

fn reports() -> [Reported; 5] {
    let usage = Some(Usage {
        input_tokens: 33,
        cache_read_tokens: 10,
        cache_write_tokens: 5,
        output_tokens: 21,
        reasoning_tokens: 8,
    });
    let price = |amount| {
        Some(Price {
            amount,
            unit: Name::new("test.stated"),
        })
    };
    [
        Reported::default(),
        Reported {
            usage: Some(Usage::default()),
            price: None,
        },
        Reported {
            usage: None,
            price: price(0),
        },
        Reported { usage, price: None },
        Reported {
            usage,
            price: price(u64::MAX),
        },
    ]
}

#[test]
fn frozen_per_effect_and_full_charge_independent_of_report() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, line) = setup(dir.path());
    let mut attempts = Vec::new();
    for n in 0..5 {
        let f = flight(&gate, line, n);
        let admission = f.reserve(&mut gate);
        attempts.push((admission, f.intent, f.facts));
    }
    assert_ne!(attempts[0].0.lease.hold, attempts[1].0.lease.hold);
    assert_ne!(attempts[0].0.receipt, attempts[1].0.receipt);
    drop(gate);
    let mut gate = open(dir.path());
    for ((a, intent, facts), report) in attempts.iter_mut().zip(reports()) {
        let lease = &a.lease;
        let row = effect::rows::read_intent(&gate.store.snapshot(), intent)
            .unwrap()
            .unwrap();
        assert_eq!(row.hold, Some(lease.hold));
        assert_eq!(row.outer, Some(CallId::of(&[b"outer"])));
        fence(&mut gate, lease, at(1200)).unwrap();
        assert!(fence(&mut gate, lease, at(1201)).is_err());
        finish(&mut gate, lease, &SendEnd::Answered, &report, at(1300)).unwrap();
        facts.reported = report;
    }
    drop(gate);
    let mut gate = open(dir.path());
    for (a, intent, facts) in attempts {
        let lease = &a.lease;
        let before = reading(&gate, lease);
        assert_eq!(before.hold.stage, HoldStage::Spent);
        assert_eq!(
            (before.hold.charged, before.count.held, before.count.spent),
            (7, 0, 35)
        );
        finish(
            &mut gate,
            lease,
            &SendEnd::Answered,
            &facts.reported,
            at(1400),
        )
        .unwrap();
        assert!(
            finish(
                &mut gate,
                lease,
                &SendEnd::Unknown,
                &facts.reported,
                at(1400)
            )
            .is_err()
        );
        assert_eq!(before, reading(&gate, lease));
        assert_eq!(read(&gate, lease.effect).unwrap(), Some((a, intent, facts)));
    }
}

#[test]
fn uncertainty_stays_exposed_across_reopen_until_late_answer() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, line) = setup(dir.path());
    let lease = flight(&gate, line, 0).reserve(&mut gate).lease;
    let empty = Reported::default();
    fence(&mut gate, &lease, at(1200)).unwrap();
    finish(&mut gate, &lease, &SendEnd::Unknown, &empty, at(1300)).unwrap();
    drop(gate);
    let mut gate = open(dir.path());
    let before = reading(&gate, &lease);
    assert_eq!(before.stage, Stage::Unknown);
    assert_eq!((before.count.held, before.count.spent), (7, 0));
    let unsent = SendEnd::BeforeBytes {
        why: "stopped".into(),
    };
    assert!(finish(&mut gate, &lease, &unsent, &empty, at(1400)).is_err());
    assert!(fence(&mut gate, &lease, at(1400)).is_err());
    finish(&mut gate, &lease, &SendEnd::Unknown, &empty, at(1400)).unwrap();
    assert_eq!(before, reading(&gate, &lease));
    finish(
        &mut gate,
        &lease,
        &SendEnd::Answered,
        &reports()[4],
        at(1500),
    )
    .unwrap();
    assert!(finish(&mut gate, &lease, &SendEnd::Answered, &empty, at(1501)).is_err());
    assert_eq!(reading(&gate, &lease).count.spent, 7);
}

#[test]
fn only_the_exact_unsent_take_is_returned() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, line) = setup(dir.path());
    let lease = flight(&gate, line, 0).reserve(&mut gate).lease;
    let wrong = Lease {
        take: lease.take + 1,
        ..lease.clone()
    };
    let unsent = SendEnd::BeforeBytes {
        why: "stopped".into(),
    };
    let empty = Reported::default();
    assert!(finish(&mut gate, &wrong, &unsent, &empty, at(1200)).is_err());
    assert_eq!(reading(&gate, &lease).count.held, 7);
    fence(&mut gate, &lease, at(1200)).unwrap();
    finish(&mut gate, &lease, &unsent, &empty, at(1201)).unwrap();
    let after = reading(&gate, &lease);
    assert_eq!(after.hold.stage, HoldStage::GivenBack);
    assert_eq!((after.count.held, after.count.spent), (0, 0));
    finish(&mut gate, &lease, &unsent, &empty, at(1300)).unwrap();
    assert!(finish(&mut gate, &lease, &SendEnd::Answered, &empty, at(1300)).is_err());
    assert_eq!(after, reading(&gate, &lease));
}

#[test]
fn two_proposals_cannot_both_take_the_last_room() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, line) = setup(dir.path());
    let view = gate.store.snapshot();
    let row = core_line::line_key(&line);
    let restriction = Restriction {
        scope: Scope::Provider,
        version: view.get(&row).unwrap().version(),
        row,
        cap: 7,
    };
    let mut first = flight(&gate, line, 0);
    let mut second = flight(&gate, line, 1);
    first.quote.restrictions.push(restriction.clone());
    second.quote.restrictions.push(restriction.clone());
    let (one, accepted) = first.join(&gate);
    let (two, rejected) = second.join(&gate);
    assert!(read(&gate, accepted.lease.effect).unwrap().is_none());
    commit::commit_at(&mut gate, one, first.judged.times).unwrap();
    assert!(commit::commit_at(&mut gate, two, second.judged.times).is_err());
    assert!(read(&gate, rejected.lease.effect).unwrap().is_none());
    let mut retry = flight(&gate, line, 1);
    assert!(retry.propose(&gate).is_err());
    retry.quote.restrictions.push(restriction);
    assert!(retry.propose(&gate).is_err());
    assert_eq!(reading(&gate, &accepted.lease).count.held, 7);
}

#[test]
fn authority_and_journal_must_match_the_proposal() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, line) = setup(dir.path());
    let mut f = flight(&gate, line, 0);
    let (batch, _) = f.propose(&gate).unwrap();
    let detached = plan(f.header.clone(), ReceiptEnd::IntentWritten, batch);
    assert!(commit::commit_at(&mut gate, detached, f.judged.times).is_err());
    let (mut changed, _) = f.join(&gate);
    changed.header.for_whom.id = line.0;
    assert!(commit::commit_at(&mut gate, changed, f.judged.times).is_err());
    f.quote.request.generation += 1;
    assert!(f.propose(&gate).is_err());
    f.quote.request.generation -= 1;
    f.issuer.person = Some(line.0);
    assert!(f.propose(&gate).is_err());
    f.issuer.person = Some(f.quote.person);
    f.issued.amount += 1;
    assert!(f.propose(&gate).is_err());
    f.issued.amount -= 1;
    f.facts.sent_under = f.intent.id();
    assert!(f.propose(&gate).is_err());
    f.facts.sent_under = f.intent.sent_under();
    f.judged.power.allowed.line_maxima.insert(line.0, 6);
    assert!(f.propose(&gate).is_err());
    assert_eq!(
        core_line::read_line_count(&gate.store.snapshot(), &line).unwrap(),
        LineCount::default()
    );
}
