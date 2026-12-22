//! An outside verdict is a filing on a request: about exactly the subject asked, by a referee the Owner names for it,
//! each taking the place of the one before; what stands is read from the filings and the Owner's present word.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_program::forms::ReviewDecision::{Approve, Reject};
use pack_program::forms::ReviewPhase::{Ahead, Audit, Clearance, Count, Hand, PacketGo, Proof};
use pack_program::forms::ReviewStatus::{Cleared, Dissent, Pending, Stale};
use pack_program::forms::*;
use pack_program::{body, declaration, keys, verbs, words};
use proofs_host::{Build, LetIn, Vault, refused};

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.review"), &[name.as_bytes()])
}

struct Case {
    v: Vault,
    place: Place,
}

impl Case {
    /// The Owner names who judges what.
    fn policy(&mut self, rules: &[ReviewRule]) {
        let rules = serde_json::to_string(rules).unwrap();
        self.v.put_setting(keys::REVIEW_POLICY, Value::Text(rules));
    }

    fn writes(&mut self, who: LetIn, args: &ReviewArgs) -> Id {
        let told: ReviewReceipt = self
            .v
            .done_by(Some(who.key), verbs::REVIEW, args, self.place);
        told.id
    }

    #[track_caller]
    fn no(&mut self, who: LetIn, args: &ReviewArgs) {
        let refusal = refused(self.v.call_as(&who.key, verbs::REVIEW, args, self.place));
        assert_eq!(refusal.word, words::REVIEW_REFUSED);
    }

    fn reads(&mut self, who: LetIn, request: Id) -> ReviewSeen {
        let read = ReviewRead { request };
        self.v
            .done_by(Some(who.key), verbs::REVIEW_READ, &read, self.place)
    }
}

#[test]
fn lane_piece() {
    let place = Place::whole_world(id("world"));
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v.never_ask_for_reversible_work();
    let [issuer, referee, reader] = ["issuer", "referee", "reader"].map(|label| {
        let who = v.let_in(label, Some(place));
        let holder = core_pack_api::decls::grant::Holder::person(who.person);
        let powers = [verbs::REVIEW, verbs::REVIEW_READ];
        v.give(holder, None, &powers, core_grant::Reach::At(place));
        who
    });
    let mut c = Case { v, place };
    let subject = ReviewSubject {
        work: "outside-review".into(),
        phase: Hand,
        place,
        task: id("task"),
        attempt: id("attempt"),
        base: "a".repeat(40),
        hand_in: "b".repeat(40),
        manifest: vec![id("proof"), id("result")],
        checker: id("checker"),
        policy: id("policy"),
    };
    let ask = |subject: ReviewSubject| ReviewArgs::Request {
        key: id("ask"),
        subject,
    };
    let but = |change: fn(&mut ReviewSubject)| {
        let mut other = subject.clone();
        change(&mut other);
        other
    };
    type Change = fn(&mut ReviewSubject);
    let other_place: Change = |subject| subject.place = Place::whole_world(id("other"));
    let malformed: [Change; 5] = [
        |s| s.work = "hidden/path".into(),
        |s| s.manifest.clear(),
        |s| s.base = "abc".into(),
        |s| s.hand_in = "z".repeat(40),
        other_place,
    ];
    for malformed in malformed {
        c.no(issuer, &ask(but(malformed)));
    }
    let request = c.writes(issuer, &ask(subject.clone()));
    assert_eq!(c.writes(issuer, &ask(subject.clone())), request);
    assert_ne!(c.writes(referee, &ask(subject.clone())), request);
    let seen = c.reads(reader, request);
    assert_eq!(
        (seen.issuer, seen.status, seen.effective),
        (issuer.person.0, Pending, None)
    );

    let file = |key: &str, subject: &ReviewSubject, decision, supersedes| ReviewArgs::File {
        key: id(key),
        request,
        issuer: issuer.person.0,
        subject: subject.clone(),
        decision,
        supersedes,
    };
    let first = file("first", &subject, Reject, None);
    let rule = |phase, place, policy, referee: LetIn| ReviewRule {
        place,
        phase,
        policy,
        referee: referee.person.0,
    };
    let policy = subject.policy;
    let phases = [PacketGo, Proof, Ahead, Clearance, Audit, Count];
    let mut others = phases
        .map(|phase| rule(phase, place, policy, referee))
        .to_vec();
    others.push(rule(Hand, place, policy, issuer));
    others.push(rule(Hand, Place::whole_world(id("other")), policy, referee));
    others.push(rule(Hand, place, id("another policy"), referee));
    c.policy(&others);
    c.no(issuer, &file("self", &subject, Approve, None));
    c.no(referee, &first);
    c.policy(&[rule(Hand, place, policy, referee)]);
    let of_another: [Change; 9] = [
        |s| s.work = "another".into(),
        |s| s.phase = Proof,
        |s| s.task = id("other"),
        |s| s.attempt = id("other"),
        |s| s.base = s.hand_in.clone(),
        |s| s.hand_in = s.base.clone(),
        |s| s.manifest.reverse(),
        |s| s.checker = id("other"),
        |s| s.policy = id("other"),
    ];
    for of_another in of_another {
        c.no(referee, &file("first", &but(of_another), Reject, None));
    }
    c.no(referee, &file("first", &subject, Reject, Some(request)));
    let no = c.writes(referee, &first);
    let seen = c.reads(reader, request);
    assert_eq!((seen.status, seen.effective), (Dissent, Some(no)));
    c.no(referee, &file("next", &subject, Approve, None));
    c.no(referee, &file("first", &subject, Approve, Some(no)));
    let next = file("next", &subject, Approve, Some(no));
    let yes = c.writes(referee, &next);
    let seen = c.reads(reader, request);
    assert_eq!((seen.status, seen.effective), (Cleared, Some(yes)));
    let history = seen
        .history
        .iter()
        .map(|one| (one.id, one.reviewer, one.supersedes));
    let by = referee.person.0;
    assert_eq!(
        history.collect::<Vec<_>>(),
        [(no, by, None), (yes, by, Some(no))]
    );

    c.v.reopen();
    assert_eq!(
        (c.writes(referee, &first), c.writes(referee, &next)),
        (no, yes)
    );
    c.no(referee, &file("fork", &subject, Reject, Some(no)));
    assert_eq!(c.reads(reader, request), seen);
    c.policy(&[]);
    c.no(referee, &file("fresh", &subject, Approve, Some(yes)));
    assert_eq!(c.writes(referee, &next), yes);
    let seen = c.reads(reader, request);
    assert_eq!((seen.status, seen.effective), (Stale, None));
}
