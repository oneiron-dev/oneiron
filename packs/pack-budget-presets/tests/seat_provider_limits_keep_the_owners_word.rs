//! Isolated copies. Evidence is a table of direct acts and their exact payloads, not a
//! callback deciding which changes the budget pack should accept.
use core_pack_api::{
    SigningAct,
    base::{Id, Purpose, register::Name},
    decls::grant::Holder,
    rows::scope::{Axis, Moment, Place},
};
use pack_budget_presets::policy::*;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.provider.identity"), &[name.as_bytes()])
}

fn person(name: &str) -> Holder {
    Holder::person(id(name))
}

fn encode<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

#[derive(Default)]
struct Evidence(Vec<(SigningAct, Vec<u8>)>);

impl Evidence {
    fn record(&mut self, who: Holder, bytes: &[u8]) -> Id {
        let at = Moment(100 + self.0.len() as u64);
        let act = Id::of(
            Purpose::new("test.provider.act"),
            &[&encode(&(who, at)), bytes],
        );
        self.0.push((SigningAct { act, at, who }, bytes.to_vec()));
        act
    }
}

impl Acts for Evidence {
    fn authenticate(&self, act: Id, payload: &[u8]) -> Option<SigningAct> {
        self.0
            .iter()
            .find(|(s, bytes)| s.act == act && bytes == payload)
            .map(|(s, _)| *s)
    }
    fn owners_at(&self, act: Id) -> Vec<Id> {
        if self.0.iter().any(|(s, _)| s.act == act) {
            vec![id("owner")]
        } else {
            vec![]
        }
    }
}

fn submit(copy: &mut Snapshot, signer: &str, change: &Change) -> Result<Entry, Error> {
    let bytes = encode(change);
    let mut acts = Evidence::default();
    let act = acts.record(person(signer), &bytes);
    import(copy, &acts, act, &bytes)
}

fn rejects(copy: &mut Snapshot, signer: &str, change: &Change, error: Error) {
    let prior = encode(copy);
    assert_eq!(submit(copy, signer, change), Err(error));
    assert_eq!(encode(copy), prior);
}

fn place() -> Place {
    Place::whole_world(id("home"))
}

fn lab() -> Place {
    Place {
        project: Axis::One(id("lab")),
        ..place()
    }
}

fn scope() -> Scope {
    Scope {
        line: LineKey {
            provider: "Acorn".into(),
            payer: id("house"),
            class: Class::Cash,
            unit: Name::new("usd.cent"),
        },
        place: place(),
        account: None,
        person: None,
        tree: None,
        project: None,
        purpose: None,
    }
}

fn rate(units: u64, quantum_ms: u64) -> Tariff {
    Tariff { units, quantum_ms }
}

fn limit(kind: Kind, cap: u64) -> Limit {
    Limit {
        scope: scope(),
        aliases: vec!["ac".into()],
        owner: id("owner"),
        kind,
        from: Moment(10),
        until: Moment(500),
        zone: "Europe/London".into(),
        windows: vec![],
        cap,
        max_price: None,
        slots: None,
        permission: id("approval"),
    }
}

fn window(label: &str, from: u64, until: u64, cap: u64) -> Window {
    Window {
        label: label.into(),
        from: Moment(from),
        until: Moment(until),
        cap,
    }
}

fn document(source: &str, limits: Vec<Limit>) -> Change {
    Change {
        source: source.into(),
        place: place(),
        revision: 1,
        replaces: None,
        words: "Warn after credits; keep the account inside the cap.".into(),
        spoken_at: Moment(9),
        limits,
    }
}

fn next(entry: &Entry) -> Change {
    Change {
        revision: entry.change.revision + 1,
        replaces: Some(entry.signed.act),
        ..entry.change.clone()
    }
}

fn query(scope: Scope) -> Query {
    Query {
        scope,
        ancestors: vec![],
        at: Moment(100),
        line_cap: None,
        duration_ms: 1001,
        price: rate(1, 1000),
        usage: vec![],
    }
}

fn usage(key: &str, scope: &Scope, at: u64, held: u64, spent: u64, occupied: bool) -> Use {
    Use {
        key: id(key),
        scope: scope.clone(),
        ancestors: vec![],
        at: Moment(at),
        held,
        spent,
        occupied,
    }
}

#[test]
fn policy_round_trip() {
    let mut account = scope();
    account.account = Some("garden".into());
    account.person = Some(id("worker"));
    account.tree = Some(id("report"));
    account.project = Some("spring".into());
    account.purpose = Some("review".into());
    account.place = lab();
    let grant = Limit {
        scope: account.clone(),
        windows: vec![window("first", 10, 200, 50)],
        max_price: Some(rate(2, 1000)),
        slots: Some(2),
        ..limit(Kind::Authority, 70)
    };
    let original = document(
        "card",
        vec![
            limit(Kind::AlertAfterCredits, 80),
            limit(Kind::Pause, 90),
            grant,
        ],
    );
    let mut acts = Evidence::default();
    let first = acts.record(person("owner"), &encode(&original));
    let mut lower = Change {
        revision: 2,
        replaces: Some(first),
        words: "Stop at thirty".into(),
        ..original.clone()
    };
    lower.limits[2].cap = 30;
    let second = acts.record(person("lead"), &encode(&lower));
    let mut raise = Change {
        revision: 3,
        replaces: Some(second),
        words: "Forty is fine".into(),
        ..lower.clone()
    };
    raise.limits[2].cap = 40;
    let attempt = acts.record(person("lead"), &encode(&raise));
    let third = acts.record(person("owner"), &encode(&raise));
    // This copy's trusted act IDs were recorded after checking the four detached
    // Ed25519 signatures offline (two different signers). Each ID binds who, at and
    // the exact postcard payload. No keys or signature service are needed at replay.
    let verified = [
        "013c1d32d76b171401a97dddc6882f7859c14c890c8fab2b2399b179e64221962a",
        "017059192f6988d9d115dc3f78ec164f03da210b1a3b4d86bf4de52eb8dd7fe203",
        "01203bfae92c6120d3efc5ce8afaa9070647436160fa702497cc0b29161668cf49",
        "016b52626d4482dc1ec11dc825775c4cb6fcc69f4f0d2560013a383499d937a093",
    ];
    assert_eq!(
        acts.0
            .iter()
            .map(|(s, _)| s.act.to_hex())
            .collect::<Vec<_>>(),
        verified
    );
    let mut copy = Snapshot::default();
    let entry = import(&mut copy, &acts, first, &encode(&original)).unwrap();
    assert_eq!(
        entry,
        Entry {
            signed: acts.0[0].0,
            change: original
        }
    );
    let mut restored: Snapshot = postcard::from_bytes(&encode(&copy)).unwrap();
    assert_eq!(restored, copy);
    let mut q = query(account);
    q.scope.line.provider = "ac".into();
    let read = show(&restored, &q).unwrap();
    assert_eq!(read.scope.line.provider, "Acorn");
    assert_eq!(read.effective, [entry.clone()]);
    assert_eq!(read.room, Some(50));
    let tight = import(&mut restored, &acts, second, &encode(&lower)).unwrap();
    assert_eq!(show(&restored, &q).unwrap().room, Some(30));
    assert_eq!(
        import(&mut restored, &acts, attempt, &encode(&raise)),
        Err(Error::Widening)
    );
    assert_eq!(show(&restored, &q).unwrap().effective, [tight.clone()]);
    let final_entry = import(&mut restored, &acts, third, &encode(&raise)).unwrap();
    assert_eq!(final_entry.change, raise);
    let shown = show(&restored, &q).unwrap();
    assert_eq!(shown.effective, [final_entry.clone()]);
    assert_eq!(shown.room, Some(40));
    assert_eq!(
        import(&mut restored, &acts, first, &encode(&entry.change)),
        Ok(entry.clone())
    );
    assert_eq!(restored.history, [entry, tight, final_entry]);
    let mut replay = Snapshot::default();
    for e in &restored.history {
        assert_eq!(
            import(&mut replay, &acts, e.signed.act, &encode(&e.change)),
            Ok(e.clone())
        );
    }
    assert_eq!(replay, restored);
}

#[test]
fn authority_and_room() {
    let mut copy = Snapshot::default();
    let mut alert = limit(Kind::AlertAfterCredits, 0);
    alert.slots = Some(0);
    alert.max_price = Some(rate(0, 1));
    submit(
        &mut copy,
        "lead",
        &document("alerts", vec![alert, limit(Kind::Pause, 0)]),
    )
    .unwrap();
    let mut q = query(scope());
    q.scope.person = Some(id("worker"));
    q.line_cap = Some(100);
    q.duration_ms = 0;
    let none = show(&copy, &q).unwrap();
    assert_eq!(
        (none.room, none.allowed, none.slots_left),
        (Some(0), false, None)
    );
    let mut personal = limit(Kind::Ceiling, 20);
    personal.scope.person = q.scope.person;
    personal.windows = vec![window("day", 90, 110, 10), window("week", 40, 120, 13)];
    personal.max_price = Some(rate(4, 2000));
    let rules = document("budget", vec![limit(Kind::Authority, 40), personal]);
    submit(&mut copy, "owner", &rules).unwrap();
    q.duration_ms = 1001;
    q.price = rate(2, 1000);
    let held = usage("hold", &q.scope, 90, 4, 1, true);
    let mut alias = held.clone();
    alias.scope.line.provider = "ac".into();
    let mut peer = usage("peer", &scope(), 90, 0, 20, false);
    peer.scope.person = Some(id("peer"));
    let earlier = usage("settled", &q.scope, 40, 0, 4, false);
    let outside = usage("before", &scope(), 9, 0, 50, false);
    q.usage = vec![held.clone(), held, alias, earlier, peer, outside];
    let result = show(&copy, &q).unwrap();
    // Period rooms 5 and 4; personal room 11, provider 11, line 21.
    assert_eq!(
        (result.quote, result.room, result.allowed),
        (4, Some(4), true)
    );
    q.price = rate(2, 999);
    let expensive = show(&copy, &q).unwrap();
    assert_eq!((expensive.quote, expensive.allowed), (4, false));
    q.price = rate(2, 1000);
    q.line_cap = Some(82);
    let less = show(&copy, &q).unwrap();
    assert_eq!((less.room, less.allowed), (Some(3), false));
    q.line_cap = None;
    q.scope.person = Some(id("peer"));
    assert_eq!(show(&copy, &q).unwrap().room, Some(11));
    q.usage[4].spent = 100;
    assert_eq!(show(&copy, &q).unwrap().room, Some(0));
    q.usage[1].occupied = false;
    assert_eq!(show(&copy, &q), Err(Error::Conflict));
}

#[test]
fn account_time_and_slots() {
    let mut copy = Snapshot::default();
    let mut q = query(scope());
    q.scope.line.class = Class::Credit;
    q.scope.line.unit = Name::new("seconds");
    q.scope.account = Some("seat-1".into());
    let free = show(&copy, &q).unwrap();
    assert_eq!(
        (free.room, free.slots_left, free.allowed),
        (None, None, true)
    );
    let mut account = limit(Kind::Ceiling, 20);
    account.scope = q.scope.clone();
    account.windows = vec![window("current", 90, 200, 10)];
    account.slots = Some(2);
    let mut shared = account.clone();
    shared.scope.account = None;
    shared.slots = Some(4);
    shared.windows.clear();
    submit(
        &mut copy,
        "owner",
        &document("seats", vec![account, shared]),
    )
    .unwrap();
    let mut other = q.scope.clone();
    other.account = Some("seat-2".into());
    let mut previous = usage("live", &q.scope, 5, 8, 0, true);
    previous.scope.line.provider = "ac".into();
    let elapsed = usage("elapsed", &q.scope, 90, 0, 3, false);
    q.usage = vec![
        previous,
        elapsed,
        usage("elsewhere", &other, 100, 4, 0, true),
    ];
    q.duration_ms = 6999;
    let shown = show(&copy, &q).unwrap();
    assert_eq!(
        (shown.quote, shown.room, shown.slots_left, shown.allowed),
        (7, Some(7), Some(1), true)
    );
    q.duration_ms = 7001;
    assert!(!show(&copy, &q).unwrap().allowed);
    q.duration_ms = 1000;
    let live = usage("second", &q.scope, 50, 1, 0, true);
    q.usage.extend([live.clone(), live]);
    let full = show(&copy, &q).unwrap();
    assert_eq!(
        (full.room, full.slots_left, full.allowed),
        (Some(7), Some(0), false)
    );
    q.scope = other;
    let available = show(&copy, &q).unwrap();
    assert_eq!((available.room, available.slots_left), (Some(12), Some(1)));
    q.scope.line.class = Class::ComputeSeconds;
    q.line_cap = Some(5);
    q.usage.push(usage("home", &q.scope, 100, 1, 3, false));
    let home = show(&copy, &q).unwrap();
    assert_eq!(
        (home.quote, home.room, home.slots_left, home.allowed),
        (1, Some(1), None, true)
    );
}

#[test]
fn narrowing_to_an_account_preserves_each_of_its_lines() {
    let mut copy = Snapshot::default();
    let usd = limit(Kind::Authority, 10);
    let mut eur = usd.clone();
    eur.scope.line.unit = Name::new("eur");
    let first = submit(&mut copy, "owner", &document("two", vec![usd, eur])).unwrap();
    let mut change = next(&first);
    change.limits.reverse();
    change.limits[0].cap -= 1;
    for l in &mut change.limits {
        l.scope.account = Some("main".into());
    }
    rejects(&mut copy, "lead", &change, Error::Widening);
    change.limits[0].scope.account = Some("secondary".into());
    let narrowed = submit(&mut copy, "owner", &change).unwrap();
    let good = next(&narrowed);
    for signer in ["owner", "lead"] {
        for mutate in [
            (|l: &mut LineKey| l.class = Class::Credit) as fn(&mut LineKey),
            |l| l.payer = id("elsewhere"),
            |l| l.unit = Name::new("usd.cent"),
        ] {
            let mut swapped = good.clone();
            mutate(&mut swapped.limits[0].scope.line);
            rejects(&mut copy, signer, &swapped, Error::WrongUnit);
        }
        let mut swapped = good.clone();
        swapped.limits[0].scope.line.unit = Name::new("usd.cent");
        swapped.limits[1].scope.line.unit = Name::new("eur");
        rejects(&mut copy, signer, &swapped, Error::WrongUnit);
    }
    let mut lower = good;
    lower.limits.reverse();
    lower.limits[0].cap = 2;
    submit(&mut copy, "lead", &lower).unwrap();
}

#[test]
fn matching_is_one_to_one_and_can_reassign_an_earlier_choice() {
    let mut copy = Snapshot::default();
    let old = document(
        "card",
        vec![limit(Kind::Authority, 100), limit(Kind::Authority, 40)],
    );
    let first = submit(&mut copy, "owner", &old).unwrap();
    let mut after = next(&first);
    after.limits.reverse();
    rejects(&mut copy, "lead", &after, Error::Widening);
    after.limits[0].cap = 35;
    after.limits[1].cap = 101;
    rejects(&mut copy, "lead", &after, Error::Widening);
    after.limits[1].cap = 80;
    let lowered = submit(&mut copy, "lead", &after).unwrap();
    let mut changed = next(&lowered);
    changed.limits[1].cap = 70;
    changed.limits[0].scope.person = Some(id("worker"));
    rejects(&mut copy, "lead", &changed, Error::Widening);
    changed.limits.remove(0);
    rejects(&mut copy, "lead", &changed, Error::Widening);
}

/// The quote rounds up, and one that no number holds is refused, never wrapped into a small one.
#[test]
fn a_quote_rounds_up_and_an_overflowing_one_is_refused() {
    let mut q = query(scope());
    q.scope.line.class = Class::ComputeSeconds;
    (q.line_cap, q.usage) = (Some(10), vec![usage("job", &q.scope, 0, 3, 2, false)]);
    (q.price, q.duration_ms) = (rate(5, 1000), 1);
    let shown = show(&Snapshot::default(), &q).unwrap();
    assert_eq!((shown.quote, shown.room, shown.allowed), (5, Some(5), true));
    q.duration_ms = 1001;
    let shown = show(&Snapshot::default(), &q).unwrap();
    assert_eq!((shown.quote, shown.allowed), (10, false));
    (q.price, q.duration_ms) = (rate(2, 1), u64::MAX);
    assert_eq!(show(&Snapshot::default(), &q), Err(Error::Overflow));
}
