//! A paid read (need WEB-N2) at its own door: once for its act, the first answer to its own act alone, a paid key
//! with no hold on a line, and what the act's row keeps. The act around it is `tests/paid_read.rs` of this crate.

use super::*;
use crate::effect::paid::{FirstAnswer, PaidRead, paid_read_admit, paid_read_landed, paid_read_of};
use crate::effect::{OfItsAct, read_outside_of_act};
use core_decls::secret::{RequestClass, RequestShape};
use core_pack_api::{FarAnswer, PortCall};
use proofs_harness::proptest::collection::vec;
use proofs_harness::proptest::prelude::{BoxedStrategy, Strategy};
use proofs_harness::used_once::{UsedOnce, at_most_one};
use proofs_harness::{Held, claim, hold};

/// The bench with one more row in the table of its pack: a search, which the far side charges for.
fn gate_that_searches(script: &Arc<Script>) -> Gate {
    let mut g = gate(script);
    let mut tables = tables();
    let search = RequestShape {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/search".into(),
        class: RequestClass::Pay,
    };
    let of_mail = tables.requests.entry(MAIL).or_default();
    of_mail.shapes.push(search);
    g.tables = Arc::new(tables);
    g
}

fn search(question: &[u8], login: Option<LoginUse>) -> Vec<u8> {
    let frame = RequestFrame {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/search".into(),
        body: question.to_vec(),
        login,
        ..RequestFrame::default()
    };
    frame.encode()
}

fn act(call: &str) -> ActHeader {
    header(call, MAIL_SEND, Origin::Host)
}

/// The read outside of the act `h`, as its body asks for it: its answer, and whether it was a paid one.
fn ask(
    g: &mut Gate,
    h: &ActHeader,
    of_the_act: OfItsAct<'_>,
    request: &[u8],
) -> Result<(Vec<u8>, bool), Refusal> {
    let operation = PortCall::new(SMTP, Name::new("mail.smtp.search"));
    let now = times(100);
    read_outside_of_act(g, h, of_the_act, &operation, 0, request, false, now)
        .map(|read| (read.answer, read.paid))
}

fn paid_row(g: &Gate, call: &str) -> PaidRead {
    paid_read_of(&g.store.snapshot(), &CallId(id(call))).expect("the act's paid read")
}

/// The first answer is its own act's: the id told by another person, or for another request, is given nothing of it
/// and sends nothing.
#[test]
fn a_first_answer_is_handed_to_its_own_act_and_its_own_request_alone() {
    let script = Script::new();
    let mut g = gate_that_searches(&script);
    let request = search(b"grey herons", None);
    let first = ask(&mut g, &act("act"), OfItsAct::default(), &request).expect("sent");
    let again = ask(&mut g, &act("act"), OfItsAct::default(), &request).expect("handed again");
    assert_eq!((again, script.sends()), (first, 1));
    let of_eve = ActHeader {
        actor: person("eve"),
        ..act("act")
    };
    let hers = ask(&mut g, &of_eve, OfItsAct::default(), &request).expect_err("another actor");
    assert_eq!(hers.word, crate::words::CALL_ID_REUSED);
    let other = search(b"night herons", None);
    let second = ask(&mut g, &act("act"), OfItsAct::default(), &other).expect_err("a second read");
    assert_eq!(second.word, words::TOO_MANY_REQUESTS, "one act pays once");
    assert_eq!(script.sends(), 1);
}

/// LN-5 & Defect 6: a paid read goes on the act's one hold. When a subsequent journalled effect fails
/// before sending, settlement charges the paid read's stated cost (7, releasing 43 of a 50 hold),
/// charges the full hold when no actual cost was stated (LN-3), and gives back the hold on a 402.
#[test]
fn the_hold_of_an_act_that_paid_for_a_read_is_not_given_back_when_its_request_fails() {
    for (status, paid_charge, ends, expected_charged, expected_reported) in [
        (200, Some(7), HoldState::Spent, 7, Some(7)),
        (200, None, HoldState::Spent, 50, None),
        (402, Some(7), HoldState::GivenBack, 0, None),
    ] {
        let answer = FarAnswer {
            status,
            ..Default::default()
        };
        let read = SendOutcome::Sent {
            answer: answer.encode(),
        };
        let failed = SendOutcome::Failed {
            why: "no route".into(),
        };
        let script = Script::new().on_send(vec![read, failed]);
        let mut g = gate_that_searches(&script);
        let unit = Unit::new(UnitClass::Cash, Name::new("usd"));
        let spec = LineSpec {
            payer: id("payer"),
            unit: unit.clone(),
            place: place(),
            issuer: None,
        };
        let here = ThisMachine {
            machine: MachineId(g.machine),
            machines: &g.folded.machine,
        };
        let (line, batch) = core_line::open_line(
            &g.store.snapshot(),
            &here,
            &spec,
            id(&format!("line-{status}-{paid_charge:?}")),
        )
        .expect("a line opens");
        commit_rows(&mut g, batch, 10);
        let here = ThisMachine {
            machine: MachineId(g.machine),
            machines: &g.folded.machine,
        };
        let ask_hold = HoldRequest {
            line,
            amount: 50,
            unit: unit.clone(),
            held_for: HeldFor::Act(id("act")),
        };
        let HoldAnswer::Held { batch, hold } =
            core_line::hold(&g.store.snapshot(), &here, &ask_hold, Cap::AtMost(50), None)
                .expect("a hold of 50")
        else {
            panic!("this machine is the issuer");
        };
        commit_rows(&mut g, batch, 11);
        let hold = hold.hold;
        let of_the_act = OfItsAct {
            hold: Some(hold),
            ..OfItsAct::default()
        };
        ask(
            &mut g,
            &act("act"),
            of_the_act,
            &search(b"grey herons", None),
        )
        .expect("answered");
        assert_eq!(
            paid_row(&g, "act").hold,
            Some(hold),
            "it went on the act's hold"
        );
        let facts = JournalFacts {
            paid_charge,
            ..JournalFacts::default()
        };
        journal_act(
            &mut g,
            &act("act"),
            &[request(b"hello")],
            Some(hold),
            &facts,
            110,
        );
        tick(&mut g, 1_000);
        let outcome = intent(&g, key("act", 0)).outcome;
        assert!(
            matches!(outcome, Some(IntentOutcome::Failed { .. })),
            "{outcome:?}"
        );
        assert_eq!(
            hold_state(&g, &hold),
            ends,
            "the read was answered {status}"
        );
        let row = core_line::read_hold_row(&g.store.snapshot(), &hold).expect("hold row");
        assert_eq!(
            (row.charged, row.reported),
            (expected_charged, expected_reported),
            "status={status} paid_charge={paid_charge:?}"
        );
        if ends == HoldState::Spent && paid_charge == Some(7) {
            let here = ThisMachine {
                machine: MachineId(g.machine),
                machines: &g.folded.machine,
            };
            let rest = HoldRequest {
                line,
                amount: 43,
                unit,
                held_for: HeldFor::Act(id("remainder")),
            };
            assert!(
                matches!(
                    core_line::hold(&g.store.snapshot(), &here, &rest, Cap::AtMost(50), None),
                    Ok(HoldAnswer::Held { .. })
                ),
                "43 of 50 must be released after settling at 7"
            );
        }
    }
}

/// Defect 3: an unrelated act (different verb, actor, or request digest) cannot admit or clear a
/// pending paid-read row reserved for its owning act.
#[test]
fn pending_paid_read_rejects_unrelated_act_and_preserves_first_answer() {
    let script = Script::new();
    let mut g = gate_that_searches(&script);
    let own = act("reserved");
    let req_digest = id("own-request");
    let of_the_act = OfItsAct {
        act_request: Some(req_digest),
        ..OfItsAct::default()
    };
    ask(&mut g, &own, of_the_act, &search(b"herons", None)).expect("sent");
    let view = g.store.snapshot();
    paid_read_admit(
        &view,
        &own.call,
        &own.verb,
        own.actor,
        own.for_whom,
        own.place,
        req_digest,
    )
    .expect("same act admitted");
    for (verb, actor, req) in [
        (Name::new("mail.other"), own.actor, Some(req_digest)),
        (own.verb.clone(), person("eve"), Some(req_digest)),
        (own.verb.clone(), own.actor, Some(id("other-request"))),
        (own.verb.clone(), own.actor, None),
    ] {
        if let Some(req_id) = req {
            let err = paid_read_admit(
                &view,
                &own.call,
                &verb,
                actor,
                own.for_whom,
                own.place,
                req_id,
            )
            .expect_err("unrelated act rejected");
            assert_eq!(err.word, crate::words::CALL_ID_REUSED);
        }
        let noop = paid_read_landed(&view, &own.call, &verb, actor, own.for_whom, own.place, req);
        assert!(
            noop.is_empty(),
            "unrelated act must not clear pending paid answer"
        );
    }
    assert!(matches!(
        paid_row(&g, "reserved").answer,
        Some(FirstAnswer::AtHand { .. })
    ));
}

// Guards against a paid answer staying after its act lands or its source row is erased.
#[test]
fn the_first_answer_leaves_its_row_when_the_act_lands_and_with_an_erased_row_it_was_made_from() {
    let script = Script::new();
    let mut g = gate_that_searches(&script);
    let read = core_line::hold_key(&hold_for(&mut g, "a row to read"));
    let version = g
        .store
        .snapshot()
        .get(&read)
        .expect("a stored row")
        .version();
    let made_from = [(read.clone(), version)];
    let of_the_act = OfItsAct {
        read: &made_from,
        ..OfItsAct::default()
    };
    let request = search(b"grey herons", None);
    let left = |g: &Gate, call: &str| paid_row(g, call).answer;
    let kept = Some(FirstAnswer::NotKept { status: 200 });
    let lands = act("lands");
    ask(&mut g, &lands, OfItsAct::default(), &request).expect("sent");
    ask(&mut g, &act("made from it"), of_the_act, &request).expect("sent");
    let landed = paid_read_landed(
        &g.store.snapshot(),
        &lands.call,
        &lands.verb,
        lands.actor,
        lands.for_whom,
        lands.place,
        None,
    );
    commit_rows(&mut g, landed, 200);
    assert_eq!(left(&g, "lands"), kept);
    assert!(matches!(
        left(&g, "made from it"),
        Some(FirstAnswer::AtHand { .. })
    ));
    let swept = crate::effect::drop_kept_of_row(&g.store.snapshot(), &read);
    commit_rows(&mut g, swept, 210);
    assert_eq!(left(&g, "made from it"), kept);
}

/// H3, used once: the paid read of ONE act. Its takers are the persons and the requests the act's id is told with;
/// the far side answers every request it is sent with another answer.
struct PaidReadOfOneAct;

struct Asked(Gate, Arc<Script>);

impl std::fmt::Debug for Asked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a far side asked {} times", self.1.sends())
    }
}

/// A far side that answers its N-th request "answer N", and the bench that asks it.
fn a_far_side_that_counts() -> Asked {
    let answers = (0..16).map(|n| SendOutcome::Sent {
        answer: framed(format!("answer {n}").as_bytes()),
    });
    let script = Script::new().on_send(answers.collect());
    Asked(gate_that_searches(&script), script)
}

impl UsedOnce for PaidReadOfOneAct {
    type Held = Asked;
    type Taker = (bool, bool);
    type Outcome = Vec<u8>;

    fn fresh() -> Asked {
        a_far_side_that_counts()
    }

    fn takers() -> BoxedStrategy<(bool, bool)> {
        use proofs_harness::proptest::prelude::any;
        (any::<bool>(), any::<bool>()).boxed()
    }

    fn take(Asked(g, _): &mut Asked, (ada, herons): &(bool, bool)) -> Option<Vec<u8>> {
        let told = ActHeader {
            actor: person(if *ada { "ada" } else { "eve" }),
            ..act("act")
        };
        let request = search(if *herons { b"herons" } else { b"egrets" }, None);
        let answer = ask(g, &told, OfItsAct::default(), &request);
        answer.ok().map(|(answer, _)| answer)
    }
}

proofs_harness::join!(h3_the_paid_read_of_one_act: at_most_one::<PaidReadOfOneAct>());

/// What became of one request at the far side.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ends {
    /// It surely did not leave: nothing was charged.
    NeverLeft,
    /// It left, and nobody can tell what the far side did.
    Unknown,
    /// The far side answered, with this status.
    Answered(u16),
}

impl Ends {
    fn any() -> BoxedStrategy<Ends> {
        let all = [
            Ends::NeverLeft,
            Ends::Unknown,
            Ends::Answered(200),
            Ends::Answered(429),
        ];
        proofs_harness::proptest::sample::select(all.to_vec()).boxed()
    }

    fn outcome(self) -> SendOutcome {
        match self {
            Ends::NeverLeft => SendOutcome::Failed {
                why: "no route".into(),
            },
            Ends::Unknown => SendOutcome::Unknown,
            Ends::Answered(status) => SendOutcome::Sent {
                answer: FarAnswer {
                    status,
                    ..Default::default()
                }
                .encode(),
            },
        }
    }
}

/// Whatever the far side does with each request and however often the act runs: at most one request of the act
/// reaches the far side, and every run after it is handed that request's answer, or is refused when it has none.
fn at_most_one_request_is_charged() -> Held {
    let cases = (vec(Ends::any(), 8), 1..8usize);
    hold("H3 used once", cases, |(ends, runs)| {
        let script = Script::new().on_send(ends.iter().map(|end| end.outcome()).collect());
        let mut g = gate_that_searches(&script);
        let request = search(b"grey herons", None);
        for _ in 0..runs {
            let before = script.sends();
            let answer = ask(&mut g, &act("act"), OfItsAct::default(), &request);
            let asked = &ends[..script.sends()];
            let reached: Vec<&Ends> = asked
                .iter()
                .filter(|end| **end != Ends::NeverLeft)
                .collect();
            claim(reached.len() <= 1, "a second request reached the far side")?;
            let status = answer.map(|(far, _)| FarAnswer::read(&far).expect("its form").status);
            match reached.first() {
                Some(Ends::Answered(first)) => claim(status == Ok(*first), "another answer")?,
                Some(_) => claim(status.is_err(), "an answer nobody gave")?,
                None => claim(script.sends() == before + 1, "an unsent read was not tried")?,
            }
        }
        Ok(())
    })
}

proofs_harness::join!(h3_one_request_of_an_act_is_charged: at_most_one_request_is_charged());
