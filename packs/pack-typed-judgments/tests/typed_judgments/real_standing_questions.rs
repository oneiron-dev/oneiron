//! The fit's read against the REAL pack `standing-questions` (the crate `pack-standing-questions`, landed, a
//! dev-dependency), not a stand-in of it: its read `standq.labels` is installed in the base host beside this pack, and
//! its forms are compared byte for byte with this pack's copies.

use core_gate::ReceiptEnd;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::scope::Place;
use pack_standing_questions::forms as theirs;
use pack_typed_judgments::forms::{self as ours, AnswerRoute, FitRow};
use pack_typed_judgments::values::Rung;
use pack_typed_judgments::{PACK, body, declaration, kinds, verbs};
use proofs_host::{Build, Vault};

fn place(name: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("judge.real_standq_test"), &[name]))
}

/// Every route this pack's copy can carry, beside the same route of theirs, in the order both declare them.
fn routes() -> Vec<(AnswerRoute, theirs::AnswerRoute)> {
    let rungs = [
        (Rung::Rule, theirs::Rung::Rule),
        (Rung::Head, theirs::Rung::Head),
        (Rung::DecisionWire, theirs::Rung::DecisionWire),
        (Rung::Precision, theirs::Rung::Precision),
        (Rung::LabelRead, theirs::Rung::LabelRead),
        (Rung::Large, theirs::Rung::Large),
    ];
    let mut routes = vec![(AnswerRoute::Rule, theirs::AnswerRoute::Rule)];
    for (o, t) in rungs {
        routes.push((AnswerRoute::Direct { rung: o }, theirs::AnswerRoute::Direct { rung: t }));
        routes.push((AnswerRoute::SteppedUp { rung: o }, theirs::AnswerRoute::SteppedUp { rung: t }));
        routes.push((AnswerRoute::StepUnfinished { rung: o }, theirs::AnswerRoute::StepUnfinished { rung: t }));
        routes.push((AnswerRoute::Selection { rung: o }, theirs::AnswerRoute::Selection { rung: t }));
    }
    routes
}

/// `standq.labels`' request and answer, as this pack writes and reads them, encode byte for byte as the real pack's
/// own forms (`LabelsAsked`, `LabelsShown`, `PlacedLabel`, `LabelRow`, `AnswerRoute`, `Rung`), every field set and
/// every route; a change of either side's form turns this red.
#[test]
fn the_forms_of_standq_labels_are_the_real_packs_byte_for_byte() {
    let asked = ours::LabelsAsked { question: Some("standq.question.0a".into()), version: Some(3), after: Some(vec![7, 0, 9]) };
    let theirs_asked = theirs::LabelsAsked { question: Some("standq.question.0a".into()), version: Some(3), after: Some(vec![7, 0, 9]) };
    assert_eq!(postcard::to_allocvec(&asked).unwrap(), postcard::to_allocvec(&theirs_asked).unwrap(), "standq.labels' request");
    let first = ours::LabelsAsked::default();
    assert_eq!(postcard::to_allocvec(&first).unwrap(), postcard::to_allocvec(&theirs::LabelsAsked { question: None, version: None, after: None }).unwrap(), "the fit's first page");

    let (mut mine, mut real) = (Vec::new(), Vec::new());
    for (i, (route, their_route)) in routes().into_iter().enumerate() {
        let n = u16::try_from(i).unwrap();
        let (answer, fact) = (Id::of(Purpose::new("judge.real_standq_test"), &[b"answer", &[n as u8]]), Id::of(Purpose::new("judge.real_standq_test"), &[b"fact", &[n as u8]]));
        let model = Id::of(Purpose::new("judge.real_standq_test"), &[b"model"]);
        let yes_no = [None, Some(true), Some(false)][i % 3];
        let at = place(&[n as u8]);
        mine.push((at, Some(ours::LabelledAnswer { question: format!("standq.question.{i}"), version: 2 + u32::from(n), answer, fact, label: i % 2 == 0, weight_permille: 1000 - n, chance_permille: 13 * n, route, model, policy: 40 + u32::from(n), yes_no })));
        real.push(theirs::PlacedLabel { place: at, label: Some(theirs::LabelRow { question: format!("standq.question.{i}"), version: 2 + u32::from(n), answer, fact, label: i % 2 == 0, weight_permille: 1000 - n, chance_permille: 13 * n, route: their_route, model, policy: 40 + u32::from(n), yes_no }) });
    }
    mine.push((place(b"unread"), None));
    real.push(theirs::PlacedLabel { place: place(b"unread"), label: None });
    let shown = ours::LabelsShown { labels: mine, next: Some(vec![1, 2, 3]) };
    let theirs_shown = theirs::LabelsShown { labels: real, next: Some(vec![1, 2, 3]) };
    let bytes = postcard::to_allocvec(&theirs_shown).unwrap();
    assert_eq!(postcard::to_allocvec(&shown).unwrap(), bytes, "standq.labels' answer");
    assert_eq!(postcard::from_bytes::<ours::LabelsShown>(&bytes).unwrap(), shown, "their answer reads as this pack's copy");
}

/// The fit's job reads its labels through `standq.labels` of the REAL pack, installed in the base host, nested in its
/// own firing under the pack's Grant. With no label in the vault (none can be written until the core's typed decision
/// lands, need G9) the read is SERVED with no label: the run is applied with no `judge.labels_not_served`, and no fit
/// row stands. Red before the read was wired (every firing ended `judge.labels_not_served`), and red while the
/// pack's Grant does not name `standq.labels` (the nested read is refused and the firing says it was not served).
#[test]
fn the_fit_job_reads_the_real_standq_labels_and_with_no_label_writes_no_fit() {
    let build = Build::default().with_pack(pack_standing_questions::declaration(), pack_standing_questions::body()).with_pack(declaration(), body());
    let mut vault = Vault::open(build);
    vault.install(&pack_standing_questions::declaration());
    let report = vault.install(&declaration());
    let fired: Vec<_> = report.receipts.iter().filter(|r| r.verb == verbs::FIT_RUN && r.actor == pack_holder(&PACK) && !r.under.is_empty()).collect();
    assert_eq!(fired.len(), 1, "the fit job fires at the first tick after the install");
    assert_eq!((fired[0].end.clone(), fired[0].word.clone()), (ReceiptEnd::Applied, None), "the read of the real pack's labels was served");
    assert!(vault.rows_of::<FitRow>(&kinds::TABLE_FIT).is_empty(), "no label, no fit");
}
