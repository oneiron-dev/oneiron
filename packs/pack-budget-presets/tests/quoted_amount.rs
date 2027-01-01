pub mod support;
use core_pack_api::rows::scope::Moment;
use pack_budget_presets::policy::*;
use support::*;

fn grant() -> Limit {
    Limit { until: Moment(100), zone: "UTC".into(), ..limit(Kind::Authority, 100) }
}

fn worker() -> Scope {
    let mut worker = scope();
    worker.line.provider = "ac".into();
    worker.person = Some(id("worker"));
    worker.tree = Some(id("leaf"));
    worker
}

fn issue(copy: &mut Snapshot, source: &str, limit: Limit) {
    let change = Change {
        spoken_at: Moment(1),
        words: "Keep purchases within this limit.".into(),
        ..document(source, vec![limit])
    };
    let mut acts = Evidence::default();
    let bytes = encode(&change);
    let signed = acts.record_at(person("owner"), Moment(2), &bytes);
    import(copy, &acts, signed, &bytes).unwrap();
}

#[test]
fn another_payers_cash_authority_cannot_authorize_even_zero() {
    let mut copy = Snapshot::default();
    issue(&mut copy, "house", grant());
    let mut scope = worker();
    scope.line.payer = id("other");
    let q = QueryContext { scope: &scope, ancestors: &[], at: Moment(60), line_cap: Some(100), usage: &[] };
    let denied = show_amount(&copy, &q, 0).unwrap();
    assert!(denied.effective.is_empty());
    assert_eq!((denied.room, denied.allowed), (Some(0), false));
}

// Loss guarded: a cash amount is allowed at any size past a matching price ceiling.
#[test]
fn a_matching_time_price_ceiling_denies_an_unpriced_amount_charge() {
    let mut copy = Snapshot::default();
    issue(&mut copy, "house", grant());

    let mut ceiling =
        Limit { kind: Kind::Ceiling, cap: 12, slots: Some(2), max_price: Some(rate(2, 1000)), ..grant() };
    ceiling.scope.person = Some(id("worker"));
    ceiling.scope.tree = Some(id("root"));

    issue(&mut copy, "price", ceiling);
    let q =
        QueryContext { scope: &worker(), ancestors: &[id("root")], at: Moment(60), line_cap: None, usage: &[] };
    let denied = show_amount(&copy, &q, 4).unwrap();
    assert_eq!(
        (denied.quote, denied.room, denied.allowed),
        (4, Some(12), false),
        "the ceiling prices the amount out"
    );
    assert_eq!(denied.effective, copy.history, "the denying limit stays in the evidence");
    assert!(!show_amount(&copy, &q, 0).unwrap().allowed, "an unpriced amount is denied even at zero");
}
