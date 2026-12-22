//! A paid read (need WEB-N2) at its own door: once for its act, the first answer to its own act alone, a paid key
//! with no hold on a line, and what the act's row keeps. The act around it is `tests/paid_read.rs` of this crate.

use super::*;
use crate::effect::paid::{FirstAnswer, PaidRead, paid_read_landed, paid_read_of};
use crate::effect::{OfItsAct, read_outside_of_act};
use core_decls::secret::{RequestClass, RequestShape};
use core_pack_api::{FarAnswer, PortCall};
use proofs_harness::proptest::collection::vec;
use proofs_harness::proptest::prelude::{BoxedStrategy, Strategy};
use proofs_harness::used_once::{UsedOnce, at_most_one};
use proofs_harness::{Held, claim, hold};

const STATUS: u16 = 200;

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

/// A key put into custody and marked paid: every use of it needs a hold, but in a paid read no line covers.
fn kept_paid_key(g: &mut Gate) -> core_secret::SecretId {
    let ask = PutAsk {
        place: place(),
        bindings: vec![binding("account")],
        placement: Placement::BearerHeader,
        paid: true,
        by: PutBy::Owner(id("owner")),
        now: Moment(5),
    };
    let value = SecretValue::from_text(FAKE_KEY);
    let kept = core_secret::custody::put(&mut g.keystore, value, ask).expect("it is kept");
    let at = RowKey::by_id(TABLE_CUSTODY, kept.record.id.0);
    let record = Draft::of(at.clone(), KIND_CUSTODY_RECORD, place(), &kept.record);
    commit_rows(g, Batch::new().expect(at, Expected::Absent).put(record), 6);
    kept.record.id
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

fn tables_that_hold(g: &Gate, value: &[u8]) -> Vec<String> {
    let view = g.store.snapshot();
    let rows = view.raw_rows().into_iter();
    rows.filter(|(key, row)| contains(&row.body, value) || contains(&key.key, value))
        .map(|(key, _)| key.table.to_string())
        .collect()
}

/// A key that is marked paid is placed in a paid read that no line covers: the money rule of its row (a search no
/// signed limit covers is sent and recorded). The receipt of its use says so, and no row holds the key or the question.
#[test]
fn a_paid_key_goes_with_a_paid_read_no_line_covers_and_no_row_holds_it() {
    let script = Script::echoing();
    let mut g = gate_that_searches(&script);
    let secret = kept_paid_key(&mut g);
    let bound = binding("account");
    let login = LoginUse {
        login: secret.0,
        account: bound.account,
        destination: bound.destination,
    };
    let request = search(b"when do herons nest", Some(login));
    let (answer, paid) = ask(&mut g, &act("act"), OfItsAct::default(), &request).expect("sent");
    assert!(
        paid && !contains(&answer, FAKE_KEY.as_bytes()),
        "stripped from what it echoed"
    );
    let (_, placed) = script
        .last_wire()
        .header
        .expect("the broker placed the key");
    assert_eq!(placed, format!("Bearer {FAKE_KEY}").into_bytes());
    let used = paid_row(&g, "act")
        .used
        .expect("the receipt of the key's use");
    let core_secret::custody::CustodyReceipt::Used { class, hold, .. } = used else {
        panic!("a use of the key: {used:?}")
    };
    assert_eq!((class, hold), (Some(RequestClass::Pay), None));
    assert_eq!(
        tables_that_hold(&g, FAKE_KEY.as_bytes()),
        Vec::<String>::new()
    );
    assert_eq!(
        tables_that_hold(&g, b"when do herons nest"),
        Vec::<String>::new()
    );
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

/// A read that surely did not leave was not paid for: the act run again sends it.
#[test]
fn a_paid_read_that_surely_did_not_leave_is_sent_by_the_act_run_again() {
    let failed = SendOutcome::Failed {
        why: "no route".into(),
    };
    let script = Script::new().on_send(vec![failed]);
    let mut g = gate_that_searches(&script);
    let request = search(b"grey herons", None);
    let first = ask(&mut g, &act("act"), OfItsAct::default(), &request).expect_err("no route");
    assert_eq!(first.word, words::SEND_FAILED);
    assert!(paid_read_of(&g.store.snapshot(), &CallId(id("act"))).is_none());
    ask(&mut g, &act("act"), OfItsAct::default(), &request).expect("sent now");
    assert_eq!(
        script.sends(),
        2,
        "the port was asked twice, and the far side once"
    );
}

/// A verb declared a read pays nothing: it asks nobody, and keeps no answer for a repeat.
#[test]
fn a_verb_declared_a_read_makes_no_paid_read() {
    let script = Script::new();
    let mut g = gate_that_searches(&script);
    let look = Name::new("mail.look");
    let mut core = Declaration::new(core_pack::CORE, Version::new(0, 0, 1));
    core.body = BodyForm::Compiled;
    core.kinds = crate::kinds::kinds();
    let mut mail = Declaration::new(MAIL, Version::new(1, 0, 0));
    mail.body = BodyForm::Compiled;
    let form = Name::new("mail.message");
    mail.verbs = vec![VerbDecl::read(look.clone(), form.clone(), form)];
    mail.requests = g.tables.requests[&MAIL].clone();
    g.tables = Arc::new(core_pack::put_together(&core, &[mail]).expect("the tables"));
    let h = header("act", look, Origin::Host);
    let refusal = ask(&mut g, &h, OfItsAct::default(), &search(b"q", None)).expect_err("a read");
    assert_eq!((refusal.word, script.sends()), (words::READ_NOT_A_READ, 0));
}

/// An answer that holds what looks like a secret is no row's to keep: the body is handed it once, and the act run
/// again is told that it is not at hand, and sends nothing.
#[test]
fn an_answer_with_a_secret_like_value_is_handed_once_and_kept_nowhere() {
    let leaked = format!("AKIA{}", "ABCDEFGH23456789");
    let page = format!("a page says {leaked} in its text");
    let far = framed(page.as_bytes());
    let script = Script::new().on_send(vec![SendOutcome::Sent { answer: far }]);
    let mut g = gate_that_searches(&script);
    let request = search(b"grey herons", None);
    let (answer, _) = ask(&mut g, &act("act"), OfItsAct::default(), &request).expect("handed");
    assert!(
        contains(&answer, leaked.as_bytes()),
        "the body is handed what was paid for"
    );
    let kept = FirstAnswer::NotKept { status: STATUS };
    assert_eq!(paid_row(&g, "act").answer, Some(kept));
    assert_eq!(
        tables_that_hold(&g, leaked.as_bytes()),
        Vec::<String>::new()
    );
    let again = ask(&mut g, &act("act"), OfItsAct::default(), &request).expect_err("not at hand");
    assert_eq!((again.word, script.sends()), (words::SEND_NOT_CONFIRMED, 1));
}

/// The far side's bytes stay on the act's row only until the act lands (its own kept answer stands for them), or
/// until a row the request was made from is erased.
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
    let kept = Some(FirstAnswer::NotKept { status: STATUS });
    ask(&mut g, &act("lands"), OfItsAct::default(), &request).expect("sent");
    ask(&mut g, &act("made from it"), of_the_act, &request).expect("sent");
    let landed = paid_read_landed(&g.store.snapshot(), &CallId(id("lands")));
    commit_rows(&mut g, landed, 200);
    assert_eq!(left(&g, "lands"), kept);
    assert!(matches!(
        left(&g, "made from it"),
        Some(FirstAnswer::AtHand { .. })
    ));
    let swept = drop_kept_of_row(&g.store.snapshot(), &read);
    commit_rows(&mut g, swept, 210);
    assert_eq!(left(&g, "made from it"), kept);
}

/// LN-5: a paid read goes on the act's one hold. When the act's request after it surely did not leave, the hold is
/// paid all the same, and not given back; when the far side turned the read away, nothing was paid.
#[test]
fn the_hold_of_an_act_that_paid_for_a_read_is_not_given_back_when_its_request_fails() {
    for (status, ends) in [(200, HoldState::Spent), (402, HoldState::GivenBack)] {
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
        let hold = hold_for(&mut g, "act");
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
        let facts = JournalFacts::default();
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
    }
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
