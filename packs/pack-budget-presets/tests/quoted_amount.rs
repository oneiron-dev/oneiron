use core_pack_api::{
    SigningAct,
    base::{Id, Purpose, register::Name},
    decls::grant::Holder,
    rows::scope::{Moment, Place},
};
use pack_budget_presets::policy::*;
use proptest::prelude::*;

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

fn usage(key: &str, held: u64, spent: u64) -> Use {
    Use {
        key: id(key),
        scope: worker(),
        ancestors: vec![id("root")],
        at: Moment(50),
        held,
        spent,
        occupied: held != 0,
    }
}

#[test]
fn scoped_room_counts_alias_replays_once_and_line_room_includes_peers() {
    let mut copy = Snapshot::default();
    issue(&mut copy, "house", grant());
    issue(&mut copy, "personal", personal());
    let pending = usage("pending", 3, 0);
    let mut replay = pending.clone();
    replay.scope.line.provider = "Acorn".into();
    let mut peer = usage("peer", 0, 5);
    peer.scope.person = Some(id("peer"));
    let mut other = usage("elsewhere", 0, 100);
    other.scope.line.payer = id("other");
    let facts = [pending, replay, usage("settled", 0, 2), peer, other];
    let mut q = QueryContext {
        scope: &worker(),
        ancestors: &[id("root")],
        at: Moment(60),
        line_cap: None,
        usage: &facts,
    };
    let exact = show_amount(&copy, &q, 7).unwrap();
    assert_eq!(exact.scope.line.provider, "Acorn");
    assert_eq!(exact.effective, copy.history);
    assert_eq!((exact.room, exact.slots_left), (Some(7), Some(1)));
    assert_eq!((exact.quote, exact.allowed), (7, true));
    assert!(!show_amount(&copy, &q, 8).unwrap().allowed);

    q.line_cap = Some(16);
    let tighter = show_amount(&copy, &q, 7).unwrap();
    assert_eq!((tighter.room, tighter.allowed), (Some(6), false));
    assert!(show_amount(&copy, &q, 6).unwrap().allowed);

    let mut conflicting = facts.clone();
    conflicting[1].held += 1;
    q.usage = &conflicting;
    assert_eq!(show_amount(&copy, &q, 0), Err(Error::Conflict));
}

#[test]
fn a_live_slot_outlasts_its_window() {
    let mut limit = grant();
    limit.slots = Some(1);
    limit.windows = vec![
        Window {
            label: "earlier".into(),
            from: Moment(10),
            until: Moment(50),
            cap: 10,
        },
        Window {
            label: "current".into(),
            from: Moment(50),
            until: Moment(100),
            cap: 12,
        },
    ];
    let mut copy = Snapshot::default();
    issue(&mut copy, "seats", limit);
    let check = |occupied| {
        let earlier = Use {
            at: Moment(49),
            occupied,
            ..usage("earlier", 5, 0)
        };
        let q = QueryContext {
            scope: &worker(),
            ancestors: &[id("root")],
            at: Moment(50),
            line_cap: None,
            usage: &[earlier],
        };
        show_amount(&copy, &q, 12).unwrap()
    };
    let full = check(true);
    assert_eq!(
        (full.room, full.slots_left, full.allowed),
        (Some(12), Some(0), false)
    );
    let free = check(false);
    assert_eq!((free.slots_left, free.allowed), (Some(1), true));
}

#[test]
fn a_matching_time_price_ceiling_denies_an_unpriced_amount_with_evidence() {
    let mut copy = Snapshot::default();
    issue(&mut copy, "house", grant());
    let mut ceiling = personal();
    ceiling.max_price = Some(Tariff {
        quantum_ms: 1000,
        units: 2,
    });
    issue(&mut copy, "price", ceiling);
    let mut q = QueryContext {
        scope: &worker(),
        ancestors: &[id("root")],
        at: Moment(60),
        line_cap: None,
        usage: &[],
    };
    let denied = show_amount(&copy, &q, 4).unwrap();
    assert_eq!(
        (denied.quote, denied.room, denied.allowed),
        (4, Some(12), false)
    );
    assert_eq!(denied.effective, copy.history);
    assert!(!show_amount(&copy, &q, 0).unwrap().allowed);
    q.ancestors = &[];
    let outside = show_amount(&copy, &q, 4).unwrap();
    assert!(outside.allowed);
    assert_eq!(outside.effective, copy.history[..1]);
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

proptest! {
    #[test]
    fn without_a_price_ceiling_the_same_quote_gives_the_same_view(
        ms in 0..=7000u64, held in 0..=12u64, spent in 0..=12u64, cap in 0..=30u64
    ) {
        let mut copy = Snapshot::default();
        issue(&mut copy, "house", grant());
        issue(&mut copy, "personal", personal());
        let timed = Query {
            scope: worker(),
            ancestors: vec![id("root")],
            at: Moment(60),
            line_cap: Some(cap),
            duration_ms: ms,
            price: Tariff { quantum_ms: 1000, units: 2 },
            usage: vec![usage("work", held, spent)],
        };
        let q = QueryContext {
            scope: &timed.scope,
            ancestors: &timed.ancestors,
            at: timed.at,
            line_cap: timed.line_cap,
            usage: &timed.usage,
        };
        let amount = ms.div_ceil(1000) * 2;
        let duration_view = show(&copy, &timed).unwrap();
        prop_assert_eq!(show_amount(&copy, &q, amount), Ok(duration_view));
    }
}
