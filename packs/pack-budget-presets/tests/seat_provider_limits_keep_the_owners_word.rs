//! Isolated copies. Evidence is a table of direct acts and their exact payloads, not a
//! callback deciding which changes the budget pack should accept.
use core_pack_api::{
    SigningAct,
    base::{Id, Purpose, register::Name},
    decls::grant::Holder,
    rows::scope::{Axis, Moment, Place},
};
use pack_budget_presets::policy::*;
use proptest::prelude::*;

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
fn authentication_precedes_decoding_and_replay() {
    let mut copy = Snapshot::default();
    let policy = document("one", vec![limit(Kind::Authority, 10)]);
    let bytes = encode(&policy);
    let mut acts = Evidence::default();
    let owner = id("owner");
    let act = acts.record(person("owner"), &bytes);
    for who in [Holder::machine(owner), Holder::pack(owner)] {
        let key = acts.record(who, &bytes);
        assert_eq!(
            import(&mut copy, &acts, key, &bytes),
            Err(Error::Unauthenticated)
        );
    }
    let mut tail = bytes.clone();
    tail.push(0);
    let mut overlong = bytes.clone();
    overlong[0] |= 128;
    overlong.insert(1, 0);
    for payload in [tail, overlong, vec![], bytes[1..].to_vec()] {
        assert_eq!(
            import(&mut copy, &acts, act, &payload),
            Err(Error::Unauthenticated)
        );
        let signed = acts.record(person("owner"), &payload);
        assert_eq!(
            import(&mut copy, &acts, signed, &payload),
            Err(Error::Invalid)
        );
    }
    assert!(copy.history.is_empty());
    let first = import(&mut copy, &acts, act, &bytes).unwrap();
    let other = Change {
        source: "tampered".into(),
        ..policy
    };
    assert_eq!(
        import(&mut copy, &acts, act, &encode(&other)),
        Err(Error::Unauthenticated)
    );
    assert_eq!(
        import(&mut copy, &Evidence::default(), act, &bytes),
        Err(Error::Unauthenticated)
    );
    acts.0[0].0.at = Moment(0);
    assert_eq!(
        import(&mut copy, &acts, act, &bytes),
        Err(Error::Unauthenticated)
    );
    assert_eq!(copy.history, [first]);
}

#[test]
fn only_a_heads_successor_can_clear_or_replace_it() {
    let mut copy = Snapshot::default();
    let rule = limit(Kind::Authority, 10);
    let mut change = document("card", vec![rule]);
    change.revision = 0;
    rejects(&mut copy, "owner", &change, Error::Conflict);
    change.revision = 1;
    let first = submit(&mut copy, "owner", &change).unwrap();
    let mut later = next(&first);
    later.limits[0].cap = 8;
    later.spoken_at = Moment(1);
    for (revision, replaces) in [
        (3, later.replaces),
        (2, None),
        (2, Some(id("fork"))),
        (1, None),
    ] {
        let bad = Change {
            revision,
            replaces,
            ..later.clone()
        };
        rejects(&mut copy, "lead", &bad, Error::Conflict);
    }
    let second = submit(&mut copy, "lead", &later).unwrap();
    rejects(&mut copy, "owner", &later, Error::Conflict);
    let mut clear = next(&second);
    clear.limits.clear();
    rejects(&mut copy, "lead", &clear, Error::Widening);
    let cleared = submit(&mut copy, "owner", &clear).unwrap();
    assert!(show(&copy, &query(scope())).unwrap().effective.is_empty());
    let mut switched = next(&cleared);
    switched.limits = change.limits;
    switched.limits[0].scope.line.unit = Name::new("eur");
    submit(&mut copy, "owner", &switched).unwrap();
    assert_eq!(copy.history.len(), 4);
}

#[test]
fn invalid_changes_fail_before_authority_decisions() {
    let mut copy = Snapshot::default();
    let mut bad = document("", vec![limit(Kind::Authority, 1)]);
    rejects(&mut copy, "lead", &bad, Error::Invalid);
    bad.source = "card".into();
    bad.place = lab();
    rejects(&mut copy, "lead", &bad, Error::Invalid);
    let invalid: &[fn(&mut Limit)] = &[
        |l| l.scope.line.provider.clear(),
        |l| l.scope.account = Some(" ".into()),
        |l| l.scope.project = Some("".into()),
        |l| l.scope.purpose = Some("".into()),
        |l| l.aliases.push("".into()),
        |l| l.zone.clear(),
        |l| l.until = l.from,
        |l| l.from = Moment(501),
        |l| l.max_price = Some(rate(1, 0)),
        |l| l.windows.push(window("early", 9, 90, 1)),
        |l| l.windows.push(window("late", 10, 501, 1)),
        |l| l.windows.push(window("", 10, 11, 1)),
        |l| l.windows.push(window("zero", 10, 10, 1)),
    ];
    for mutate in invalid {
        let mut rule = limit(Kind::Authority, 10);
        mutate(&mut rule);
        rejects(
            &mut copy,
            "lead",
            &document("card", vec![rule]),
            Error::Invalid,
        );
    }
    let normal = limit(Kind::Authority, 10);
    let mut other = normal.clone();
    other.scope.line.provider = "Oak".into();
    rejects(
        &mut copy,
        "owner",
        &document("both", vec![normal.clone(), other.clone()]),
        Error::Invalid,
    );
    submit(&mut copy, "owner", &document("one", vec![normal])).unwrap();
    rejects(
        &mut copy,
        "lead",
        &document("two", vec![other.clone()]),
        Error::Invalid,
    );
    other.aliases.clear();
    other.scope.line.provider = "ac".into();
    rejects(
        &mut copy,
        "owner",
        &document("two", vec![other]),
        Error::Invalid,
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

#[test]
fn every_kept_field_is_checked_even_when_the_cap_falls() {
    let mut rule = limit(Kind::AlertAfterCredits, 50);
    rule.windows = vec![window("week", 20, 100, 20), window("day", 30, 40, 5)];
    rule.max_price = Some(rate(10, 1000));
    rule.slots = Some(3);
    let mut copy = Snapshot::default();
    let entry = submit(&mut copy, "lead", &document("notice", vec![rule])).unwrap();
    let mut lower = next(&entry);
    lower.limits[0].cap = 40;
    let widening: &[fn(&mut Limit)] = &[
        |l| l.kind = Kind::Pause,
        |l| l.cap = 51,
        |l| l.scope.account = Some("one".into()),
        |l| l.scope.person = Some(id("one")),
        |l| l.scope.tree = Some(id("tree")),
        |l| l.scope.place = lab(),
        |l| l.scope.purpose = Some("use".into()),
        |l| l.scope.project = Some("lab".into()),
        |l| l.scope.line.provider = "changed".into(),
        |l| l.aliases.clear(),
        |l| l.aliases.push("other".into()),
        |l| l.permission = id("replaced"),
        |l| l.owner = id("lead"),
        |l| l.zone = "UTC".into(),
        |l| l.from = Moment(11),
        |l| l.until = Moment(501),
        |l| l.windows[1].cap += 1,
        |l| l.windows[0].until = Moment(99),
        |l| l.windows[0].label = "renamed".into(),
        |l| l.windows.clear(),
        |l| l.slots = None,
        |l| l.slots = Some(4),
        |l| l.max_price = None,
        |l| l.max_price = Some(rate(1, 99)),
    ];
    for mutate in widening {
        let mut bad = lower.clone();
        mutate(&mut bad.limits[0]);
        rejects(&mut copy, "lead", &bad, Error::Widening);
    }
    let mut equal = next(&entry);
    equal.limits[0].max_price = Some(rate(1, 100));
    equal.limits[0].windows.reverse();
    rejects(&mut copy, "lead", &equal, Error::Widening);
    equal.limits[0].windows[0].cap = 4;
    let changed = submit(&mut copy, "lead", &equal).unwrap();
    let mut cheaper = next(&changed);
    cheaper.limits[0].max_price = Some(rate(9, 1000));
    let changed = submit(&mut copy, "lead", &cheaper).unwrap();
    let mut fewer = next(&changed);
    fewer.limits[0].slots = Some(2);
    submit(&mut copy, "lead", &fewer).unwrap();
}

#[test]
fn informational_additions_and_provider_spellings_follow_current_documents() {
    let mut copy = Snapshot::default();
    let mut alert = limit(Kind::AlertAfterCredits, 1);
    alert.aliases.push("A".into());
    let first = submit(&mut copy, "lead", &document("tips", vec![alert.clone()])).unwrap();
    let mut bound = limit(Kind::Ceiling, 20);
    bound.until = Moment(30);
    let grant = submit(&mut copy, "owner", &document("cap", vec![bound])).unwrap();
    let mut extra = next(&first);
    extra.limits.insert(0, limit(Kind::Pause, 10));
    let second = submit(&mut copy, "lead", &extra).unwrap();
    let mut with_alert = next(&grant);
    with_alert.limits.push(alert.clone());
    let current = submit(&mut copy, "lead", &with_alert).unwrap();
    let mut another = next(&second);
    alert.from = Moment(100);
    alert.scope.line.payer = id("different");
    alert.aliases.push("new".into());
    another.limits.push(alert.clone());
    rejects(&mut copy, "lead", &another, Error::Widening);
    let other = document("elsewhere", vec![alert]);
    rejects(&mut copy, "lead", &other, Error::Widening);
    let mut clear = next(&current);
    clear.limits.clear();
    submit(&mut copy, "owner", &clear).unwrap();
    submit(&mut copy, "lead", &other).unwrap();
}

#[test]
fn added_ceiling_needs_one_covering_bound_not_a_union() {
    let mut copy = Snapshot::default();
    let mut grant = limit(Kind::Authority, 10);
    grant.scope.person = Some(id("worker"));
    grant.until = Moment(200);
    let mut later = grant.clone();
    later.from = Moment(200);
    later.until = Moment(500);
    let mut cap = grant.clone();
    cap.kind = Kind::Ceiling;
    cap.scope.place = lab();
    cap.scope.account = Some("garden".into());
    cap.from = Moment(20);
    cap.cap = 7;
    let mut lead = document("extra", vec![cap.clone()]);
    rejects(&mut copy, "lead", &lead, Error::Widening);
    let mut first = document("original", vec![grant, later]);
    first.limits[0].owner = id("lead");
    first.limits[0].permission = id("lead");
    rejects(&mut copy, "lead", &first, Error::Widening);
    let initial = submit(&mut copy, "owner", &first).unwrap();
    let mut both = next(&initial);
    both.limits.push(cap.clone());
    both.limits[2].kind = Kind::Authority;
    rejects(&mut copy, "lead", &both, Error::Widening);
    both.limits[2].kind = Kind::Ceiling;
    submit(&mut copy, "lead", &both).unwrap();
    lead.limits[0].until = Moment(201);
    rejects(&mut copy, "lead", &lead, Error::Widening);
    lead.limits[0] = cap.clone();
    lead.limits[0].scope.person = None;
    rejects(&mut copy, "lead", &lead, Error::Widening);
    lead.limits[0] = cap.clone();
    lead.limits[0].scope.line.class = Class::Credit;
    rejects(&mut copy, "lead", &lead, Error::Widening);
    lead.limits[0] = cap.clone();
    lead.limits[0].cap = 5;
    submit(&mut copy, "lead", &lead).unwrap();
    assert_eq!(show(&copy, &query(cap.scope)).unwrap().room, Some(5));
}

#[test]
fn current_sources_and_places_filter_in_import_and_document_order() {
    let mut copy = Snapshot::default();
    let first = submit(
        &mut copy,
        "owner",
        &document("card", vec![limit(Kind::Authority, 4)]),
    )
    .unwrap();
    let mut specific = limit(Kind::Ceiling, 11);
    specific.scope.place = lab();
    specific.scope.tree = Some(id("root"));
    specific.scope.project = Some("report".into());
    specific.scope.purpose = Some("draft".into());
    specific.windows = vec![window("start", 10, 90, 6)];
    let local = Change {
        place: lab(),
        ..document("card", vec![specific.clone()])
    };
    let second = submit(&mut copy, "owner", &local).unwrap();
    let mut future = limit(Kind::Pause, 1);
    future.from = Moment(200);
    let mut replacement = next(&first);
    replacement.limits = vec![
        limit(Kind::AlertAfterCredits, 3),
        future,
        limit(Kind::Pause, 1),
    ];
    let mut third = submit(&mut copy, "owner", &replacement).unwrap();
    third.change.limits.remove(1);
    let mut q = query(specific.scope.clone());
    q.at = Moment(10);
    assert_eq!(show(&copy, &q).unwrap().room, Some(6));
    q.scope.tree = Some(id("branch"));
    q.ancestors.push(id("root"));
    let mut branch = usage("branch", &q.scope, 10, 1, 1, false);
    branch.ancestors = q.ancestors.clone();
    q.usage = vec![
        branch,
        usage("at end", &specific.scope, 90, 0, 3, false),
        usage("outside", &specific.scope, 500, 0, 10, false),
    ];
    let shown = show(&copy, &q).unwrap();
    assert_eq!(shown.effective, [second, third]);
    assert_eq!(shown.room, Some(4));
    assert_eq!(copy.history[2].change, replacement);
    q.at = Moment(90);
    assert_eq!(show(&copy, &q).unwrap().room, Some(6));
    let mismatches: &[fn(&mut Query)] = &[
        |q| q.at = Moment(9),
        |q| q.at = Moment(500),
        |q| q.scope.place = place(),
        |q| q.scope.place.world = id("far"),
        |q| q.ancestors.clear(),
        |q| q.scope.project = None,
        |q| q.scope.purpose = Some("other".into()),
        |q| q.scope.line.provider = "different".into(),
        |q| q.scope.line.payer = id("other"),
        |q| q.scope.line.unit = Name::new("pence"),
    ];
    for mutate in mismatches {
        let mut out = q.clone();
        mutate(&mut out);
        let blocked = show(&copy, &out).unwrap();
        assert_eq!((blocked.room, blocked.allowed), (Some(0), false));
    }
}

#[test]
fn arithmetic_errors_are_not_an_ordinary_refusal() {
    let mut copy = Snapshot::default();
    let mut rule = limit(Kind::Ceiling, u64::MAX);
    rule.max_price = Some(rate(2, 2));
    let e = submit(&mut copy, "owner", &document("power", vec![rule])).unwrap();
    let mut higher = next(&e);
    higher.limits[0].max_price = Some(rate(u64::MAX, 1));
    higher.limits.push(limit(Kind::Authority, 1));
    rejects(&mut copy, "lead", &higher, Error::Overflow);
    let mut q = query(scope());
    q.price = rate(1, 0);
    assert_eq!(show(&copy, &q), Err(Error::Invalid));
    q.price = rate(1, u64::MAX);
    assert_eq!(show(&copy, &q), Err(Error::Overflow));
    q.duration_ms = u64::MAX;
    q.price = rate(2, 1);
    assert_eq!(show(&copy, &q), Err(Error::Overflow));
    q.price = rate(1, 1);
    assert!(show(&copy, &q).unwrap().allowed);
    let mut outside = usage("outside", &q.scope, 100, u64::MAX, 1, true);
    outside.scope.line.payer = id("other");
    q.usage.push(outside);
    q.line_cap = Some(u64::MAX);
    assert!(show(&copy, &q).unwrap().allowed);
    q.usage
        .push(usage("inside", &q.scope, 100, u64::MAX, 1, false));
    assert_eq!(show(&copy, &q), Err(Error::Overflow));
    q.usage[1].held = 0;
    q.usage
        .push(usage("more", &q.scope, 100, u64::MAX, 0, false));
    assert_eq!(show(&copy, &q), Err(Error::Overflow));
}

proptest! {
    #[test]
    fn paired_caps_agree_with_both_permutations(
        a in 0..10u64, b in 0..10u64, c in 0..10u64, d in 0..10u64
    ) {
        let mut copy = Snapshot::default();
        let first = document("home", vec![limit(Kind::Authority, a), limit(Kind::Authority, b)]);
        let entry = submit(&mut copy, "owner", &first).unwrap();
        let mut replacement = next(&entry);
        replacement.limits[0].cap = c;
        replacement.limits[1].cap = d;
        let fits = (c <= a && d <= b) || (c <= b && d <= a);
        let accepted = fits && c + d < a + b;
        let result = submit(&mut copy, "lead", &replacement);
        let expected = if accepted { Ok(replacement) } else { Err(Error::Widening) };
        prop_assert_eq!(result.map(|e| e.change), expected);
        prop_assert_eq!(copy.history.len(), if accepted { 2 } else { 1 });
    }

    #[test]
    fn quote_and_line_room_match_wide_arithmetic(
        ms: u64, quantum in 1..=u64::MAX, units in 0..=u32::MAX, cap: u64, held: u32, spent: u32
    ) {
        let mut q = query(scope());
        q.scope.line.class = Class::ComputeSeconds;
        q.line_cap = Some(cap);
        q.price = rate(units.into(), quantum);
        q.duration_ms = ms;
        let fact = usage("job", &q.scope, 0, held.into(), spent.into(), false);
        q.usage = vec![fact.clone(), fact];
        let actual = show(&Snapshot::default(), &q);
        let quantum = u128::from(quantum);
        let quote = (u128::from(ms) + quantum - 1) / quantum * u128::from(units);
        let room = cap.saturating_sub(u64::from(held) + u64::from(spent));
        if let Ok(cost) = u64::try_from(quote) {
            let shown = actual.unwrap();
            let measured = (shown.quote, shown.room, shown.allowed);
            prop_assert_eq!(measured, (cost, Some(room), cost <= room));
        } else {
            prop_assert_eq!(actual, Err(Error::Overflow));
        }
    }
}
