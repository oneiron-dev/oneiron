//! A checker files a candidate through the Gate: each filing is a new revision, its evidence stands in one row that
//! goes with its record, and a request that was admitted stays closed for good.

mod laboratory;

use core_gate::types::CallAnswer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use laboratory::*;
use pack_release::admission::{Pair, prepare};
use pack_release::filing::{Filing, ResultKind, file, kinds};
use pack_release::inspection::{Inspection, Lookup, read};
use pack_release::requirements::{REQUIRED, key};
use pack_release::rows::{DETAIL, HEAD, Head, detail_key, head_key};
use proofs_host::{Build, LetIn, Vault, decode, holds, refused};

const FORM: Name = Name::new("release.form.any");
const ROWS: Name = Name::new("release.rows");
const FILE: Name = Name::new("release.file");
const READ: Name = Name::new("release.read");
const PUBLISH: Name = Name::new("release.publish");
/// Files the first filing by an inner act once the second one's answer is made.
const RACE: Name = Name::new("release.test.race");
/// Writes a head that does not read.
const BREAK: Name = Name::new("release.test.break");

/// The crate is a library: this is the pack that calls it.
struct Pack(Declaration);

fn pack() -> Declaration {
    let mut d = Declaration::new(Name::new("release"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = kinds();
    d.keys = vec![key()];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let write = |name, undo| VerbDecl::write(name, FORM, FORM, REVERSIBLE_WORK, undo, &[ROWS]);
    d.verbs = vec![
        VerbDecl::read(READ, FORM, FORM),
        write(PUBLISH, Undo::OneWay),
    ];
    d.verbs
        .extend([FILE, RACE, BREAK].map(|name| write(name, Undo::Unstated)));
    let words = [
        "invalid",
        "policy",
        "closed",
        "missing",
        "stale",
        "publisher",
        "parts",
        "verdict",
    ];
    let words = words.map(|word| Name::parse(&format!("release.{word}")).unwrap());
    d.words.error_words = words.into();
    d.words.receipt_words = vec![Name::new("release.ready")];
    d.words.purposes = vec![Name::new("release.record_origin")];
    d.grant_asked.powers = [FILE].into();
    d
}

impl CompiledBody for Pack {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        if *name == READ {
            return read(cx, view, decode(&args));
        }
        if *name == PUBLISH {
            return Ok(prepare(cx, view, decode(&args))?.answer);
        }
        if *name == FILE {
            return file(cx, view, core, decode(&args));
        }
        if *name == BREAK {
            let head = Draft::new(
                head_key(cx.place, decode(&args)),
                HEAD,
                cx.place,
                vec![0xFF],
            );
            let batch = Batch::new().put(head);
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        let (inner, outer): (Filing, Filing) = decode(&args);
        let answer = file(cx, view, core, outer)?;
        let inner = ActInput {
            args: postcard::to_allocvec(&inner).unwrap(),
            ..ActInput::default()
        };
        assert!(matches!(
            core.call_verb(&FILE, &inner.encode()),
            InnerCall::Done(_)
        ));
        Ok(answer)
    }
}

struct Desk {
    v: Vault,
    /// Two places of two projects, and who files at both.
    p: Place,
    q: Place,
    checker: LetIn,
    publisher: LetIn,
}

fn desk() -> Desk {
    let mut v = Vault::open(Build::default().with_pack(pack(), Pack(pack())));
    v.install(&pack());
    v.never_ask_for_reversible_work();
    let [p, q] = ["p", "q"].map(|name| Place {
        facet: Axis::One(id(name)),
        ..v.start_project(name, id("world"))
    });
    let mut seat = |label, powers: &[Name]| {
        let who = v.let_in(label, None);
        for at in [p, q] {
            v.give(Holder::person(who.person), None, powers, Reach::At(at));
        }
        who
    };
    let checker = seat("checker", &[FILE]);
    let publisher = seat("publisher", &[PUBLISH, READ, powers::READ]);
    Desk {
        v,
        p,
        q,
        checker,
        publisher,
    }
}

impl Desk {
    fn filing(&self, at: Place, request: &str, label: &str, parts: &[&str]) -> Filing {
        filing(at, id(request), self.publisher.person.0, label, parts)
    }
    fn files(&mut self, at: Place, filing: &Filing) -> Pair {
        self.v.done_by(Some(self.checker.key), FILE, filing, at)
    }
    fn sees(&mut self, at: Place, request: &str) -> Inspection {
        let lookup = Lookup {
            request: id(request),
        };
        self.v.done_by(Some(self.publisher.key), READ, &lookup, at)
    }
    /// The filing is refused with this word, which tells nothing of it, and nothing of it is kept.
    #[track_caller]
    fn no(&mut self, at: Place, filing: &Filing, word: &str) {
        let answer = self.v.call_as(&self.checker.key, FILE, filing, at);
        self.nothing(answer, filing, word);
    }
    #[track_caller]
    fn nothing(&mut self, answer: CallAnswer, filing: &Filing, word: &str) {
        let refusal = refused(answer);
        let payload = &filing.manifest.payload;
        assert!(
            refusal.word.as_str() == word && !refusal.why.contains(payload),
            "{refusal}"
        );
        assert!(self.holding(filing).is_empty());
    }
    /// The pack's and the memory's tables that hold the filing's payload.
    fn holding(&mut self, filing: &Filing) -> Vec<Name> {
        let payload = filing.manifest.payload.as_bytes();
        let own = |key: &RowKey| {
            ["release.", "memory."]
                .iter()
                .any(|own| key.table.as_str().starts_with(own))
        };
        let rows = self.v.rows_and_reopen().into_iter();
        let rows = rows.filter(|(key, row)| own(key) && holds(&row.body, payload));
        rows.map(|(key, _)| key.table).collect()
    }
}

#[test]
fn checker_files_and_replaces_atomically() {
    let mut d = desk();
    let (p, q) = (d.p, d.q);
    let first = d.filing(p, "one", "v1", &["scan", "owner-card"]);
    d.no(p, &first, "release.policy");
    d.v.put_setting(
        REQUIRED,
        policy(&[(Place::whole_world(p.world), &["scan"])]),
    );
    d.no(p, &first, "release.policy");
    d.v.put_setting(
        REQUIRED,
        policy(&[(p, &["scan", "owner-card", "pictures"]), (q, &[])]),
    );
    let mut bad = first.clone();
    bad.manifest.source = "AA".repeat(32);
    d.no(p, &bad, "release.invalid");

    // Incomplete and with a hit it is still filed as it is, in order; its evidence stands in its detail alone.
    let hit = judged(p, first.manifest, ResultKind::Hit);
    let one = d.files(p, &hit);
    let seen = d.sees(p, "one");
    assert_eq!(
        (seen.revision, seen.filed_by, seen.ready_by),
        (one.revision, d.checker.person.0, None)
    );
    assert_eq!(seen.required, ["owner-card", "pictures", "scan"]);
    assert_eq!(
        (
            seen.filing.manifest.parts[0].name.as_str(),
            seen.filing.verdict
        ),
        ("owner-card", hit.verdict.clone())
    );
    assert_eq!(d.holding(&hit), [DETAIL]);
    // Who may read filings and no memory is not shown it.
    let blind = d.v.let_in("blind", None);
    d.v.give(Holder::person(blind.person), None, &[READ], Reach::At(p));
    let lookup = Lookup { request: id("one") };
    let hidden = refused(d.v.call_as(&blind.key, READ, &lookup, p));
    assert_eq!(hidden.word.as_str(), "release.missing");
    let two = d.files(p, &hit);
    assert_ne!(two.revision, one.revision);
    assert_eq!(
        (d.sees(p, "one").revision, d.holding(&hit).len()),
        (two.revision, 2)
    );
    let at_q = d.filing(q, "one", "at q", &[]);
    let at_q = d.files(q, &at_q);
    assert_eq!(d.sees(q, "one").revision, at_q.revision);

    // Of two filings made from one read, first or in place of another, the later one is lost whole.
    for round in ["first", "in place"] {
        let [inner, outer] = ["inner", "outer"]
            .map(|side| d.filing(p, "race", &format!("{round} {side}"), &["scan"]));
        let answer = d.v.owner_answer(RACE, &(&inner, &outer), p);
        d.nothing(answer, &outer, "gate.stale");
        assert_eq!(
            d.sees(p, "race").filing.manifest.payload,
            inner.manifest.payload
        );
    }
    // A head that does not read is not a request without one.
    let _ = d.v.owner_answer(BREAK, &id("broken"), p);
    let broken = d.filing(p, "broken", "broken", &["scan"]);
    d.no(p, &broken, "release.invalid");
}

#[test]
fn closed_fence_survives_erasure() {
    let mut d = desk();
    let p = d.p;
    d.v.put_setting(REQUIRED, policy(&[(p, &["scan"])]));
    let clean = d.filing(p, "closed", "clean", &["scan"]);
    let pair = d.files(p, &clean);
    let _: Pair = d.v.done_by(Some(d.publisher.key), PUBLISH, &pair, p);
    assert_eq!(d.sees(p, "closed").ready_by, Some(d.publisher.person.0));
    let again = d.filing(p, "closed", "again", &["scan"]);
    d.no(p, &again, "release.closed");
    d.v.erase(&record_key(RecordId(pair.revision)), p);
    assert!(d.holding(&clean).is_empty());
    let rows = d.v.rows_and_reopen();
    let row = |key: RowKey| rows.iter().find(|(own, _)| *own == key).map(|(_, row)| row);
    assert!(row(detail_key(pair.revision)).is_none());
    let head: Head = row(head_key(p, id("closed")))
        .unwrap()
        .read_in_form()
        .unwrap();
    assert_eq!(head.ready_by, Some(d.publisher.person.0));
    d.no(p, &again, "release.closed");

    // An erased filing that was not admitted leaves its request open.
    let waits = d.filing(p, "open", "waits", &["scan"]);
    let pair = d.files(p, &waits);
    d.v.erase(&record_key(RecordId(pair.revision)), p);
    let next = d.files(p, &waits);
    assert_eq!(d.sees(p, "open").revision, next.revision);
}
