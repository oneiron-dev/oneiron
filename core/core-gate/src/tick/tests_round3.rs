use super::*;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::walk::bench::at;
use core_secret::Keystore;

#[test]
fn t12_a_telling_the_entry_refuses_ends_its_try_failed_and_the_gate_tries_it_no_more() {
    use crate::effect::rows::{ToldTo, intent_draft, read_intent};
    use crate::effect::{IntentKey, IntentOutcome, IntentState, OutsideRequest};
    let mut g = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(0))
        .start(Start::NoRootYet)
        .first_person("the first person")
        .open()
        .unwrap();
    let _ = g.tick(at(10), TickBudget::default());
    let entry = Name::new("people.read");
    assert!(g.verbs.get(&entry).is_some(), "a verb of the core is in the table of verbs");
    // An act that sent one request, as its commit and the commit of its outcome leave it.
    let header = crate::open::plan_of(
        CallId::of(&[b"an act that sent"]),
        Name::new("test.send"),
        Holder::machine(g.machine),
        Origin::Host,
        ReceiptEnd::Applied,
        Batch::new(),
    ).header;
    let key = IntentKey { call: header.call, number: 0 };
    let request = OutsideRequest::new(Name::new("test.port"), b"a request".to_vec());
    let journalled = crate::effect::journal(&g.store.snapshot(), &header, &[request], None, at(20)).expect("the intent journals");
    let c = CoreCommit::new(&g, VERB_TICK, b"the act").batch(journalled);
    land(&mut g, c, at(20)).expect("the act's commit lands");
    let view = g.store.snapshot();
    let mut row = read_intent(&view, &key).expect("the intent reads").expect("the intent is stored");
    row.state = IntentState::Closed;
    row.outcome = Some(IntentOutcome::Sent { answer: b"taken".to_vec() });
    row.told = Some(ToldTo { pack: core_pack::CORE, entry });
    let request_key = key.bytes();
    let owed = core_run::OwedOutcome {
        request_key: &request_key,
        place: row.place,
        named: std::collections::BTreeSet::new(),
        started_under: core_run::StartedUnder { act: header.call.0, grant: None },
    };
    let (first_try, owed) = core_run::owe_outcome(&view, &due::run_here(&g, Moment(30)), owed, lease_ms(&g).expect("the lease")).expect("the outcome is owed");
    drop(view);
    let mut c = CoreCommit::new(&g, VERB_TICK, b"the outcome").batch(Batch::new().put(intent_draft(&row)).and(owed));
    c.clear = g.store.markers(&crate::kinds::WORK_INTENT_OPEN);
    land(&mut g, c, at(30)).expect("the outcome's commit lands");

    let report = g.tick(at(40), TickBudget::default());
    assert_eq!(report.refused.iter().filter(|r| r.word == crate::words::NO_SUCH_VERB).count(), 1, "{:?}", report.refused);
    let told = |r: &Receipt| r.verb.as_str() == "gate.outcome_told";
    assert_eq!(report.receipts.iter().filter(|r| told(r)).count(), 3, "the claim, the start and the failed end, each with its receipt");
    let tr = core_run::read_try(&g.store.snapshot(), first_try).expect("the try of the telling");
    assert_eq!(tr.state(), core_run::TryState::Closed);
    assert_eq!(core_run::outcomes_owed(&g.store.snapshot()).len(), 1, "the outcome stands and stays owed");

    let later = g.tick(at(50), TickBudget::default());
    assert!(later.refused.iter().all(|r| r.word != crate::words::NO_SUCH_VERB) && !later.receipts.iter().any(told), "{:?}", later.refused);
    let work = core_run::read_work(&g.store.snapshot(), core_run::owed_work(&request_key)).expect("the owed work");
    assert_eq!(work.latest().map(|t| t.id), Some(first_try), "no further try was made");
    assert_eq!(core_run::outcomes_owed(&g.store.snapshot()).len(), 1);
}
