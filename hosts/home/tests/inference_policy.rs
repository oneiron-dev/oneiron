//! Isolated tests of Home's signed inference issuer (`hosts/home/src/inference.rs`) using real
//! `pack_budget_presets::policy::import` histories and verified `budget.limits.read` snapshots.

#[path = "../src/inference.rs"]
mod inference;

use core_gate::Ports;
use core_gate::host::named::{ActiveUse, Facts, Issued, Issuer, IssuerFacts, Line, Verified};
use core_line::{Unit, UnitClass};
use core_pack_api::SigningAct;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::outside::named::{Price, Quote, Reported, Transport};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use host_node::{Host, Opening};
use pack_budget_presets::policy::{
    self, Acts, Change, Class, Entry, Kind, Limit, LineKey, Scope, Shown, Snapshot, Tariff, Window,
};
use pack_budget_presets::verbs;
use proofs_host::Machine;
use std::sync::Arc;

fn id(name: &str) -> Id {
    Id::of(
        Purpose::new("test.home.inference_policy"),
        &[name.as_bytes()],
    )
}

fn world() -> Place {
    Place::whole_world(id("home"))
}

fn room_place() -> Place {
    Place {
        world: id("home"),
        facet: Axis::One(id("facet")),
        relationship: Axis::One(id("rel")),
        project: Axis::One(id("proj")),
    }
}

struct Evidence {
    signed: SigningAct,
    payload: Vec<u8>,
    owners: Vec<Id>,
}

impl Acts for Evidence {
    fn authenticate(&self, act: Id, payload: &[u8]) -> Option<SigningAct> {
        (self.signed.act == act && self.payload == payload).then_some(self.signed)
    }

    fn owners_at(&self, act: Id) -> Vec<Id> {
        if act == self.signed.act {
            self.owners.clone()
        } else {
            Vec::new()
        }
    }
}

fn import_change(snapshot: &mut Snapshot, signer: &str, owner: bool, change: Change) -> Entry {
    let payload = postcard::to_allocvec(&change).expect("change encodes");
    let who = Holder::person(id(signer));
    let at = Moment(change.spoken_at.0 + 1);
    let stamp = postcard::to_allocvec(&(who, at)).expect("stamp encodes");
    let act = Id::of(Purpose::new("test.home.inference.act"), &[&stamp, &payload]);
    let owners = if owner {
        vec![id(signer)]
    } else {
        vec![id("owner")]
    };
    let evidence = Evidence {
        signed: SigningAct { act, at, who },
        payload,
        owners,
    };
    policy::import(snapshot, &evidence, act, &evidence.payload).expect("policy import succeeds")
}

fn import_limit(snapshot: &mut Snapshot, source: &str, limit: Limit) -> Entry {
    let change = Change {
        source: source.into(),
        place: limit.scope.place,
        revision: 1,
        replaces: None,
        words: format!("signed limit for {source}"),
        spoken_at: Moment(5),
        limits: vec![limit],
    };
    import_change(snapshot, "owner", true, change)
}

fn verified(snapshot: &Snapshot) -> Verified {
    Verified {
        read: verbs::LIMITS_READ,
        bytes: postcard::to_allocvec(snapshot).expect("snapshot encodes"),
    }
}

fn cash_authority(cap: u64) -> Limit {
    Limit {
        scope: Scope {
            line: LineKey {
                provider: "Acorn".into(),
                payer: id("house"),
                class: Class::Cash,
                unit: Name::new("usd.cent"),
            },
            place: world(),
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
        windows: Vec::new(),
        cap,
        max_price: None,
        slots: None,
        permission: id("approval"),
    }
}

fn credit_line(provider: &str, cap: Option<u64>) -> Line {
    Line {
        provider: provider.into(),
        payer: id("house"),
        class: UnitClass::Credit,
        unit: Name::new("model.unit.micro_usd"),
        cap,
    }
}

fn cash_line(provider: &str, cap: Option<u64>) -> Line {
    Line {
        provider: provider.into(),
        payer: id("house"),
        class: UnitClass::Cash,
        unit: Name::new("usd.cent"),
        cap,
    }
}

fn issuer_facts(line: Line, amount: u64) -> IssuerFacts {
    IssuerFacts {
        line,
        place: room_place(),
        account: Some("team".into()),
        person: Some(id("worker")),
        tree: Some(id("leaf")),
        project: Some("engine".into()),
        purpose: Some("inference".into()),
        ancestors: vec![id("mid"), id("root")],
        at: Moment(60),
        active_uses: Vec::new(),
        amount,
    }
}

fn send_facts(quote_tokens: u64) -> Facts {
    Facts {
        sent_under: id("act"),
        key: Name::new("wire.servers"),
        name: "decoy-provider".into(),
        digest: id("endpoint"),
        transport: Transport::Sse,
        quote: Quote {
            model: "decoy-model".into(),
            context_tokens: quote_tokens,
            max_output_tokens: quote_tokens,
        },
        reported: Reported {
            usage: None,
            price: Some(Price {
                amount: quote_tokens,
                unit: Name::new("decoy.unit"),
            }),
        },
    }
}

fn home_issuer() -> Arc<dyn Issuer + Send + Sync> {
    let mut ports = Ports::default();
    assert!(ports.named_issuer.is_none());
    inference::configure_ports(&mut ports);
    ports.named_issuer.expect("home configures named_issuer")
}

fn decode_evidence(issued: &Issued) -> Shown {
    let (shown, tail) =
        postcard::take_from_bytes::<Shown>(&issued.evidence).expect("evidence decodes as Shown");
    assert!(tail.is_empty(), "evidence has no trailing bytes");
    shown
}

#[test]
fn configure_ports_installs_issuer_and_reads_budget_limits_read() {
    let issuer = home_issuer();
    assert_eq!(issuer.reads(), verbs::LIMITS_READ);
    assert_eq!(issuer.reads(), Name::new("budget.limits.read"));

    let machine = Machine::new();
    let mut opening = Opening::on_this_machine(machine.data(), machine.keys());
    inference::configure_ports(&mut opening.ports);
    assert!(opening.ports.named_issuer.is_some());
    let host = Host::open(opening).expect("host opens with inference issuer");
    host.close();
}

#[test]
fn field_for_field_mapping_returns_canonical_evidence_and_ignores_quote() {
    let issuer = home_issuer();
    let mut snapshot = Snapshot::default();
    let auth = import_limit(&mut snapshot, "house", cash_authority(100));

    let mut scoped = cash_authority(25);
    scoped.kind = Kind::Ceiling;
    scoped.scope.place = room_place();
    scoped.scope.account = Some("team".into());
    scoped.scope.person = Some(id("worker"));
    scoped.scope.tree = Some(id("root"));
    scoped.scope.project = Some("engine".into());
    scoped.scope.purpose = Some("inference".into());
    scoped.windows = vec![Window {
        label: "hour".into(),
        from: Moment(50),
        until: Moment(80),
        cap: 12,
    }];
    let ceiling = import_limit(&mut snapshot, "scoped", scoped);

    let read = verified(&snapshot);
    let facts = send_facts(u64::MAX);
    let own = issuer_facts(cash_line("ac", Some(50)), 12);

    let issued = issuer
        .issue(&read, &facts, &own)
        .expect("admitted at exact window cap despite huge quote");
    assert_eq!(issued.scope, room_place());
    assert_eq!(issued.amount, 12);
    assert_eq!(
        issued.unit,
        Unit::new(UnitClass::Cash, Name::new("usd.cent"))
    );

    let shown = decode_evidence(&issued);
    assert_eq!(shown.scope.line.provider, "Acorn");
    assert_eq!(shown.effective, vec![auth, ceiling]);
    assert_eq!(
        (shown.quote, shown.room, shown.allowed),
        (12, Some(12), true)
    );

    // Exceeding the scoped window cap holds, even with zero quote tokens.
    let over = issuer_facts(cash_line("ac", Some(50)), 13);
    assert!(issuer.issue(&read, &send_facts(0), &over).is_err());

    // Outside the authority window [10, 100) holds for Cash.
    let mut expired = own.clone();
    expired.at = Moment(100);
    assert!(issuer.issue(&read, &facts, &expired).is_err());

    // Changing any mapped selector drops the scoped ceiling so 13 fits under the house authority.
    let mut diff_account = over.clone();
    diff_account.account = Some("other".into());
    assert!(issuer.issue(&read, &facts, &diff_account).is_ok());

    let mut diff_person = over.clone();
    diff_person.person = Some(id("peer"));
    assert!(issuer.issue(&read, &facts, &diff_person).is_ok());

    let mut diff_ancestors = over.clone();
    diff_ancestors.ancestors.clear();
    assert!(issuer.issue(&read, &facts, &diff_ancestors).is_ok());

    let mut diff_project = over.clone();
    diff_project.project = Some("other-proj".into());
    assert!(issuer.issue(&read, &facts, &diff_project).is_ok());

    let mut diff_purpose = over.clone();
    diff_purpose.purpose = Some("other-purpose".into());
    assert!(issuer.issue(&read, &facts, &diff_purpose).is_ok());

    let mut outside_place = over.clone();
    outside_place.place = world();
    assert!(issuer.issue(&read, &facts, &outside_place).is_ok());

    // Outside the world altogether is outside the Cash authority and holds.
    let mut other_world = own.clone();
    other_world.place = Place::whole_world(id("elsewhere"));
    assert!(issuer.issue(&read, &facts, &other_world).is_err());
}

#[test]
fn empty_history_admits_credit_and_compute_seconds_but_holds_cash() {
    let issuer = home_issuer();
    let empty = Snapshot::default();
    let read = verified(&empty);
    let facts = send_facts(4_096);

    // Credit with empty history is admitted.
    let credit = issuer_facts(credit_line("Acorn", None), 3_000);
    let issued = issuer
        .issue(&read, &facts, &credit)
        .expect("credit admitted");
    assert_eq!(issued.amount, 3_000);
    assert_eq!(
        issued.unit,
        Unit::new(UnitClass::Credit, Name::new("model.unit.micro_usd"))
    );
    let shown = decode_evidence(&issued);
    assert!(shown.effective.is_empty());
    assert!(shown.allowed);

    // Credit still respects its own line cap.
    let capped_ok = issuer_facts(credit_line("Acorn", Some(3_000)), 3_000);
    assert!(issuer.issue(&read, &facts, &capped_ok).is_ok());
    let capped_over = issuer_facts(credit_line("Acorn", Some(2_999)), 3_000);
    assert!(issuer.issue(&read, &facts, &capped_over).is_err());

    // ComputeSeconds with empty history is admitted.
    let compute = issuer_facts(
        Line {
            provider: "Acorn".into(),
            payer: id("house"),
            class: UnitClass::ComputeSeconds,
            unit: Name::new("gpu.second"),
            cap: None,
        },
        60,
    );
    assert!(issuer.issue(&read, &facts, &compute).is_ok());

    // Cash with empty history holds, even at amount 0 with a generous line cap.
    let cash = issuer_facts(cash_line("Acorn", Some(100)), 0);
    assert!(issuer.issue(&read, &facts, &cash).is_err());

    // Cash with only non-bounding AlertAfterCredits and Pause limits still holds.
    let mut non_bounding = Snapshot::default();
    let mut alert = cash_authority(100);
    alert.kind = Kind::AlertAfterCredits;
    let mut pause = cash_authority(100);
    pause.kind = Kind::Pause;
    import_change(
        &mut non_bounding,
        "owner",
        true,
        Change {
            source: "alerts".into(),
            place: world(),
            revision: 1,
            replaces: None,
            words: "alerts only".into(),
            spoken_at: Moment(5),
            limits: vec![alert, pause],
        },
    );
    assert!(
        issuer
            .issue(&verified(&non_bounding), &facts, &cash)
            .is_err()
    );
}

#[test]
fn broken_records_and_incompatible_limits_hold_with_no_fallback_cap() {
    let issuer = home_issuer();
    let facts = send_facts(10);
    let credit = issuer_facts(credit_line("Acorn", Some(1_000_000)), 1);
    let empty_bytes = postcard::to_allocvec(&Snapshot::default()).expect("empty encodes");

    // Missing / unavailable reader (empty bytes).
    let missing = Verified {
        read: verbs::LIMITS_READ,
        bytes: Vec::new(),
    };
    assert!(issuer.issue(&missing, &facts, &credit).is_err());

    // Wrong grant / wrong read name.
    let wrong_read = Verified {
        read: Name::new("budget.other.read"),
        bytes: empty_bytes.clone(),
    };
    assert!(issuer.issue(&wrong_read, &facts, &credit).is_err());

    // Malformed postcard bytes, including a huge varint length (must refuse, never panic).
    for bad in [
        vec![0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01],
        vec![0x01, 0x02, 0x03],
    ] {
        let malformed = Verified {
            read: verbs::LIMITS_READ,
            bytes: bad,
        };
        assert!(issuer.issue(&malformed, &facts, &credit).is_err());
    }

    // Trailing bytes after a valid Snapshot.
    let mut trailing = empty_bytes;
    trailing.push(0x00);
    assert!(
        issuer
            .issue(
                &Verified {
                    read: verbs::LIMITS_READ,
                    bytes: trailing,
                },
                &facts,
                &credit,
            )
            .is_err()
    );

    // Incomplete facts (blank provider, account, project, purpose, or blank active use).
    let valid_empty = verified(&Snapshot::default());
    let mut blank_provider = credit.clone();
    blank_provider.line.provider = "   ".into();
    assert!(issuer.issue(&valid_empty, &facts, &blank_provider).is_err());

    let mut blank_account = credit.clone();
    blank_account.account = Some("".into());
    assert!(issuer.issue(&valid_empty, &facts, &blank_account).is_err());

    let mut blank_project = credit.clone();
    blank_project.project = Some(" ".into());
    assert!(issuer.issue(&valid_empty, &facts, &blank_project).is_err());

    let mut blank_purpose = credit.clone();
    blank_purpose.purpose = Some("".into());
    assert!(issuer.issue(&valid_empty, &facts, &blank_purpose).is_err());

    let mut blank_use = credit.clone();
    blank_use.active_uses.push(ActiveUse {
        key: id("bad-use"),
        line: credit_line("", None),
        place: room_place(),
        account: None,
        person: None,
        tree: None,
        project: None,
        purpose: None,
        ancestors: Vec::new(),
        at: Moment(60),
        held: 1,
        spent: 0,
        occupies_slot: false,
    });
    assert!(issuer.issue(&valid_empty, &facts, &blank_use).is_err());

    // Conflicting duplicate ActiveUse key and overflow in held + spent both hold.
    let base_use = ActiveUse {
        key: id("dup"),
        line: credit.line.clone(),
        place: room_place(),
        account: credit.account.clone(),
        person: credit.person,
        tree: credit.tree,
        project: credit.project.clone(),
        purpose: credit.purpose.clone(),
        ancestors: credit.ancestors.clone(),
        at: Moment(60),
        held: 10,
        spent: 0,
        occupies_slot: true,
    };
    let mut conflict = credit.clone();
    let mut mutated = base_use.clone();
    mutated.held = 11;
    conflict.active_uses = vec![base_use.clone(), mutated];
    assert!(issuer.issue(&valid_empty, &facts, &conflict).is_err());

    let mut overflow = credit.clone();
    let mut huge = base_use;
    huge.held = u64::MAX;
    huge.spent = 1;
    overflow.active_uses = vec![huge];
    assert!(issuer.issue(&valid_empty, &facts, &overflow).is_err());

    // Wrong payer or wrong unit on Cash line holds.
    let mut cash_snap = Snapshot::default();
    import_limit(&mut cash_snap, "house", cash_authority(100));
    let cash_read = verified(&cash_snap);

    let mut wrong_payer = issuer_facts(cash_line("Acorn", Some(100)), 5);
    wrong_payer.line.payer = id("other-payer");
    assert!(issuer.issue(&cash_read, &facts, &wrong_payer).is_err());

    let mut wrong_unit = issuer_facts(cash_line("Acorn", Some(100)), 5);
    wrong_unit.line.unit = Name::new("eur.cent");
    assert!(issuer.issue(&cash_read, &facts, &wrong_unit).is_err());

    // Incompatible time-rate tariff (`max_price`) holds for both Cash and Credit, even at amount 0.
    let mut priced_cash = cash_authority(100);
    priced_cash.max_price = Some(Tariff {
        quantum_ms: 1_000,
        units: 2,
    });
    let mut priced_snap = Snapshot::default();
    import_limit(&mut priced_snap, "cash-tariff", priced_cash);

    let mut priced_credit = cash_authority(100);
    priced_credit.kind = Kind::Ceiling;
    priced_credit.scope.line = LineKey {
        provider: "Acorn".into(),
        payer: id("house"),
        class: Class::Credit,
        unit: Name::new("model.unit.micro_usd"),
    };
    priced_credit.max_price = Some(Tariff {
        quantum_ms: 1_000,
        units: 2,
    });
    import_limit(&mut priced_snap, "credit-tariff", priced_credit);
    let priced_read = verified(&priced_snap);

    assert!(
        issuer
            .issue(
                &priced_read,
                &facts,
                &issuer_facts(cash_line("Acorn", Some(100)), 0)
            )
            .is_err()
    );
    assert!(
        issuer
            .issue(
                &priced_read,
                &facts,
                &issuer_facts(credit_line("Acorn", Some(100)), 0)
            )
            .is_err()
    );
}

#[test]
fn appending_tighter_person_limit_affects_next_admission_without_reopen() {
    let issuer = home_issuer();
    let facts = send_facts(100);

    let mut snapshot = Snapshot::default();
    import_limit(&mut snapshot, "house", cash_authority(100));

    let worker_20 = issuer_facts(cash_line("Acorn", None), 20);
    assert!(
        issuer
            .issue(&verified(&snapshot), &facts, &worker_20)
            .is_ok(),
        "first admission succeeds under provider authority"
    );

    // Append a tighter personal ceiling under the still-valid provider authority.
    let mut personal = cash_authority(12);
    personal.kind = Kind::Ceiling;
    personal.scope.person = Some(id("worker"));
    import_limit(&mut snapshot, "personal", personal);

    let updated = verified(&snapshot);
    assert!(
        issuer.issue(&updated, &facts, &worker_20).is_err(),
        "next admission on the same issuer reflects the appended person limit"
    );

    let worker_12 = issuer_facts(cash_line("Acorn", None), 12);
    let admitted = issuer
        .issue(&updated, &facts, &worker_12)
        .expect("at tighter person cap");
    assert_eq!(decode_evidence(&admitted).effective.len(), 2);

    // Another person is unaffected by worker's ceiling.
    let mut peer_20 = worker_20;
    peer_20.person = Some(id("peer"));
    assert!(issuer.issue(&updated, &facts, &peer_20).is_ok());
}

#[test]
fn active_uses_and_unknown_end_use_reduce_cap_and_slots_without_double_count() {
    let issuer = home_issuer();
    let facts = send_facts(256);

    let mut auth = cash_authority(20);
    auth.slots = Some(3);
    let mut scoped = cash_authority(15);
    scoped.kind = Kind::Ceiling;
    scoped.scope.person = Some(id("worker"));
    scoped.scope.tree = Some(id("root"));
    scoped.slots = Some(2);
    scoped.windows = vec![Window {
        label: "current".into(),
        from: Moment(50),
        until: Moment(100),
        cap: 12,
    }];

    let mut snapshot = Snapshot::default();
    import_limit(&mut snapshot, "house", auth.clone());
    import_limit(&mut snapshot, "personal", scoped.clone());

    let hold_a = ActiveUse {
        key: id("active-hold"),
        line: cash_line("Acorn", None),
        place: room_place(),
        account: Some("team".into()),
        person: Some(id("worker")),
        tree: Some(id("leaf-a")),
        project: Some("engine".into()),
        purpose: Some("inference".into()),
        ancestors: vec![id("root")],
        at: Moment(55),
        held: 3,
        spent: 0,
        occupies_slot: true,
    };
    let mut hold_a_alias_replay = hold_a.clone();
    hold_a_alias_replay.line.provider = "ac".into();

    // Unknown-end use: remains at its whole held amount (5) and occupies a slot.
    let unknown_end = ActiveUse {
        key: id("unknown-end"),
        line: cash_line("ac", None),
        place: room_place(),
        account: Some("team".into()),
        person: Some(id("worker")),
        tree: Some(id("leaf-b")),
        project: Some("engine".into()),
        purpose: Some("inference".into()),
        ancestors: vec![id("root")],
        at: Moment(58),
        held: 5,
        spent: 0,
        occupies_slot: true,
    };

    // Another payer's use does not reduce this line's cap or slots.
    let mut other_payer = hold_a.clone();
    other_payer.key = id("other-payer-use");
    other_payer.line.payer = id("someone-else");
    other_payer.held = 50;

    // With 2 slots total, hold_a (deduplicated) + unknown_end occupy both slots -> even 1 holds.
    let mut full_slots = issuer_facts(cash_line("ac", None), 1);
    full_slots.active_uses = vec![
        hold_a.clone(),
        hold_a_alias_replay.clone(),
        unknown_end.clone(),
        other_payer.clone(),
    ];
    assert!(
        issuer
            .issue(&verified(&snapshot), &facts, &full_slots)
            .is_err()
    );

    // Raise scoped slots to 3 in a fresh history so 1 slot remains; window room is 12 - (3 + 5) = 4.
    let mut snap3 = Snapshot::default();
    import_limit(&mut snap3, "house", auth);
    scoped.slots = Some(3);
    import_limit(&mut snap3, "personal", scoped);
    let read3 = verified(&snap3);

    let mut at_room = full_slots.clone();
    at_room.amount = 4;
    let admitted = issuer
        .issue(&read3, &facts, &at_room)
        .expect("deduplicated hold (3) + unknown-end (5) leaves room 4 and 1 slot");
    let shown = decode_evidence(&admitted);
    assert_eq!(
        (shown.room, shown.slots_left, shown.allowed),
        (Some(4), Some(1), true)
    );

    // Reversing active_uses and ancestors gives the exact same decision.
    let mut reversed = at_room.clone();
    reversed.active_uses.reverse();
    reversed.ancestors.reverse();
    let admitted_rev = issuer
        .issue(&read3, &facts, &reversed)
        .expect("order independent");
    assert_eq!(decode_evidence(&admitted_rev).room, Some(4));

    let mut over_room = at_room;
    over_room.amount = 5;
    assert!(issuer.issue(&read3, &facts, &over_room).is_err());

    // An unknown-end use from an earlier window still occupies a live slot and reduces overall cap.
    let mut earlier_unknown = unknown_end;
    earlier_unknown.at = Moment(40);
    let mut live_slot_case = issuer_facts(cash_line("ac", None), 7);
    live_slot_case.active_uses = vec![hold_a, earlier_unknown];
    let live_admitted = issuer
        .issue(&read3, &facts, &live_slot_case)
        .expect("overall cap 15 - 8 = 7 fits; 1 slot remains");
    let live_shown = decode_evidence(&live_admitted);
    assert_eq!((live_shown.room, live_shown.slots_left), (Some(7), Some(1)));
    live_slot_case.amount = 8;
    assert!(issuer.issue(&read3, &facts, &live_slot_case).is_err());
}

#[test]
fn direct_snapshot_entries_without_import_cover_all_classes_and_axes() {
    let issuer = home_issuer();
    let facts = send_facts(32);

    let mut credit_ceiling = cash_authority(50);
    credit_ceiling.kind = Kind::Ceiling;
    credit_ceiling.scope.line = LineKey {
        provider: "Acorn".into(),
        payer: id("house"),
        class: Class::Credit,
        unit: Name::new("model.unit.micro_usd"),
    };
    credit_ceiling.scope.place = Place {
        world: id("home"),
        facet: Axis::One(id("facet")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };

    let mut compute_ceiling = credit_ceiling.clone();
    compute_ceiling.scope.line.class = Class::ComputeSeconds;
    compute_ceiling.scope.line.unit = Name::new("gpu.second");
    compute_ceiling.cap = 10;

    let entry = Entry {
        signed: SigningAct {
            act: id("direct-act"),
            at: Moment(2),
            who: Holder::person(id("owner")),
        },
        change: Change {
            source: "direct".into(),
            place: world(),
            revision: 1,
            replaces: None,
            words: "direct snapshot".into(),
            spoken_at: Moment(1),
            limits: vec![cash_authority(40), credit_ceiling, compute_ceiling],
        },
    };
    let read = verified(&Snapshot {
        history: vec![entry],
    });

    assert!(
        issuer
            .issue(&read, &facts, &issuer_facts(cash_line("ac", None), 40))
            .is_ok()
    );
    assert!(
        issuer
            .issue(&read, &facts, &issuer_facts(cash_line("ac", None), 41))
            .is_err()
    );
    assert!(
        issuer
            .issue(&read, &facts, &issuer_facts(credit_line("ac", None), 50))
            .is_ok()
    );
    assert!(
        issuer
            .issue(&read, &facts, &issuer_facts(credit_line("ac", None), 51))
            .is_err()
    );

    let compute_line = Line {
        provider: "ac".into(),
        payer: id("house"),
        class: UnitClass::ComputeSeconds,
        unit: Name::new("gpu.second"),
        cap: None,
    };
    assert!(
        issuer
            .issue(&read, &facts, &issuer_facts(compute_line.clone(), 10))
            .is_ok()
    );
    assert!(
        issuer
            .issue(&read, &facts, &issuer_facts(compute_line, 11))
            .is_err()
    );
}
