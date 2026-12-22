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
use pack_budget_presets::policy::{
    self, Acts, Change, Class, Entry, Kind, Limit, LineKey, Scope, Shown, Snapshot, Window,
};
use pack_budget_presets::verbs;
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
