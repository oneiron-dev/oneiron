//! Discover openings and answer names using the same registered wire forms as an app.
use core_base::register::Name;
use core_checkin::{Act, Asker, Here, ProofKind, Undo, ask::opening, classes};
use core_decls::{
    grant::{Holder, owner_open_key, powers},
    setting::{SetBy, Value},
};
use core_gate::call::{
    FrozenActor, FrozenOrigin, HandedValue, HeldAct, held_key, invitee::accept_on_own_proof,
};
use core_gate::core_body::part_a::{pack, scope, setting};
use core_gate::core_body::part_b::{
    checkin, grant,
    people::{INVITE, InviteArgs, Invited},
    vault,
};
use core_gate::kinds::{
    KIND_HELD,
    opening::{Binding, release, reserve},
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{
    ActHeader, CallAnswer, CallId, CallReq, CommitPlan, Gate, HeldId, Origin, Ports, ReceiptEnd,
    Times,
};
use core_gate_read::opening::{
    OpeningBinding, OpeningChoice, OpeningRequest, OpeningSource, OpeningTarget, REQUEST_OPENING,
};
use core_grant::{
    GrantKind, Reach,
    fold::{Give, TakeBack},
    setting_key_power,
};
use core_pack_api::{ActInput, PlaceFrom, forms::FormWalker};
use core_people::{PersonId, PersonKind, Presented, Proved, Strength};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft};
use core_secret::{KeyHandle, Keystore};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value as Json, json};

struct App<'a> {
    output: Name,
    bytes: &'a [u8],
    value: Option<Json>,
}

impl FormWalker for App<'_> {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        if self.output != name {
            return;
        }
        let (decoded, rest) = postcard::take_from_bytes::<T>(self.bytes).unwrap();
        assert!(rest.is_empty());
        assert_eq!(postcard::to_allocvec(&decoded).unwrap(), self.bytes);
        self.value = Some(serde_json::to_value(&decoded).unwrap());
    }
    fn bytes(&mut self, name: Name) {
        assert_ne!(self.output, name);
    }
}

fn app(gate: &Gate, verb: Name, bytes: &[u8]) -> Json {
    let output = gate.verbs.get(&verb).unwrap().entry.decl.output.clone();
    let mut app = App {
        output,
        bytes,
        value: None,
    };
    core_gate_bodies::forms::all(&mut app);
    app.value.expect("registered output form")
}

fn times(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms + 100),
    }
}

fn open() -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: vec![],
        bodies: vec![],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: times(1000),
    })
    .unwrap()
}

struct Device(Keystore, KeyHandle);

fn call(
    gate: &mut Gate,
    device: Option<&Device>,
    verb: Name,
    args: &impl Serialize,
    ms: u64,
) -> Vec<u8> {
    let place = vault_place();
    let id = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let t = times(ms);
    let presented = match device {
        Some(Device(keys, key)) => Presented::Key {
            key: keys.public(key).unwrap(),
            signature: keys
                .sign(
                    key,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    &gate.challenge_for(id, t).message(),
                )
                .unwrap(),
        },
        None => gate
            .present_signing_key(id, t)
            .unwrap_or(Presented::OneMachine),
    };
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..Default::default()
    }
    .encode();
    let req = CallReq {
        call: id,
        verb,
        input,
        presented,
        for_whom: None,
        place,
    };
    match gate.call(req, t) {
        CallAnswer::Done { output, .. } => output,
        CallAnswer::Held { held, .. } if device.is_none() => {
            let ask = core_checkin::open_asks(&gate.store.snapshot(), gate.first_person().unwrap())
                .into_iter()
                .find(|a| a.held_act == held.0)
                .unwrap();
            let args = checkin::AnswerArgs {
                ask: ask.id,
                reply: core_checkin::Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
                effect: ask.effect,
            };
            call(gate, None, checkin::ANSWER, &args, ms + 1);
            let tick = gate.tick(times(ms + 2), Default::default());
            assert!(tick.refused.is_empty(), "{:?}", tick.refused);
            Vec::new()
        }
        other => panic!("expected a completed call: {other:?}"),
    }
}

fn reader(gate: &mut Gate) -> (PersonId, Device) {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: "Reader".into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let bytes = call(gate, None, INVITE, &invite, 1100);
    let handed: HandedValue = postcard::from_bytes(&bytes).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let accepted = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        handed.value.as_slice().try_into().unwrap(),
        "reader joins",
        vault_place(),
        times(1200),
    );
    assert!(matches!(accepted.unwrap(), CallAnswer::Done { .. }));
    (invited.person, Device(keys, key))
}

// Promotion grants the role, not owner grade to a device already enrolled.
fn owner_without_owner_grade() {
    let mut gate = open();
    let (person, device) = reader(&mut gate);
    call(
        &mut gate,
        None,
        grant::MAKE_OWNER,
        &Holder::person(person),
        1300,
    );
    let folded = &gate.folded;
    assert!(folded.rooted && core_grant::is_owner(person, &folded.grant, &folded.people));
    let key = device.0.public(&device.1).unwrap();
    let proof = core_people::proof::resolve_key(&folded.people, &key).unwrap();
    assert_eq!(proof.person, person);
    assert!(!proof.owner_grade);
    check_catalogue(&mut gate, Some(&device), 1400, false);
}

// A forward is the step of a live run, proved for the session's caller alone.
fn forward(gate: &mut Gate, person: PersonId, verb: Name, ms: u64) -> Vec<u8> {
    use core_gate_read::carry::{self, CarrySession};
    let place = vault_place();
    let here = core_run::Here {
        machine: core_machine::MachineId(gate.machine),
        copy: gate.copy,
        now: times(ms).recording,
    };
    let opened = CallId::of(&[b"file", &ms.to_le_bytes()]);
    let work = core_run::WorkId(CallId::of(&[b"work", &ms.to_le_bytes()]).0);
    let new = core_run::NewWork {
        work,
        kind: core_run::WorkKind::new(Name::new("test.forward_read")),
        place,
        paid: false,
        named: [here.machine].into_iter().collect(),
        root: None,
        started_under: core_run::StartedUnder {
            act: opened.0,
            grant: None,
        },
        parent: None,
    };
    let (_, batch) = core_run::enqueue(&gate.store.snapshot(), &here, new, 60_000).unwrap();
    let pin = gate.tables.pins.first().unwrap().clone();
    let session = CarrySession {
        id: carry::session_id(work, opened),
        caller: Holder::person(person),
        sign_in_alone: false,
        bridge: pin.name.clone(),
        pin,
        work: work.0,
        opened_by: opened.0,
        place,
        targets: vec![core_pack_api::VerbPattern::Exact(verb.clone())],
        reads_only: true,
        opened: times(ms).authority,
        seat: None,
    };
    let draft = Draft::in_form(
        carry::session_key(work),
        carry::KIND_CARRY_SESSION,
        place,
        &session,
    )
    .unwrap();
    commit(gate, person, batch.put(draft), ms);
    let step = CallId::of(&[b"step", &ms.to_le_bytes()]);
    let origin = Origin::Nested {
        outer: step,
        chain: vec![session.caller],
        fills: None,
        in_fill: 0,
        audience: vec![],
        bound: vec![],
        read: vec![],
        carried: Some(core_gate::CarriedBy {
            session: session.id,
            bridge: session.bridge,
            pin: session.pin,
            step,
            work: work.0,
        }),
    };
    let req = CallReq {
        call: CallId::of(&[b"forward", &ms.to_le_bytes()]),
        verb,
        input: frame(&()),
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    };
    match core_gate::call::run(gate, req, origin, times(ms + 1)) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected a forwarded read: {other:?}"),
    }
}

fn check_catalogue(gate: &mut Gate, device: Option<&Device>, ms: u64, opened: bool) {
    let bytes = call(gate, device, pack::LIST_VERBS, &(), ms);
    assert_catalogue(gate, &bytes, opened);
}

fn assert_catalogue(gate: &Gate, bytes: &[u8], opened: bool) {
    let listing = app(gate, pack::LIST_VERBS, bytes);
    let rows = listing.as_array().unwrap();
    assert_eq!(rows.len(), gate.verbs.len());
    for (listed, row) in rows.iter().zip(gate.verbs.iter()) {
        assert_eq!(listed["name"], json!(row.entry.decl.name));
    }
    let receipts = rows
        .iter()
        .find(|v| v["name"] == json!(vault::RECEIPTS))
        .unwrap();
    let key = owner_open_key(vault::RECEIPTS.as_str()).unwrap();
    assert_eq!(receipts["opening"], json!({"key":key, "opened":opened}));
    let list = rows
        .iter()
        .find(|v| v["name"] == json!(pack::LIST_VERBS))
        .unwrap();
    assert!(list["opening"].is_null());
    assert_eq!(list["granted"], true);
}

fn grants(gate: &mut Gate, person: PersonId, device: &Device) {
    let holder = Holder::person(person);
    let key = owner_open_key(vault::RECEIPTS.as_str()).unwrap();
    let give = |power| {
        Give::new(
            holder,
            None,
            [power].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        )
    };
    call(gate, None, grant::GIVE, &give(powers::READ), 1300);
    check_catalogue(gate, None, 1400, true);
    check_catalogue(gate, Some(device), 1500, false);
    let power = setting_key_power(&key).unwrap();
    call(gate, None, grant::GIVE, &give(power.clone()), 1600);
    check_catalogue(gate, Some(device), 1700, true);
    let forwarded = forward(gate, person, pack::LIST_VERBS, 1750);
    assert_catalogue(gate, &forwarded, true);
    let grant = gate
        .folded
        .grant
        .standing_of(&holder)
        .into_iter()
        .find(|g| g.powers.contains(&power))
        .unwrap()
        .id;
    call(gate, None, grant::TAKE_BACK, &TakeBack { grant }, 1800);
    check_catalogue(gate, Some(device), 1900, false);
    let forwarded = forward(gate, person, pack::LIST_VERBS, 1950);
    assert_catalogue(gate, &forwarded, false);
    let slot = setting::SlotValue {
        key,
        value: Value::Bool(true),
        place: core_setting::SettingPlace::Vault,
    };
    call(gate, None, setting::SET, &slot, 2000);
    check_catalogue(gate, Some(device), 2100, true);
}

fn read_marks(gate: &mut Gate, key: &Name, expected: SetBy, ms: u64) {
    let bytes = call(gate, None, setting::READ, key, ms);
    let read = app(gate, setting::READ, &bytes);
    assert_eq!(read["key"], json!(key));
    assert_eq!(read["mark"], json!(expected));
    let bytes = call(gate, None, setting::LIST, &(), ms + 10);
    let list = app(gate, setting::LIST, &bytes);
    assert!(list.as_array().unwrap().contains(&read));
}

fn marks(gate: &mut Gate) {
    let key = gate
        .tables
        .keys
        .iter()
        .find(|k| k.set_by == SetBy::Normal)
        .unwrap()
        .name
        .clone();
    read_marks(gate, &key, SetBy::Normal, 2200);
    let change = setting::MarkMove {
        key: key.clone(),
        to: SetBy::Risky,
    };
    call(gate, None, setting::MOVE_MARK, &change, 2300);
    assert!(
        core_vault::log::acts(&gate.store.snapshot())
            .iter()
            .any(|act| act.body.kind == core_setting::ACT_MOVE_MARK
                && act.body.payload == change.encode())
    );
    read_marks(gate, &key, SetBy::Risky, 2400);
    let legacy = (
        key.clone(),
        Value::Int(1),
        core_setting::Source::Default,
        core_setting::SlotStanding::Settled,
    );
    let bytes = postcard::to_allocvec(&legacy).unwrap();
    let old = app(gate, setting::READ, &bytes);
    assert_eq!(old["key"], json!(key));
    assert!(old["mark"].is_null());
    let bytes = postcard::to_allocvec(&vec![legacy]).unwrap();
    assert_eq!(app(gate, setting::LIST, &bytes), json!([old]));
}

fn commit(gate: &mut Gate, actor: PersonId, batch: Batch, ms: u64) {
    let plan = CommitPlan {
        header: ActHeader {
            call: CallId::of(&[b"file", &ms.to_le_bytes()]),
            verb: REQUEST_OPENING,
            actor: Holder::person(actor),
            for_whom: Holder::person(actor),
            origin: Origin::Host,
            place: vault_place(),
            under: vec![],
            proved: None,
        },
        end: ReceiptEnd::Applied,
        word: None,
        batch,
        arrived: vec![],
        acts: vec![],
        clear: vec![],
        keep_answer: None,
    };
    core_gate::commit::commit_at(gate, plan, times(ms)).unwrap();
}

fn frame(args: &impl Serialize) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).unwrap(),
        ..Default::default()
    }
    .encode()
}

fn file(
    gate: &mut Gate,
    requester: PersonId,
    verb: Name,
    attached: bool,
    wrapped: bool,
    ms: u64,
) -> (Binding, OpeningBinding) {
    let owner = gate.first_person().unwrap();
    let place = vault_place();
    let key = owner_open_key(verb.as_str()).unwrap();
    let proposal = CallId::of(&[b"proposal", &ms.to_le_bytes()]);
    let act = Act {
        held_act: CallId::of(&[b"held", &ms.to_le_bytes()]).0,
        effect: CallId::of(&[b"effect", &ms.to_le_bytes()]).0,
        class: classes::REVERSIBLE_WORK,
        reaches: Default::default(),
        undo: Undo::Undoable,
        reach: Reach::At(place),
        place,
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    };
    let asker = Asker {
        person: requester,
        kind: PersonKind::Human,
        lineage: Default::default(),
        run: None,
        fork: None,
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    let here = Here {
        machine: gate.machine,
        copy: gate.copy.storage,
        now: times(ms).recording,
    };
    let snapshot = gate.store.snapshot();
    let (row, batch) = opening::open(&snapshot, &act, &asker, &[owner], false, &here).unwrap();
    let mut request = OpeningRequest {
        key: key.clone(),
        requester_reason: "stale note".into(),
        target: attached.then(|| OpeningTarget {
            verb: verb.clone(),
            frame: frame(&()),
        }),
    };
    let held = HeldAct {
        id: HeldId(act.held_act),
        call: proposal,
        verb: if wrapped { REQUEST_OPENING } else { verb },
        input: if wrapped { frame(&request) } else { frame(&()) },
        place,
        actor: FrozenActor::Person(Proved {
            person: requester,
            kind: core_people::ProofKind::SignIn,
            strength: Strength::HostWord,
            owner_grade: false,
        }),
        for_whom: None,
        origin: FrozenOrigin::Host,
        request: CallId::of(&[b"request", &ms.to_le_bytes()]).0,
        effect: act.effect,
        ask: row.id,
        under: vec![],
        reaches: vec![],
        seq: 0,
    };
    let slot = Binding {
        requester,
        key,
        reach: if wrapped { act.reach } else { Reach::Vault },
        ask: row.id,
        held: held.id,
        request: held.request,
        attached,
    };
    request.requester_reason = "words from the requester".into();
    let reserved = reserve(
        &snapshot,
        &slot,
        place,
        Some(&request.requester_reason),
        here.now,
        None,
    )
    .unwrap();
    let pending = Draft::of(held_key(&held.id), KIND_HELD, place, &held);
    commit(gate, requester, batch.and(reserved).put(pending), ms);
    let binding = OpeningBinding {
        vault: gate.folded.vault.vault(),
        machine: gate.machine,
        ask: row.id,
        owner,
        owner_kind: PersonKind::Human,
        requester,
        fork: None,
        place,
        reach: Reach::Vault,
        source: OpeningSource::Direct,
        proposal,
        request,
        effect: Some(act.effect),
        named: vec![],
    };
    (slot, binding)
}

fn preview(shown: &Json, binding: &OpeningBinding, once: bool) {
    let item = shown
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["ask"] == json!(binding.ask))
        .unwrap();
    assert!(item["target"].is_null());
    let opening = &item["opening"];
    assert_eq!(opening["key"], json!(binding.request.key));
    assert_eq!(opening["requester"], json!(binding.requester));
    assert_eq!(opening["reach"], json!(binding.reach));
    assert_eq!(
        opening["requester_reason"],
        binding.request.requester_reason
    );
    assert_eq!(
        opening["warning"],
        core_gate_read::opening::engine_warning(binding.request.target.is_some())
    );
    if let Some(target) = &binding.request.target {
        assert_eq!(opening["target"]["verb"], json!(target.verb));
        assert_eq!(opening["target"]["place"], json!(binding.place));
    } else {
        assert!(opening["target"].is_null());
    }
    let answers = opening["choices"].as_array().unwrap();
    let mut answers = answers.iter();
    for expected in binding.preview().unwrap().choices {
        if expected.choice == OpeningChoice::ApproveOnce && !once {
            continue;
        }
        let answer = answers.next().unwrap();
        assert_eq!(answer["choice"], json!(expected.choice));
        assert_eq!(answer["proof"], json!(expected.proof));
        assert_eq!(
            answer["call_name"],
            binding.call_name(expected.choice, expected.proof)
        );
    }
    assert!(answers.next().is_none());
}

fn asks(gate: &mut Gate, requester: PersonId, device: &Device) {
    let (slot, direct) = file(gate, requester, scope::ADD_TO_ROOM, true, false, 2500);
    let (_, wrapped) = file(gate, requester, scope::START_THREAD, true, true, 2600);
    let (_, key) = file(gate, requester, vault::RECEIPTS, false, true, 2700);
    let (_, read) = file(
        gate,
        requester,
        core_pack_api::READ_ROSTER,
        true,
        true,
        2800,
    );
    let bytes = call(gate, Some(device), checkin::OPEN_ASKS, &(), 2900);
    assert_eq!(app(gate, checkin::OPEN_ASKS, &bytes), json!([]));
    let forwarded = forward(gate, direct.owner, checkin::OPEN_ASKS, 2950);
    assert_eq!(app(gate, checkin::OPEN_ASKS, &forwarded), json!([]));
    let bytes = call(gate, None, checkin::OPEN_ASKS, &(), 3000);
    let shown = app(gate, checkin::OPEN_ASKS, &bytes);
    let indexed = core_checkin::open_asks(&gate.store.snapshot(), direct.owner);
    assert_eq!(shown.as_array().unwrap().len(), 4);
    for (item, ask) in shown.as_array().unwrap().iter().zip(indexed) {
        assert_eq!(item["ask"], json!(ask.id));
    }
    preview(&shown, &direct, true);
    preview(&shown, &wrapped, true);
    preview(&shown, &key, false);
    preview(&shown, &read, false);
    let batch = release(&gate.store.snapshot(), &slot).unwrap();
    commit(gate, requester, batch, 3100);
    let bytes = call(gate, None, checkin::OPEN_ASKS, &(), 3200);
    let left: Vec<checkin::OpenAskSeen> = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(left.len(), 3);
    assert!(left.iter().all(|a| a.ask != slot.ask));

    // A missing preview in the middle must not consume the following ask's id.
    let mut mixed = left;
    mixed[1].opening = None;
    let bytes = postcard::to_allocvec(&mixed).unwrap();
    assert_eq!(app(gate, checkin::OPEN_ASKS, &bytes), json!(mixed));
}

#[test]
fn opening_caller_marks() {
    owner_without_owner_grade();
    let mut gate = open();
    let (person, device) = reader(&mut gate);
    grants(&mut gate, person, &device);
    marks(&mut gate);
    asks(&mut gate, person, &device);
}
