//! A hosted Owner with two independent device keystores on one engine.
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::ask::{handover_key, read_handover};
use core_checkin::{AskId, AskTo, ProofKind, Reply, Silence, read_ask};
use core_decls::grant::Holder;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, HANDOVER, HandoverArgs, HandoverTarget, OPEN_ASKS, OpenAskSeen,
};
use core_gate::core_body::part_b::people::{ENROL_KEY, EnrolPinnedKeyArgs};
use core_gate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use core_gate::{
    CallAnswer, CallId, CallReq, Gate, Origin, Ports, ReceiptEnd, Times, commit, judge,
};
use core_pack_api::ActInput;
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, Presented};
use core_rows::scope::Moment;
use core_rows::store::Batch;
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use core_vault::{ActBody, SignedAct, log};
use serde::Serialize;

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn account() -> Id {
    Id::of(Purpose::new("test.handover"), &[b"hosted account"])
}

fn owner(gate: &Gate) -> PersonId {
    gate.folded.people.first_person().unwrap()
}

struct Device {
    keys: Keystore,
    handle: KeyHandle,
}

impl Device {
    fn new() -> Self {
        let mut keys = Keystore::in_memory();
        let handle = keys.generate();
        Self { keys, handle }
    }

    fn key(&self) -> PublicKey {
        self.keys.public(&self.handle).unwrap()
    }

    fn possession(&self, gate: &Gate, who: PersonId, class: KeyClass) -> Signature {
        let msg = possession_message(gate.folded.vault.vault(), who, self.key(), class);
        self.keys
            .sign(&self.handle, PURPOSE_KEY_POSSESSION, &msg)
            .unwrap()
    }

    fn target(&self, gate: &Gate) -> HandoverArgs {
        HandoverArgs {
            person: owner(gate),
            key: self.key(),
            class: KeyClass::Device,
            possession: self.possession(gate, owner(gate), KeyClass::Device),
            pinned: None,
        }
    }
}

/// Start B's first-key commit: the host signs the enrolment; the independent
/// device signs its own binding and the setting of the recovery root.
fn hosted() -> (Gate, Device) {
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::HostedFor { account: account() },
        first_person: "Owner".into(),
        times: at(1000),
    })
    .unwrap();
    let device = Device::new();
    let root = Device::new();
    let first = owner(&gate);
    let drafts = core_people::start::first_owner_key_hosted_with_kit(
        &gate.folded.people,
        first,
        device.key(),
        device.possession(&gate, first, KeyClass::Device),
        (root.key(), Device::new().key()),
        root.possession(&gate, first, KeyClass::RecoveryRoot),
    )
    .unwrap();
    let host = gate.signing_key.unwrap();
    let host_key = gate.keystore.public(&host).unwrap();
    let view = gate.store.snapshot();
    let seq = log::signer_seq(&view, &host_key).unwrap().last + 1;
    let mut parents = log::heads(&view);
    parents.sort();
    let mut plan = plan_of(
        CallId::of(&[b"first device"]),
        ENROL_KEY,
        Holder::person(first),
        Origin::Host,
        ReceiptEnd::Applied,
        Batch::new(),
    );
    for (keys, key, seq, draft) in [
        (&gate.keystore, host, seq, drafts.enrol),
        (&device.keys, device.handle, 1, drafts.bind),
        (&device.keys, device.handle, 2, drafts.recovery_root),
    ] {
        let body = ActBody {
            vault: gate.folded.vault.vault(),
            kind: draft.kind,
            payload: draft.payload,
            signer: keys.public(&key).unwrap(),
            seq,
            parents,
            at: Moment(2000),
            actor: None,
        };
        let act = SignedAct::sign(body, keys, &key).unwrap();
        parents = vec![act.id()];
        plan.acts.push(act);
    }
    commit::commit_at(&mut gate, plan, at(2000)).unwrap();
    assert!(gate.folded.people.owner_key_required());
    assert_eq!(gate.folded.people.person_of_key(&device.key()), Some(first));
    (gate, device)
}

fn frame(args: &impl Serialize) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode()
}

/// With no confirming device, present only the host's challenge-bound account word.
fn call(
    gate: &mut Gate,
    device: Option<&Device>,
    ms: u64,
    id: CallId,
    verb: Name,
    args: &impl Serialize,
) -> CallAnswer {
    let challenge = gate.challenge_for(id, at(ms));
    let presented = match device {
        None => gate
            .vouch_for_sign_in(&challenge, owner(gate), account())
            .unwrap(),
        Some(d) => Presented::Key {
            key: d.key(),
            signature: d
                .keys
                .sign(
                    &d.handle,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    &challenge.message(),
                )
                .unwrap(),
        },
    };
    gate.call(
        CallReq {
            call: id,
            verb,
            input: frame(args),
            presented,
            for_whom: None,
            place: vault_place(),
        },
        at(ms),
    )
}

fn done<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
    let CallAnswer::Done { output, .. } = answer else {
        panic!("expected done: {answer:?}")
    };
    postcard::from_bytes(&output).unwrap()
}

fn listing(gate: &mut Gate, device: Option<&Device>, ms: u64) -> Vec<OpenAskSeen> {
    done(call(
        gate,
        device,
        ms,
        CallId::of(&[b"list", &ms.to_le_bytes()]),
        OPEN_ASKS,
        &(),
    ))
}

fn check_forms(seen: &OpenAskSeen) {
    let shown = serde_json::to_value(seen).unwrap();
    assert_eq!(shown["target"], serde_json::to_value(&seen.target).unwrap());
    let mut ordinary = seen.clone();
    ordinary.target = None;
    assert!(
        serde_json::to_value(&ordinary)
            .unwrap()
            .get("target")
            .is_none()
    );
    let mixed = vec![ordinary, seen.clone()];
    let bytes = postcard::to_allocvec(&mixed).unwrap();
    assert_eq!(
        postcard::from_bytes::<Vec<OpenAskSeen>>(&bytes).unwrap(),
        mixed
    );
}

#[test]
fn file_device_handover() {
    let (mut gate, first) = hosted();
    let new = Device::new();
    let mut args = new.target(&gate);
    let pins =
        core_vault::signer_pinned(&new.keys, &new.handle, gate.folded.vault.vault().unwrap())
            .unwrap();
    args.pinned = Some(pins.clone());
    let id = CallId::of(&[b"request enrolment"]);
    let ask: AskId = done(call(&mut gate, None, 3000, id, HANDOVER, &args));
    let again: AskId = done(call(&mut gate, None, 3001, id, HANDOVER, &args));
    assert_eq!(again, ask);
    let changed = Device::new().target(&gate);
    assert!(
        matches!(call(&mut gate, None, 3002, id, HANDOVER, &changed),
        CallAnswer::Refused { refusal, .. } if refusal.word == core_gate::words::CALL_ID_REUSED)
    );
    assert!(listing(&mut gate, None, 3003).is_empty());
    let listed = listing(&mut gate, Some(&first), 3004);
    assert_eq!(listed.len(), 1);
    let seen = &listed[0];
    assert_eq!(seen.ask, ask);
    assert_eq!(
        seen.target,
        Some(HandoverTarget {
            person: owner(&gate),
            key: new.key(),
            class: KeyClass::Device
        })
    );
    assert_eq!(seen.verb, Some(ENROL_KEY));
    assert_eq!(seen.place, Some(vault_place()));
    assert_eq!(seen.opened_at, Moment(3000));
    check_forms(seen);
    assert_eq!(seen.answer_kinds, [ProofKind::HolderKey].into());
    let target = frame(&EnrolPinnedKeyArgs {
        person: owner(&gate),
        key: new.key(),
        class: KeyClass::Device,
        possession: Some(args.possession),
        pinned: pins,
    });
    assert_eq!(
        seen.effect,
        judge::effect_of(id, &ENROL_KEY, &target, &vault_place())
    );
    let view = gate.store.snapshot();
    let (row, _) = read_ask(&view, ask).unwrap();
    let (request, _) = read_handover(&view, ask).unwrap();
    assert_eq!(request.call, id.0);
    assert_eq!(request.requester, core_people::ProofKind::SignIn);
    assert_eq!(request.frame, target);
    assert_eq!(request.effect, row.act.effect);
    assert_eq!(row.to, AskTo::OwnProof(owner(&gate)));
    assert!(
        row.act
            .reaches
            .contains(&core_checkin::effects::KEYS_OR_RECOVERY_CHANGE)
    );
    assert_eq!(row.silence, Silence::Hold);
    assert!(core_gate::call::read_held(&view, &judge::held_of(id)).is_none());
    assert!(gate.folded.people.key_record(&new.key()).is_none());
}

#[test]
fn sender_and_sign_in_cannot_read_and_an_ordinary_answer_never_releases_the_ask() {
    let (mut gate, first) = hosted();
    let new = Device::new();
    let mut args = new.target(&gate);
    let bad = CallId::of(&[b"wrong person"]);
    args.person = PersonId::of(&[b"someone else"]);
    args.possession = new.possession(&gate, args.person, args.class);
    assert!(matches!(
        call(&mut gate, None, 3000, bad, HANDOVER, &args),
        CallAnswer::Refused { .. }
    ));
    let args = new.target(&gate);
    let id = CallId::of(&[b"from a key"]);
    let ask: AskId = done(call(&mut gate, Some(&first), 3100, id, HANDOVER, &args));
    assert!(listing(&mut gate, Some(&first), 3200).is_empty());
    assert!(listing(&mut gate, None, 3300).is_empty());
    let (request, _) = read_handover(&gate.store.snapshot(), ask).unwrap();
    let answer = AnswerArgs {
        ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect: request.effect,
    };
    let remove = plan_of(
        CallId::of(&[b"lost companion"]),
        HANDOVER,
        Holder::person(owner(&gate)),
        Origin::Host,
        ReceiptEnd::Applied,
        Batch::new().delete(handover_key(ask)),
    );
    commit::commit_at(&mut gate, remove, at(3400)).unwrap();
    assert_eq!(
        read_handover(&gate.store.snapshot(), ask).unwrap_err().word,
        core_checkin::words::NO_SUCH_ASK
    );
    let reply = CallId::of(&[b"ordinary answer"]);
    let result = call(&mut gate, Some(&first), 3500, reply, ANSWER, &answer);
    let CallAnswer::Refused { refusal, .. } = result else {
        panic!("ordinary answer was not refused: {result:?}")
    };
    assert_eq!(refusal.word, core_checkin::words::PROOF_NOT_ACCEPTED);
    let (row, _) = read_ask(&gate.store.snapshot(), ask).unwrap();
    assert!(row.settlement.is_none());
    assert!(gate.folded.people.key_record(&new.key()).is_none());
}
