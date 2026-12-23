use core_pack_api::{
    SigningAct,
    base::{Id, Purpose, register::Name},
    decls::grant::Holder,
    rows::scope::{Moment, Place},
};
use pack_budget_presets::policy::*;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.quote.identity"), &[name.as_bytes()])
}

struct Evidence {
    signed: SigningAct,
    payload: Vec<u8>,
}

impl Acts for Evidence {
    fn authenticate(&self, act: Id, payload: &[u8]) -> Option<SigningAct> {
        (self.signed.act == act && self.payload == payload).then_some(self.signed)
    }

    fn owners_at(&self, act: Id) -> Vec<Id> {
        assert_eq!(act, self.signed.act);
        vec![id("owner")]
    }
}

fn issue(copy: &mut Snapshot, source: &str, limit: Limit) {
    let change = Change {
        source: source.into(),
        place: limit.scope.place,
        revision: 1,
        replaces: None,
        words: "Keep purchases within this limit.".into(),
        spoken_at: Moment(1),
        limits: vec![limit],
    };
    let payload = postcard::to_allocvec(&change).unwrap();
    let who = Holder::person(id("owner"));
    let at = Moment(2);
    let signer = postcard::to_allocvec(&(who, at)).unwrap();
    let act = Id::of(Purpose::new("test.quote.act"), &[&signer, &payload]);
    let evidence = Evidence {
        signed: SigningAct { who, at, act },
        payload,
    };
    import(copy, &evidence, act, &evidence.payload).unwrap();
}

fn grant() -> Limit {
    Limit {
        scope: Scope {
            line: LineKey {
                provider: "Acorn".into(),
                payer: id("house"),
                class: Class::Cash,
                unit: Name::new("usd.cent"),
            },
            place: Place::whole_world(id("home")),
            account: None,
            person: None,
            tree: None,
            project: None,
            purpose: None,
        },
        aliases: vec!["ac".into()],
        owner: id("owner"),
        kind: Kind::Authority,
        from: Moment(10),
        until: Moment(100),
        zone: "UTC".into(),
        windows: vec![],
        cap: 100,
        max_price: None,
        slots: None,
        permission: id("approval"),
    }
}

fn personal() -> Limit {
    let mut limit = grant();
    limit.kind = Kind::Ceiling;
    limit.scope.person = Some(id("worker"));
    limit.scope.tree = Some(id("root"));
    limit.cap = 12;
    limit.slots = Some(2);
    limit
}

fn worker() -> Scope {
    let mut scope = grant().scope;
    scope.line.provider = "ac".into();
    scope.person = Some(id("worker"));
    scope.tree = Some(id("leaf"));
    scope
}

#[test]
fn another_payers_cash_authority_cannot_authorize_even_zero() {
    let mut copy = Snapshot::default();
    issue(&mut copy, "house", grant());
    let mut scope = worker();
    scope.line.payer = id("other");
    let q = QueryContext {
        scope: &scope,
        ancestors: &[],
        at: Moment(60),
        line_cap: Some(100),
        usage: &[],
    };
    let denied = show_amount(&copy, &q, 0).unwrap();
    assert!(denied.effective.is_empty());
    assert_eq!((denied.room, denied.allowed), (Some(0), false));
}

// Loss guarded: a cash amount is allowed at any size past a matching price ceiling.
#[test]
fn a_matching_time_price_ceiling_denies_an_unpriced_amount_charge() {
    let mut copy = Snapshot::default();
    issue(&mut copy, "house", grant());
    let mut ceiling = personal();
    ceiling.max_price = Some(Tariff {
        quantum_ms: 1000,
        units: 2,
    });
    issue(&mut copy, "price", ceiling);
    let q = QueryContext {
        scope: &worker(),
        ancestors: &[id("root")],
        at: Moment(60),
        line_cap: None,
        usage: &[],
    };
    let denied = show_amount(&copy, &q, 4).unwrap();
    assert_eq!(
        (denied.quote, denied.room, denied.allowed),
        (4, Some(12), false),
        "the ceiling prices the amount out"
    );
    assert_eq!(
        denied.effective, copy.history,
        "the denying limit stays in the evidence"
    );
    assert!(
        !show_amount(&copy, &q, 0).unwrap().allowed,
        "an unpriced amount is denied even at zero"
    );
}
