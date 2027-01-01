use super::labelled;
use crate::forms::{FitAsked, FitRow, FitsRun, FitsShown, LabelsAsked, LabelsShown, PlacedLabel};
use crate::{PACK, body, kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::{Axis, Place, ScopeValue};
use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, Stamp, View, Want};
use core_pack_api::{
    ActInput, AnswerNotAtHand, BoundEnvelope, CompiledBody, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall,
};
use proofs_host::models::{Rows, call_of_a_person, encode, id, stamp};
use proofs_host::{decode, frame};

use std::{cell::Cell, collections::BTreeMap};

fn place(path: &str) -> Place {
    match path.split_once('/') {
        Some((world, project)) => Place { project: Axis::One(id(project)), ..place(world) },
        None => Place::whole_world(id(path)),
    }
}

#[derive(Default)]
struct Fits {
    now: u64,
    pages: Cell<usize>,
    rows: Rows,
    labels: Vec<PlacedLabel>,
    failure: Option<InnerCall>,
}

impl CoreCalls for Fits {
    fn call_verb(&self, name: &Name, input: &[u8]) -> InnerCall {
        assert_eq!(*name, verbs::STANDQ_LABELS);
        self.pages.set(self.pages.get() + 1);
        assert!(self.pages.get() <= 5, "label cursor stopped advancing");
        let ask: LabelsAsked = decode(&decode::<ActInput>(input).args);
        assert_eq!((ask.question, ask.version), (None, None));
        let start = ask.after.map_or(0, |cursor| usize::from(cursor[0]));
        if let Some(call) = &self.failure
            && (start > 0 || self.labels.is_empty())
        {
            return call.clone();
        }
        let end = (start + 48).min(self.labels.len());
        let next = (end < self.labels.len()).then(|| vec![u8::try_from(end).unwrap()]);
        InnerCall::Done(encode(&LabelsShown { labels: self.labels[start..end].to_vec(), next }))
    }

    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!()
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        unreachable!()
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
    fn memory(&self) -> &dyn MemoryCalls {
        unreachable!()
    }
}

impl Fits {
    fn seed(&mut self, at: &str, count: u32) {
        let from = self.labels.len() as u32;
        self.labels.extend((from..from + count).map(|i| PlacedLabel {
            place: place(at),
            label: Some(labelled(i, i % 3 != 0, ((i * 37) % 1001) as u16)),
        }));
    }

    fn run(&mut self, manual: Option<&str>) -> (u32, u32, u32) {
        self.pages.set(0);
        self.now += 1;
        let mut cx = call_of_a_person(place(manual.unwrap_or("vault")), self.now, Default::default());
        if manual.is_none() {
            cx.actor = pack_holder(&PACK);
            cx.for_whom = cx.actor;
            cx.scope = ScopeValue::nothing(cx.actor.id, cx.at);
        }
        let reply = body().call(&verbs::FIT_RUN, &cx, &self.rows, &frame(encode(&())), self).unwrap();
        assert_eq!(reply.ends_in, self.failure.as_ref().map(|_| words::LABELS_NOT_SERVED));
        for want in reply.batch.wants {
            match want {
                Want::Put(d) => {
                    self.rows
                        .0
                        .insert(d.key, Row::new(d.kind, d.place, Stamp { when: cx.at, ..stamp("fit") }, d.body));
                }
                Want::Delete(key) => {
                    self.rows.0.remove(&key).unwrap();
                }
                Want::Owe { .. } => panic!("the fit owes no work"),
            }
        }
        let FitsRun { written, removed, unreadable } = decode(&reply.output);
        (written, removed, unreadable)
    }

    fn check(&self, expected: &[(&str, u32)]) {
        assert_eq!(self.rows.0.len(), expected.len());
        let expected: BTreeMap<_, _> = expected.iter().map(|&(p, n)| (place(p), n)).collect();
        for (key, row) in &self.rows.0 {
            assert_eq!(key.table, kinds::TABLE_FIT);
            let fit: FitRow = row.read_in_form().unwrap();
            assert_eq!(fit.fit_pairs + fit.check_pairs, expected[&row.place]);
        }
        let args = frame(encode(&FitAsked { question: "example.question.is_spam".into(), version: None }));
        for at in ["home", "home/desk", "elsewhere", "vault"] {
            let cx = call_of_a_person(place(at), self.now, Default::default());
            let reply = body().call(&verbs::FIT_READ, &cx, &self.rows, &args, self).unwrap();
            let shown: FitsShown = decode(&reply.output);
            let counts: Vec<_> = shown.fits.iter().map(|r| r.fit_pairs + r.check_pairs).collect();
            assert_eq!(counts, expected.get(&cx.place).copied().as_slice(), "{at}");
        }
    }
}

#[test]
fn the_job_writes_each_fit_at_the_place_of_its_labels_and_a_read_is_cut_to_the_calls_place() {
    let mut fits = Fits::default();
    fits.seed("home", 60);
    fits.seed("elsewhere", 80);
    for (manual, written) in [(None, 2), (None, 2), (Some("home"), 1), (Some("vault"), 0)] {
        assert_eq!(fits.run(manual), (written, 0, 0));
        fits.check(&[("home", 60), ("elsewhere", 80)]);
    }
    fits.seed("home/desk", 70);
    assert_eq!(fits.run(None), (3, 0, 0));
    fits.check(&[("home", 60), ("home/desk", 70), ("elsewhere", 80)]);
    fits.labels.retain(|r| r.place != place("home"));
    assert_eq!(fits.run(Some("home")), (0, 1, 0));
    assert_eq!(fits.run(None), (2, 0, 0));
    fits.check(&[("home/desk", 70), ("elsewhere", 80)]);
}

#[test]
fn an_erase_of_every_label_takes_every_fit_whatever_stands_at_another_place() {
    let mut fits = Fits::default();
    fits.seed("home", 60);
    fits.seed("elsewhere", 60);
    assert_eq!(fits.run(None), (2, 0, 0));
    fits.seed("home", 2);
    fits.seed("elsewhere", 20);
    fits.labels[0].label = None;
    assert_eq!(fits.run(None), (1, 0, 1));
    fits.check(&[("home", 60), ("elsewhere", 80)]);
    fits.labels.retain(|r| r.place != place("home"));
    assert_eq!(fits.run(Some("home")), (0, 1, 0));
    fits.check(&[("elsewhere", 80)]);
    fits.labels.clear();
    assert_eq!(fits.run(None), (0, 1, 0));
    fits.check(&[]);
}

#[test]
fn a_read_of_the_labels_that_was_not_served_deletes_no_fit_and_says_so() {
    let mut fits = Fits::default();
    fits.seed("home", 60);
    assert_eq!(fits.run(None), (1, 0, 0));
    for first_page in [false, true] {
        if first_page {
            fits.labels.clear();
        }
        for failure in [
            InnerCall::Refused(Refusal::new(Name::new("gate.power_missing"), "no read power")),
            InnerCall::Held(HeldAct(id("held"))),
            InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld),
            InnerCall::Done(vec![0xff]),
            InnerCall::Done(encode(&LabelsShown { labels: vec![], next: Some(vec![1]) })),
        ] {
            fits.failure = Some(failure);
            assert_eq!(fits.run(None), (0, 0, 0));
            fits.check(&[("home", 60)]);
        }
    }
    fits.failure = None;
    assert_eq!(fits.run(None), (0, 1, 0));
    fits.check(&[]);
}

#[test]
fn a_group_of_a_dozen_labelled_answers_is_fitted_by_the_structural_floor() {
    let mut fits = Fits::default();
    fits.seed("home", 12);
    assert_eq!(fits.run(None), (1, 0, 0));
    fits.check(&[("home", 12)]);
}
