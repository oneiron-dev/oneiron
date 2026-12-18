//! End-to-end Gate integration tests for Record filtering (`acts_only`, `actor`, `non_applied`),
//! per-page upkeep accounting (`gate.tick` and `gate.hear`), non-owner privacy, and preservation
//! of legacy asks and `checkin.erase_entries`.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, powers};
use core_decls::schedule::JobDecl;
use core_gate::call::{HandedValue, invitee::accept_on_own_proof, read_held};
use core_gate::core_body::part_a::memory::{self, PutRecordInput};
use core_gate::core_body::part_b::checkin::{AnswerArgs, ERASE_ENTRIES};
use core_gate::core_body::part_b::grant::{GIVE, SHOW, Shown};
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::core_body::part_b::vault::{
    Did, READ as VAULT_READ, RECEIPTS, ReceiptsAsk, ReceiptsCountedPage, ReceiptsCursor,
    ReceiptsFilterAsk, ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, ReceiptEnd, ReceiptId, Times};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place};
use core_rows::store::{KindDecl, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const P: Purpose = Purpose::new("test.record_filter");
const ANSWER: Name = Name::new("checkin.answer");
const PACK_INSTALL: Name = Name::new("pack.install");
const EAR: Name = Name::new("ear");
const EAR_HEARD: Name = Name::new("ear.heard");
const EAR_FORM: Name = Name::new("ear.form");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn world(name: &str) -> Place {
    Place::whole_world(Id::of(P, &[name.as_bytes()]))
}

fn call_id(name: &str, ms: u64) -> CallId {
    CallId::of(&[name.as_bytes(), &ms.to_le_bytes()])
}

struct Device {
    keys: Keystore,
    key: KeyHandle,
}

impl Device {
    fn new() -> Self {
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        Self { keys, key }
    }

    fn proof(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let message = gate.challenge_for(call, t).message();
        let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
        Presented::Key {
            key: self.keys.public(&self.key).unwrap(),
            signature: self.keys.sign(&self.key, purpose, &message).unwrap(),
        }
    }
}

#[derive(Clone, Copy)]
enum Who<'a> {
    Owner,
    Person(&'a Device),
}

struct QuietEar;

impl CompiledBody for QuietEar {
    fn pin(&self) -> Pin {
        ear_decl().pin()
    }
    fn call(
        &self,
        _verb: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _calls: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
    fn hook(
        &self,
        _verb: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn ear_decl() -> Declaration {
    let mut d = Declaration::new(EAR, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(
        Name::new("ear.log"),
        Name::new("ear.log"),
        Shape::Table,
    )];
    d.effects = vec![EffectDecl {
        name: Name::new("ear.keep"),
        guarded: false,
    }];
    d.hears = vec![core_memory::shapes::KIND_RECORD];
    let entry = VerbDecl::write(
        EAR_HEARD,
        EAR_FORM,
        EAR_FORM,
        core_checkin::classes::STANDING_GRANT_WORK,
        Undo::Unstated,
        &[Name::new("ear.keep")],
    );
    d.verbs = vec![VerbDecl {
        callers: Callers::CoreOnly,
        ..entry
    }];
    d.jobs = vec![JobDecl::hearing(EAR_HEARD).under_power(powers::WORK)];
    d.grant_asked.powers.extend([powers::WORK, powers::READ]);
    d
}

fn open_gate_with_ear() -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: vec![ear_decl()],
        bodies: vec![Arc::new(QuietEar)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1_000),
    })
    .unwrap()
}

fn call_for(
    gate: &mut Gate,
    who: Who<'_>,
    for_whom: Option<Holder>,
    name: &str,
    verb: Name,
    args: Vec<u8>,
    place: Place,
    ms: u64,
) -> CallAnswer {
    let (id, t) = (call_id(name, ms), at(ms));
    let from = gate
        .tables
        .verbs
        .get(&verb)
        .map(|v| v.decl.place)
        .unwrap_or(PlaceFrom::Call);
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args,
        ..ActInput::default()
    }
    .encode();
    let presented = match who {
        Who::Owner => gate.present_signing_key(id, t).unwrap(),
        Who::Person(device) => device.proof(gate, id, t),
    };
    gate.call(
        CallReq {
            call: id,
            verb,
            input,
            presented,
            for_whom,
            place,
        },
        t,
    )
}

fn call_args(
    gate: &mut Gate,
    who: Who<'_>,
    for_whom: Option<Holder>,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    place: Place,
    ms: u64,
) -> CallAnswer {
    call_for(
        gate,
        who,
        for_whom,
        name,
        verb,
        postcard::to_allocvec(args).unwrap(),
        place,
        ms,
    )
}

fn done(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected done: {other:?}"),
    }
}

fn let_in(gate: &mut Gate, label: &str, ms: u64) -> (PersonId, Device) {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let out = done(call_args(
        gate,
        Who::Owner,
        None,
        &format!("invite {label}"),
        INVITE,
        &invite,
        vault_place(),
        ms,
    ));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let device = Device::new();
    let joined = accept_on_own_proof(
        gate,
        &device.keys,
        &device.key,
        invited.invitation,
        secret,
        &format!("{label} accepts"),
        vault_place(),
        at(ms + 1),
    );
    done(joined.unwrap());
    (invited.person, device)
}

fn confirm_held(gate: &mut Gate, answer: CallAnswer, ms: u64) {
    let held = match answer {
        CallAnswer::Held { held, .. } => held,
        other => panic!("expected held: {other:?}"),
    };
    let (row, _) = read_held(&gate.store.snapshot(), &held).unwrap();
    let yes = AnswerArgs {
        ask: row.ask,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
        effect: row.effect,
    };
    done(call_args(
        gate,
        Who::Owner,
        None,
        "confirm",
        ANSWER,
        &yes,
        vault_place(),
        ms,
    ));
    for n in 1..=10 {
        let report = gate.tick(at(ms + n), TickBudget { max_steps: 1 });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        if read_held(&gate.store.snapshot(), &held).is_none() {
            return;
        }
    }
    panic!("held act did not resume after ticks");
}

fn filter_ask(from: u64, to: u64) -> ReceiptsFilterAsk {
    ReceiptsFilterAsk {
        from: Moment(from),
        to: Moment(to),
        after: None,
        under: None,
        order: ReceiptsOrder::Oldest,
        size: None,
        acts_only: None,
        actor: None,
        non_applied: None,
    }
}

fn query_bytes(
    gate: &mut Gate,
    who: Who<'_>,
    label: &str,
    args: &impl Serialize,
    ms: u64,
) -> Vec<u8> {
    done(call_args(
        gate,
        who,
        None,
        label,
        RECEIPTS,
        args,
        vault_place(),
        ms,
    ))
}

fn query_counted(
    gate: &mut Gate,
    who: Who<'_>,
    label: &str,
    ask: &ReceiptsFilterAsk,
    ms: u64,
) -> ReceiptsCountedPage {
    postcard::from_bytes(&query_bytes(gate, who, label, ask, ms)).unwrap()
}

fn put_record(gate: &mut Gate, who: Who<'_>, place: Place, text: &str, ms: u64) -> RowKey {
    let input = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::Observed,
        level: 0,
        written_from: Vec::new(),
        origin: format!("origin-{ms}").into_bytes(),
    };
    let out = done(call_args(
        gate,
        who,
        None,
        &format!("put {text}"),
        memory::PUT_RECORD,
        &input,
        place,
        ms,
    ));
    postcard::from_bytes(&out).unwrap()
}

#[test]
fn record_filters_real_gate_acts_actor_vs_for_whom_non_applied_and_upkeep() {
    let mut gate = open_gate_with_ear();
    let owner_id = gate.first_person().unwrap();
    let owner = Holder::person(owner_id);
    let machine = Holder::machine(gate.machine);
    let w = world("home");

    // Install hearing pack `ear` and tick to produce real `gate.tick` and `gate.hear` upkeep.
    done(call_for(
        &mut gate,
        Who::Owner,
        None,
        "install ear",
        PACK_INSTALL,
        ear_decl().encode(),
        vault_place(),
        1_100,
    ));
    let _ = gate.tick(at(1_150), TickBudget::default());
    let _ = gate.tick(at(1_160), TickBudget::default());

    // Invite Bob and grant him READ at vault + world.
    let (bob_id, bob_dev) = let_in(&mut gate, "Bob", 1_200);
    let bob = Holder::person(bob_id);
    let give = Give {
        holder: bob,
        role: None,
        powers: [powers::READ].into_iter().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call_args(
        &mut gate,
        Who::Owner,
        None,
        "give bob read",
        GIVE,
        &give,
        vault_place(),
        1_250,
    ));
    let shown: Shown = postcard::from_bytes(&done(call_args(
        &mut gate,
        Who::Owner,
        None,
        "show grants",
        SHOW,
        &(),
        vault_place(),
        1_260,
    )))
    .unwrap();
    let bob_grant = shown
        .grants
        .iter()
        .find(|(g, _)| g.holder == bob)
        .map(|(g, _)| g.id.0)
        .expect("bob's grant");

    // Owner write (travelling line + triggers ear hearing on tick).
    let rec_key = put_record(&mut gate, Who::Owner, w, "first note", 1_300);
    // Tick: arms & runs ear hearing -> real `gate.hear` and `gate.tick` upkeep!
    let _ = gate.tick(at(1_350), TickBudget::default());

    // Owner read (no lines, no acts -> Did::Read).
    done(call_args(
        &mut gate,
        Who::Owner,
        None,
        "owner vault read",
        VAULT_READ,
        &(),
        vault_place(),
        1_400,
    ));

    // Bob read acting `for_whom: Some(owner)` -> Receipt.actor = bob, Receipt.for_whom = owner!
    done(call_args(
        &mut gate,
        Who::Person(&bob_dev),
        Some(owner),
        "bob for owner read",
        VAULT_READ,
        &(),
        vault_place(),
        1_450,
    ));

    // Bob refused write (lacks power -> ReceiptEnd::Refused).
    let refused_ans = call_args(
        &mut gate,
        Who::Person(&bob_dev),
        None,
        "bob refused invite",
        INVITE,
        &InviteArgs {
            kind: PersonKind::Human,
            label: "Nope".into(),
            lasts: 1_000,
            by_link: false,
            asks_account: false,
        },
        vault_place(),
        1_500,
    );
    assert!(matches!(refused_ans, CallAnswer::Refused { .. }));

    // Owner held act (`memory.erase` -> ReceiptEnd::Held).
    let held_ans = call_args(
        &mut gate,
        Who::Owner,
        None,
        "owner erase held",
        memory::ERASE,
        &rec_key,
        w,
        1_550,
    );
    assert!(matches!(held_ans, CallAnswer::Held { .. }));

    // More upkeep ticks after the last user call to exercise the all-upkeep tail!
    let _ = put_record(&mut gate, Who::Owner, w, "second note", 1_600);
    let _ = gate.tick(at(1_650), TickBudget::default());

    // Freeze our observation window up to 1_700 (queries run at >= 2_000 so they don't enter window).
    let window_end = 1_700;

    // 1. Legacy ask vs plain ReceiptsFilterAsk: byte-for-byte identical, include gate.tick & gate.hear.
    let legacy_bytes = query_bytes(
        &mut gate,
        Who::Owner,
        "legacy",
        &ReceiptsAsk {
            from: Moment(0),
            to: Moment(window_end),
            after: None,
        },
        2_000,
    );
    let record_bytes = query_bytes(
        &mut gate,
        Who::Owner,
        "record",
        &ReceiptsRecordAsk {
            from: Moment(0),
            to: Moment(window_end),
            after: None,
            under: None,
            order: ReceiptsOrder::Oldest,
            size: None,
        },
        2_001,
    );
    let plain_filter_bytes = query_bytes(
        &mut gate,
        Who::Owner,
        "plain filter",
        &filter_ask(0, window_end),
        2_002,
    );
    assert_eq!(legacy_bytes, record_bytes);
    assert_eq!(record_bytes, plain_filter_bytes);
    let legacy_page: ReceiptsPage = postcard::from_bytes(&legacy_bytes).unwrap();
    let upkeep_in_legacy: u64 = legacy_page
        .receipts
        .iter()
        .filter(|r| matches!(r.verb.as_str(), "gate.tick" | "gate.hear"))
        .count() as u64;
    let has_tick = legacy_page
        .receipts
        .iter()
        .any(|r| r.verb.as_str() == "gate.tick");
    let has_hear = legacy_page
        .receipts
        .iter()
        .any(|r| r.verb.as_str() == "gate.hear");
    assert!(has_tick, "expected real gate.tick receipt in vault");
    assert!(has_hear, "expected real gate.hear receipt in vault");
    assert!(upkeep_in_legacy >= 2);

    // 2. Explicit opt-in (`acts_only: Some(false)` and `non_applied: Some(false)`) omits upkeep
    //    and reports exact `upkeep: Some(upkeep_in_legacy)`.
    for (idx, opt_in) in [
        ReceiptsFilterAsk {
            acts_only: Some(false),
            ..filter_ask(0, window_end)
        },
        ReceiptsFilterAsk {
            non_applied: Some(false),
            ..filter_ask(0, window_end)
        },
    ]
    .into_iter()
    .enumerate()
    {
        let page = query_counted(
            &mut gate,
            Who::Owner,
            &format!("opt-in-{idx}"),
            &opt_in,
            2_010 + idx as u64,
        );
        assert_eq!(page.upkeep, Some(upkeep_in_legacy));
        assert!(
            page.receipts
                .iter()
                .all(|r| !matches!(r.verb.as_str(), "gate.tick" | "gate.hear"))
        );
        assert_eq!(
            page.receipts.len() as u64 + upkeep_in_legacy,
            legacy_page.receipts.len() as u64
        );
    }

    // 3. `acts_only: Some(true)` returns only `Did::Act` non-upkeep receipts and same upkeep count.
    let acts = query_counted(
        &mut gate,
        Who::Owner,
        "acts only",
        &ReceiptsFilterAsk {
            acts_only: Some(true),
            ..filter_ask(0, window_end)
        },
        2_020,
    );
    assert!(!acts.receipts.is_empty());
    assert!(acts.receipts.iter().all(|r| r.did == Did::Act));
    assert!(
        acts.receipts
            .iter()
            .all(|r| !matches!(r.verb.as_str(), "gate.tick" | "gate.hear"))
    );
    assert_eq!(acts.upkeep, Some(upkeep_in_legacy));

    // 4. `actor` filters by `Receipt.actor` (NOT `for_whom`):
    //    Bob's `vault.read` with `for_whom = owner` MUST appear under `actor = bob`, NOT `actor = owner`.
    let by_bob = query_counted(
        &mut gate,
        Who::Owner,
        "by bob",
        &ReceiptsFilterAsk {
            actor: Some(bob),
            ..filter_ask(0, window_end)
        },
        2_030,
    );
    assert!(by_bob.receipts.iter().all(|r| r.actor == bob));
    assert!(
        by_bob
            .receipts
            .iter()
            .any(|r| r.verb == VAULT_READ && r.at == Moment(1_450)),
        "bob's delegated read must match actor=bob"
    );
    assert_eq!(by_bob.upkeep, Some(0));

    let by_owner = query_counted(
        &mut gate,
        Who::Owner,
        "by owner",
        &ReceiptsFilterAsk {
            actor: Some(owner),
            ..filter_ask(0, window_end)
        },
        2_031,
    );
    assert!(by_owner.receipts.iter().all(|r| r.actor == owner));
    assert!(
        !by_owner
            .receipts
            .iter()
            .any(|r| r.verb == VAULT_READ && r.at == Moment(1_450)),
        "bob's read with for_whom=owner must NOT match actor=owner"
    );
    assert_eq!(by_owner.upkeep, Some(0));

    let by_machine = query_counted(
        &mut gate,
        Who::Owner,
        "by machine",
        &ReceiptsFilterAsk {
            actor: Some(machine),
            ..filter_ask(0, window_end)
        },
        2_032,
    );
    assert_eq!(by_machine.upkeep, Some(upkeep_in_legacy));

    // 5. `under` combined with `actor` narrows to receipts under Bob's Grant.
    let under_bob = query_counted(
        &mut gate,
        Who::Owner,
        "under bob grant",
        &ReceiptsFilterAsk {
            under: Some(bob_grant),
            actor: Some(bob),
            ..filter_ask(0, window_end)
        },
        2_035,
    );
    assert_eq!(under_bob.receipts.len(), 1);
    assert_eq!(under_bob.receipts[0].at, Moment(1_450));
    assert_eq!(under_bob.upkeep, Some(0));

    // 6. `non_applied: Some(true)` returns Refused and Held (and FirstCommit), never Applied.
    let non_app = query_counted(
        &mut gate,
        Who::Owner,
        "non applied",
        &ReceiptsFilterAsk {
            non_applied: Some(true),
            ..filter_ask(0, window_end)
        },
        2_040,
    );
    assert!(
        non_app
            .receipts
            .iter()
            .all(|r| r.end != ReceiptEnd::Applied)
    );
    assert!(
        non_app
            .receipts
            .iter()
            .any(|r| r.end == ReceiptEnd::Refused)
    );
    assert!(non_app.receipts.iter().any(|r| r.end == ReceiptEnd::Held));
    assert_eq!(non_app.upkeep, Some(upkeep_in_legacy));

    // 7. Paging with `size: Some(2)` in BOTH Oldest and Newest preserves every match and sums
    //    per-page `upkeep` to `upkeep_in_legacy` with zero double counting.
    let mut clock = 2_100;
    for order in [ReceiptsOrder::Oldest, ReceiptsOrder::Newest] {
        let mut ask = ReceiptsFilterAsk {
            order,
            size: Some(2),
            acts_only: Some(true),
            ..filter_ask(0, window_end)
        };
        let mut paged_ids: Vec<ReceiptId> = Vec::new();
        let mut paged_upkeep = 0u64;
        loop {
            clock += 1;
            let page = query_counted(
                &mut gate,
                Who::Owner,
                &format!("page-{order:?}-{clock}"),
                &ask,
                clock,
            );
            paged_ids.extend(page.receipts.iter().map(|r| r.receipt));
            paged_upkeep += page.upkeep.expect("counted page carries upkeep");
            if page.next.is_none() {
                break;
            }
            ask.after = page.next;
        }
        let mut want: Vec<ReceiptId> = acts.receipts.iter().map(|r| r.receipt).collect();
        if order == ReceiptsOrder::Newest {
            want.reverse();
        }
        assert_eq!(paged_ids, want);
        assert_eq!(paged_upkeep, upkeep_in_legacy);
    }

    // 8. Non-owner (Bob, who holds READ!) receives empty pages with NO upkeep count or cursor leak.
    let bob_legacy_bytes = query_bytes(
        &mut gate,
        Who::Person(&bob_dev),
        "bob legacy",
        &filter_ask(0, window_end),
        2_200,
    );
    assert_eq!(
        bob_legacy_bytes,
        postcard::to_allocvec(&ReceiptsPage {
            receipts: Vec::new(),
            next: None,
        })
        .unwrap()
    );
    let bob_counted = query_counted(
        &mut gate,
        Who::Person(&bob_dev),
        "bob counted",
        &ReceiptsFilterAsk {
            acts_only: Some(true),
            size: Some(1),
            ..filter_ask(0, window_end)
        },
        2_201,
    );
    assert_eq!(
        bob_counted,
        ReceiptsCountedPage {
            receipts: Vec::new(),
            next: None,
            upkeep: Some(0),
        }
    );
}

#[test]
fn checkin_erase_entries_is_preserved_alongside_filtered_record() {
    let mut gate = open_gate_with_ear();
    let w = world("erase-world");
    let rec_key = put_record(&mut gate, Who::Owner, w, "to erase", 1_100);
    let held = call_args(
        &mut gate,
        Who::Owner,
        None,
        "erase record",
        memory::ERASE,
        &rec_key,
        w,
        1_200,
    );
    confirm_held(&mut gate, held, 1_250);

    // `checkin.erase_entries` still reports the erase entry unchanged.
    let entries_bytes = done(call_args(
        &mut gate,
        Who::Owner,
        None,
        "read erase entries",
        ERASE_ENTRIES,
        &(),
        vault_place(),
        1_400,
    ));
    let entries: Vec<core_checkin::EraseEntry> = postcard::from_bytes(&entries_bytes).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].verb, memory::ERASE);

    // Filtered Record over the erase stretch reports the held/applied acts and counts tick upkeep.
    let page = query_counted(
        &mut gate,
        Who::Owner,
        "record after erase",
        &ReceiptsFilterAsk {
            acts_only: Some(true),
            size: Some(2),
            ..filter_ask(0, 1_399)
        },
        1_410,
    );
    assert_eq!(page.receipts.len(), 2);
    assert!(page.upkeep.is_some());
    assert!(page.next.is_some());
    let rest = query_counted(
        &mut gate,
        Who::Owner,
        "record after erase page 2",
        &ReceiptsFilterAsk {
            after: page.next,
            acts_only: Some(true),
            size: Some(50),
            ..filter_ask(0, 1_399)
        },
        1_420,
    );
    let all_verbs: Vec<Name> = page
        .receipts
        .iter()
        .chain(&rest.receipts)
        .map(|r| r.verb.clone())
        .collect();
    assert!(all_verbs.contains(&memory::ERASE));
    assert!(
        all_verbs
            .iter()
            .all(|v| !matches!(v.as_str(), "gate.tick" | "gate.hear"))
    );
    // Verify cursor type round-trip.
    let _: Option<ReceiptsCursor> = rest.next;
    assert_eq!(rest.next, None);
}
