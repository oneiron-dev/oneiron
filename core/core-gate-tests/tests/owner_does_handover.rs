//! First eligible Owner device settles and performs a device hand-over directly.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::ask::{
    AskState, Handover, KIND_HANDOVER, SettledBy, Settlement, WORK_SETTLED, handover_key,
    read_handover, settled_go,
};
use core_checkin::{AskId, ProofKind, Reply, WithdrawReason, read_ask};
use core_decls::grant::Holder;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, HANDOVER, HandoverArgs, OPEN_ASKS, OpenAskSeen, WITHDRAW, WithdrawArgs,
};
use core_gate::core_body::part_b::people::{ENROL_KEY, EnrolKeyArgs, REMOVE_KEY};
use core_gate::open::{OpenArgs, OpenRequest, Start, StoreAt, plan_of, vault_place};
use core_gate::{
    CallAnswer, CallId, CallReq, Gate, Origin, Ports, ReceiptEnd, Times, commit, tick::TickBudget,
};
use core_pack_api::ActInput;
use core_people::acts::{
    KIND_KEY_ENROLLED, KeyClass, KeyEnrolment, KeyState, PURPOSE_KEY_POSSESSION, possession_message,
};
use core_people::{PersonId, Presented};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft};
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
    Id::of(Purpose::new("test.owner_handover"), &[b"hosted account"])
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

    fn target(&self, gate: &Gate, class: KeyClass) -> HandoverArgs {
        HandoverArgs {
            person: owner(gate),
            key: self.key(),
            class,
            possession: self.possession(gate, owner(gate), class),
            pinned: None,
        }
    }

    fn present(&self, gate: &Gate, call: CallId, ms: u64) -> Presented {
        let challenge = gate.challenge_for(call, at(ms));
        Presented::Key {
            key: self.key(),
            signature: self
                .keys
                .sign(
                    &self.handle,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    &challenge.message(),
                )
                .unwrap(),
        }
    }

    fn sign_frame(&self, frame: ActBody) -> SignedAct {
        SignedAct::sign(frame, &self.keys, &self.handle).unwrap()
    }
}

struct Kit {
    root: Device,
    anchor: Device,
}

impl Kit {
    fn new() -> Self {
        Self {
            root: Device::new(),
            anchor: Device::new(),
        }
    }

    fn present(&self, gate: &Gate, call: CallId, ms: u64) -> Presented {
        let message = gate.challenge_for(call, at(ms)).message();
        Presented::Kit {
            key: self.root.key(),
            signature: self
                .root
                .keys
                .sign(
                    &self.root.handle,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    &message,
                )
                .unwrap(),
            second: self
                .anchor
                .keys
                .sign(
                    &self.anchor.handle,
                    core_people::proof::PURPOSE_KIT_CALLER,
                    &message,
                )
                .unwrap(),
        }
    }
}

fn hosted_with(
    store: StoreAt,
    keystore: Keystore,
    line_raise_allowed: bool,
) -> (Gate, Device, Kit) {
    let args = OpenArgs {
        store,
        keystore,
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::HostedFor { account: account() },
        first_person: "Owner".into(),
        times: at(1000),
    };
    let mut gate =
        Gate::open_request(OpenRequest::from(args).line_raise_allowed(line_raise_allowed)).unwrap();
    let device = Device::new();
    let kit = Kit::new();
    let first = owner(&gate);
    let drafts = core_people::start::first_owner_key_hosted_with_kit(
        &gate.folded.people,
        first,
        device.key(),
        device.possession(&gate, first, KeyClass::Device),
        (kit.root.key(), kit.anchor.key()),
        kit.root.possession(&gate, first, KeyClass::RecoveryRoot),
    )
    .unwrap();
    let host = gate.signing_key.unwrap();
    let host_key = gate.keystore.public(&host).unwrap();
    let view = gate.store.snapshot();
    let seq = log::signer_seq(&view, &host_key).unwrap().last + 1;
    let mut parents = log::heads(&view);
    parents.sort();
    let mut plan = plan_of(
        CallId::of(&[b"first owner device"]),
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
    (gate, device, kit)
}

fn hosted() -> (Gate, Device, Kit) {
    hosted_with(StoreAt::InMemory, Keystore::in_memory(), false)
}

fn frame(args: &impl Serialize) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode()
}

fn call_presented(
    gate: &mut Gate,
    presented: Presented,
    ms: u64,
    id: CallId,
    verb: Name,
    args: &impl Serialize,
) -> CallAnswer {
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

fn call_device(
    gate: &mut Gate,
    device: Option<&Device>,
    ms: u64,
    id: CallId,
    verb: Name,
    args: &impl Serialize,
) -> CallAnswer {
    let presented = match device {
        None => {
            let challenge = gate.challenge_for(id, at(ms));
            gate.vouch_for_sign_in(&challenge, owner(gate), account())
                .unwrap()
        }
        Some(d) => d.present(gate, id, ms),
    };
    call_presented(gate, presented, ms, id, verb, args)
}

fn done<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
    let CallAnswer::Done { output, .. } = answer else {
        panic!("expected Done: {answer:?}");
    };
    postcard::from_bytes(&output).unwrap()
}

fn refused_word(answer: CallAnswer) -> Name {
    let CallAnswer::Refused { refusal, .. } = answer else {
        panic!("expected Refused: {answer:?}");
    };
    refusal.word
}

fn asks_to_sign(answer: &CallAnswer) -> bool {
    matches!(
        answer,
        CallAnswer::Refused { refusal, receipt: None }
            if refusal.word == core_gate::words::SIGN_THIS_FIRST
    )
}

fn listing(gate: &mut Gate, device: &Device, ms: u64) -> Vec<OpenAskSeen> {
    done(call_device(
        gate,
        Some(device),
        ms,
        CallId::of(&[b"list", &ms.to_le_bytes(), &device.key().to_stored()]),
        OPEN_ASKS,
        &(),
    ))
}

fn enrol_acts_for(gate: &Gate, target_key: PublicKey) -> Vec<SignedAct> {
    let view = gate.store.snapshot();
    log::acts(&view)
        .into_iter()
        .filter(|act| {
            act.body.kind == KIND_KEY_ENROLLED
                && postcard::from_bytes::<KeyEnrolment>(&act.body.payload)
                    .is_ok_and(|e| e.key == target_key)
        })
        .collect()
}

fn confirm_device_rounds(
    gate: &mut Gate,
    signer: &Device,
    call_id: CallId,
    args: &AnswerArgs,
    start_ms: u64,
) -> Option<Settlement> {
    let mut signed = Vec::new();
    for round in 0..4u64 {
        let ms = start_ms + round;
        if !signed.is_empty() {
            gate.hand_signed_acts(call_id, signed.clone());
        }
        let ans = call_device(gate, Some(signer), ms, call_id, ANSWER, args);
        if asks_to_sign(&ans) {
            let frames = gate.acts_to_sign(call_id, &signer.present(gate, call_id, ms), at(ms));
            assert!(
                !frames.is_empty(),
                "expected frame to sign in round {round}"
            );
            for body in frames {
                assert_eq!(body.signer, signer.key());
                if !signed.iter().any(|s: &SignedAct| s.body == body) {
                    signed.push(signer.sign_frame(body));
                }
            }
            continue;
        }
        return done(ans);
    }
    panic!("did not finish signing rounds within 4 rounds");
}

#[test]
fn owner_does_handover() {
    let (mut gate, device_a, kit) = hosted();
    let host_key = gate.keystore.public(&gate.signing_key.unwrap()).unwrap();
    let owner_id = owner(&gate);

    // 1. Non-confirming requester (SignIn) files a hand-over ask for device_b.
    let device_b = Device::new();
    let args_b = device_b.target(&gate, KeyClass::Device);
    let ask_b: AskId = done(call_device(
        &mut gate,
        None,
        3000,
        CallId::of(&[b"file-b"]),
        HANDOVER,
        &args_b,
    ));
    let effect_b = read_handover(&gate.store.snapshot(), ask_b)
        .unwrap()
        .0
        .effect;
    let approve_b = AnswerArgs {
        ask: ask_b,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect: effect_b,
    };

    // Ineligible proofs, proof adjectives, wrong effect, StopAsking, and Kit are all refused.
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            None,
            3010,
            CallId::of(&[b"signin-answer-b"]),
            ANSWER,
            &approve_b,
        )),
        core_checkin::words::PROOF_NOT_ACCEPTED
    );
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            3011,
            CallId::of(&[b"stop-asking-b"]),
            ANSWER,
            &AnswerArgs {
                reply: Reply::StopAsking,
                ..approve_b.clone()
            },
        )),
        core_checkin::words::FLOOR_NOT_LOOSENED
    );
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            3012,
            CallId::of(&[b"confirm-by-hand-b"]),
            ANSWER,
            &AnswerArgs {
                proof: ProofKind::ConfirmByHand,
                ..approve_b.clone()
            },
        )),
        core_checkin::words::PROOF_NOT_ACCEPTED
    );
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            3013,
            CallId::of(&[b"wrong-effect-b"]),
            ANSWER,
            &AnswerArgs {
                effect: Id::of(Purpose::new("test.owner_handover"), &[b"wrong"]),
                ..approve_b.clone()
            },
        )),
        core_checkin::words::OTHER_EFFECT
    );
    let kit_call = CallId::of(&[b"kit-answer-b"]);
    let kit_presented = kit.present(&gate, kit_call, 3014);
    assert_eq!(
        refused_word(call_presented(
            &mut gate,
            kit_presented,
            3014,
            kit_call,
            ANSWER,
            &approve_b,
        )),
        core_checkin::words::PROOF_NOT_ACCEPTED
    );

    // device_a confirms via its own signing rounds -> now Owner has TWO live Owner devices!
    let call_a_wins = CallId::of(&[b"device-a-approves-b"]);
    let first_round = call_device(
        &mut gate,
        Some(&device_a),
        3020,
        call_a_wins,
        ANSWER,
        &approve_b,
    );
    assert!(
        asks_to_sign(&first_round),
        "must request device signature first"
    );
    // A signature request is NOT a settlement.
    assert!(
        read_ask(&gate.store.snapshot(), ask_b)
            .unwrap()
            .0
            .settlement
            .is_none()
    );
    assert!(gate.folded.people.key_record(&device_b.key()).is_none());

    let frames_a = gate.acts_to_sign(
        call_a_wins,
        &device_a.present(&gate, call_a_wins, 3020),
        at(3020),
    );
    assert_eq!(frames_a.len(), 1);
    assert_eq!(frames_a[0].signer, device_a.key());
    assert_eq!(frames_a[0].kind, KIND_KEY_ENROLLED);
    gate.hand_signed_acts(call_a_wins, vec![device_a.sign_frame(frames_a[0].clone())]);
    let settled_b: Option<Settlement> = done(call_device(
        &mut gate,
        Some(&device_a),
        3021,
        call_a_wins,
        ANSWER,
        &approve_b,
    ));
    let settled_b = settled_b.expect("approval returns settlement");
    assert_eq!(settled_b.reply, Reply::ApproveOnce);
    assert_eq!(settled_b.by, vec![owner_id]);
    assert_eq!(settled_b.proof, Some(ProofKind::HolderKey));
    assert_eq!(settled_b.how, SettledBy::Answer);
    assert_eq!(settled_b.effect, effect_b);

    // Identical winning-call retell is idempotent and writes no second act.
    let retold_b: Option<Settlement> = done(call_device(
        &mut gate,
        Some(&device_a),
        3022,
        call_a_wins,
        ANSWER,
        &approve_b,
    ));
    assert_eq!(retold_b, Some(settled_b));

    let b_rec = gate.folded.people.key_record(&device_b.key()).unwrap();
    assert_eq!(b_rec.person, owner_id);
    assert_eq!(b_rec.state, KeyState::With);
    assert!(b_rec.owner_grade);
    let b_acts = enrol_acts_for(&gate, device_b.key());
    assert_eq!(b_acts.len(), 1);
    assert_eq!(b_acts[0].body.signer, device_a.key());
    assert_ne!(b_acts[0].body.signer, host_key);

    let snap = gate.store.snapshot();
    let (row_b, _) = read_ask(&snap, ask_b).unwrap();
    assert_eq!(row_b.state, AskState::Spent);
    assert_eq!(settled_go(&row_b), None);
    assert_eq!(
        read_handover(&snap, ask_b).unwrap_err().word,
        core_checkin::words::NO_SUCH_ASK
    );
    assert!(gate.store.markers(&WORK_SETTLED).is_empty());
    assert!(listing(&mut gate, &device_a, 3023).is_empty());

    // 2. Two live Owner devices (device_a and device_b) race for device_c:
    //    first valid commit wins, NOT first frame requested!
    let device_c = Device::new();
    let target_c = device_c.target(&gate, KeyClass::Device);
    let ask_c: AskId = done(call_device(
        &mut gate,
        None,
        4000,
        CallId::of(&[b"file-c"]),
        HANDOVER,
        &target_c,
    ));
    let effect_c = read_handover(&gate.store.snapshot(), ask_c)
        .unwrap()
        .0
        .effect;
    let approve_c = AnswerArgs {
        ask: ask_c,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect: effect_c,
    };

    // device_a requests its signing frame FIRST.
    let race_a = CallId::of(&[b"race-a"]);
    assert!(asks_to_sign(&call_device(
        &mut gate,
        Some(&device_a),
        4010,
        race_a,
        ANSWER,
        &approve_c,
    )));
    let frame_race_a = gate.acts_to_sign(race_a, &device_a.present(&gate, race_a, 4010), at(4010));
    assert_eq!(frame_race_a.len(), 1);
    let signed_race_a = device_a.sign_frame(frame_race_a[0].clone());

    // device_b requests its signing frame SECOND, while ask_c is still Open.
    let race_b = CallId::of(&[b"race-b"]);
    assert!(asks_to_sign(&call_device(
        &mut gate,
        Some(&device_b),
        4011,
        race_b,
        ANSWER,
        &approve_c,
    )));
    let frame_race_b = gate.acts_to_sign(race_b, &device_b.present(&gate, race_b, 4011), at(4011));
    assert_eq!(frame_race_b.len(), 1);
    assert_eq!(frame_race_b[0].signer, device_b.key());
    let signed_race_b = device_b.sign_frame(frame_race_b[0].clone());

    // device_b commits FIRST and wins!
    gate.hand_signed_acts(race_b, vec![signed_race_b]);
    let settled_c: Option<Settlement> = done(call_device(
        &mut gate,
        Some(&device_b),
        4012,
        race_b,
        ANSWER,
        &approve_c,
    ));
    assert_eq!(settled_c.as_ref().unwrap().reply, Reply::ApproveOnce);

    let c_acts = enrol_acts_for(&gate, device_c.key());
    assert_eq!(c_acts.len(), 1);
    assert_eq!(c_acts[0].body.signer, device_b.key());
    assert_ne!(c_acts[0].body.signer, device_a.key());
    assert_ne!(c_acts[0].body.signer, host_key);

    // device_a now hands its already-signed act -> refused ALREADY_SETTLED, no second act!
    gate.hand_signed_acts(race_a, vec![signed_race_a]);
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            4013,
            race_a,
            ANSWER,
            &approve_c,
        )),
        core_checkin::words::ALREADY_SETTLED
    );
    // Late Deny and fresh late ApproveOnce from the other Owner device are both refused.
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            4014,
            CallId::of(&[b"late-deny-c"]),
            ANSWER,
            &AnswerArgs {
                reply: Reply::Deny,
                ..approve_c.clone()
            },
        )),
        core_checkin::words::ALREADY_SETTLED
    );
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            4015,
            CallId::of(&[b"late-approve-c"]),
            ANSWER,
            &approve_c,
        )),
        core_checkin::words::ALREADY_SETTLED
    );
    assert_eq!(enrol_acts_for(&gate, device_c.key()).len(), 1);

    // 3. Filing device (device_a) files a hand-over ask for device_d:
    //    filing device's own approval is refused; eligible device_b confirms; device_c's late
    //    approval/deny is refused.
    let device_d = Device::new();
    let target_d = device_d.target(&gate, KeyClass::Device);
    let ask_d: AskId = done(call_device(
        &mut gate,
        Some(&device_a),
        5000,
        CallId::of(&[b"file-d-by-a"]),
        HANDOVER,
        &target_d,
    ));
    let effect_d = read_handover(&gate.store.snapshot(), ask_d)
        .unwrap()
        .0
        .effect;
    let approve_d = AnswerArgs {
        ask: ask_d,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect: effect_d,
    };

    // Filing device's own approval (and deny) are refused!
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            5005,
            CallId::of(&[b"self-approve-d"]),
            ANSWER,
            &approve_d,
        )),
        core_checkin::words::OWN_ASK
    );
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            5006,
            CallId::of(&[b"self-deny-d"]),
            ANSWER,
            &AnswerArgs {
                reply: Reply::Deny,
                ..approve_d.clone()
            },
        )),
        core_checkin::words::OWN_ASK
    );
    assert!(gate.folded.people.key_record(&device_d.key()).is_none());

    // Eligible device_b confirms device_d via its signing rounds.
    let settled_d = confirm_device_rounds(
        &mut gate,
        &device_b,
        CallId::of(&[b"b-confirms-d"]),
        &approve_d,
        5010,
    )
    .expect("settled");
    assert_eq!(settled_d.reply, Reply::ApproveOnce);
    let d_acts = enrol_acts_for(&gate, device_d.key());
    assert_eq!(d_acts.len(), 1);
    assert_eq!(d_acts[0].body.signer, device_b.key());
    assert_ne!(d_acts[0].body.signer, device_a.key());
    assert_ne!(d_acts[0].body.signer, host_key);
    assert!(
        gate.folded
            .people
            .key_record(&device_d.key())
            .unwrap()
            .owner_grade
    );

    // Late answers from device_c (another live Owner device) are refused with no second execution.
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_c),
            5020,
            CallId::of(&[b"c-late-approve-d"]),
            ANSWER,
            &approve_d,
        )),
        core_checkin::words::ALREADY_SETTLED
    );
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_c),
            5021,
            CallId::of(&[b"c-late-deny-d"]),
            ANSWER,
            &AnswerArgs {
                reply: Reply::Deny,
                ..approve_d.clone()
            },
        )),
        core_checkin::words::ALREADY_SETTLED
    );
    assert_eq!(enrol_acts_for(&gate, device_d.key()).len(), 1);

    // 4. Deny settles cleanly with zero enrolment and blocks any later approval.
    let device_e = Device::new();
    let target_e = device_e.target(&gate, KeyClass::Device);
    let ask_e: AskId = done(call_device(
        &mut gate,
        None,
        6000,
        CallId::of(&[b"file-e"]),
        HANDOVER,
        &target_e,
    ));
    let effect_e = read_handover(&gate.store.snapshot(), ask_e)
        .unwrap()
        .0
        .effect;
    let deny_e = AnswerArgs {
        ask: ask_e,
        reply: Reply::Deny,
        proof: ProofKind::HolderKey,
        effect: effect_e,
    };
    let deny_call = CallId::of(&[b"b-denies-e"]);
    let settled_e: Option<Settlement> = done(call_device(
        &mut gate,
        Some(&device_b),
        6010,
        deny_call,
        ANSWER,
        &deny_e,
    ));
    let settled_e = settled_e.expect("deny returns settlement");
    assert_eq!(settled_e.reply, Reply::Deny);
    assert_eq!(settled_e.by, vec![owner_id]);
    assert!(gate.folded.people.key_record(&device_e.key()).is_none());
    assert!(enrol_acts_for(&gate, device_e.key()).is_empty());

    let snap_e = gate.store.snapshot();
    let (row_e, _) = read_ask(&snap_e, ask_e).unwrap();
    assert_eq!(row_e.state, AskState::Answered);
    assert_eq!(settled_go(&row_e), None);
    assert_eq!(
        read_handover(&snap_e, ask_e).unwrap_err().word,
        core_checkin::words::NO_SUCH_ASK
    );
    assert!(gate.store.markers(&WORK_SETTLED).is_empty());

    // Identical winning Deny retell is idempotent; late ApproveOnce is refused ALREADY_SETTLED.
    let retold_e: Option<Settlement> = done(call_device(
        &mut gate,
        Some(&device_b),
        6011,
        deny_call,
        ANSWER,
        &deny_e,
    ));
    assert_eq!(retold_e, Some(settled_e));
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            6012,
            CallId::of(&[b"a-late-approve-e"]),
            ANSWER,
            &AnswerArgs {
                reply: Reply::ApproveOnce,
                ..deny_e
            },
        )),
        core_checkin::words::ALREADY_SETTLED
    );
    assert!(enrol_acts_for(&gate, device_e.key()).is_empty());

    // Ticks leave zero extra enrolment or held work.
    let report = gate.tick(at(7000), TickBudget::default());
    assert!(
        report.refused.is_empty(),
        "unexpected tick refusals: {report:?}"
    );
    assert_eq!(enrol_acts_for(&gate, device_b.key()).len(), 1);
    assert_eq!(enrol_acts_for(&gate, device_c.key()).len(), 1);
    assert_eq!(enrol_acts_for(&gate, device_d.key()).len(), 1);
    assert!(enrol_acts_for(&gate, device_e.key()).is_empty());
}

#[test]
fn self_hosted_gate_never_substitutes_local_owner_key() {
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1000),
    })
    .unwrap();
    let local_key = gate.keystore.public(&gate.signing_key.unwrap()).unwrap();
    let owner_id = owner(&gate);

    // Enrol an external Owner device (device_1) directly using the local Gate key.
    let device_1 = Device::new();
    let enrol_1 = EnrolKeyArgs {
        person: owner_id,
        key: device_1.key(),
        class: KeyClass::Device,
        possession: Some(device_1.possession(&gate, owner_id, KeyClass::Device)),
    };
    let enrol_call = CallId::of(&[b"enrol-device-1"]);
    let presented = gate.present_signing_key(enrol_call, at(2000)).unwrap();
    let CallAnswer::Held { held, .. } =
        call_presented(&mut gate, presented, 2000, enrol_call, ENROL_KEY, &enrol_1)
    else {
        panic!("direct enrolment should hold for Owner confirm");
    };
    let (held_row, _) = core_gate::call::read_held(&gate.store.snapshot(), &held).unwrap();
    let confirm_call = CallId::of(&[b"confirm-ordinary-enrol-1"]);
    let confirm_presented = gate.present_signing_key(confirm_call, at(2010)).unwrap();
    let settled_ord: Option<Settlement> = done(call_presented(
        &mut gate,
        confirm_presented,
        2010,
        confirm_call,
        ANSWER,
        &AnswerArgs {
            ask: held_row.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: held_row.effect,
        },
    ));
    assert_eq!(settled_ord.unwrap().reply, Reply::ApproveOnce);
    let report = gate.tick(at(2020), TickBudget::default());
    assert!(
        report.refused.is_empty(),
        "ordinary confirm resume failed: {report:?}"
    );
    assert_eq!(
        gate.folded.people.person_of_key(&device_1.key()),
        Some(owner_id)
    );

    // Local Gate key (filing device!) files a hand-over for device_2.
    let device_2 = Device::new();
    let file_call = CallId::of(&[b"local-files-handover"]);
    let file_presented = gate.present_signing_key(file_call, at(3000)).unwrap();
    let target_2 = device_2.target(&gate, KeyClass::Device);
    let ask: AskId = done(call_presented(
        &mut gate,
        file_presented,
        3000,
        file_call,
        HANDOVER,
        &target_2,
    ));
    let effect = read_handover(&gate.store.snapshot(), ask).unwrap().0.effect;
    let approve = AnswerArgs {
        ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect,
    };

    // Local Gate key's own approval is refused because it filed the hand-over.
    let self_call = CallId::of(&[b"local-self-approve"]);
    let self_presented = gate.present_signing_key(self_call, at(3010)).unwrap();
    assert_eq!(
        refused_word(call_presented(
            &mut gate,
            self_presented,
            3010,
            self_call,
            ANSWER,
            &approve,
        )),
        core_checkin::words::OWN_ASK
    );

    // External device_1 answers: MUST ask device_1 to sign, NEVER substituting local_key!
    let answer_call = CallId::of(&[b"device-1-answers"]);
    let first = call_device(
        &mut gate,
        Some(&device_1),
        3020,
        answer_call,
        ANSWER,
        &approve,
    );
    assert!(
        asks_to_sign(&first),
        "external device must use its own signing round, not local_key: {first:?}"
    );
    let frames = gate.acts_to_sign(
        answer_call,
        &device_1.present(&gate, answer_call, 3020),
        at(3020),
    );
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].signer, device_1.key());
    assert_ne!(frames[0].signer, local_key);
    gate.hand_signed_acts(answer_call, vec![device_1.sign_frame(frames[0].clone())]);
    let settled: Option<Settlement> = done(call_device(
        &mut gate,
        Some(&device_1),
        3021,
        answer_call,
        ANSWER,
        &approve,
    ));
    assert_eq!(settled.unwrap().reply, Reply::ApproveOnce);

    let acts = enrol_acts_for(&gate, device_2.key());
    assert_eq!(acts.len(), 1);
    assert_eq!(acts[0].body.signer, device_1.key());
    assert_ne!(acts[0].body.signer, local_key);
}

#[test]
fn tampered_stored_handover_request_is_refused_without_enrolling() {
    let (mut gate, device_a, _) = hosted();
    let device_new = Device::new();
    let attacker = Device::new();
    let target_new = device_new.target(&gate, KeyClass::Device);
    let ask: AskId = done(call_device(
        &mut gate,
        None,
        3000,
        CallId::of(&[b"file-tamper"]),
        HANDOVER,
        &target_new,
    ));
    let (original, _) = read_handover(&gate.store.snapshot(), ask).unwrap();
    let approve = AnswerArgs {
        ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect: original.effect,
    };

    let rewrite = |gate: &mut Gate, tag: &[u8], modified: &Handover, ms: u64| {
        let plan = plan_of(
            CallId::of(&[b"rewrite", tag]),
            HANDOVER,
            Holder::person(owner(gate)),
            Origin::Host,
            ReceiptEnd::Applied,
            Batch::new().put(Draft::of(
                handover_key(ask),
                KIND_HANDOVER,
                vault_place(),
                modified,
            )),
        );
        commit::commit_at(gate, plan, at(ms)).unwrap();
    };

    // (a) Rewrite frame to enrol a different key.
    let mut bad_frame = original.clone();
    bad_frame.frame = frame(&EnrolKeyArgs {
        person: owner(&gate),
        key: attacker.key(),
        class: KeyClass::Device,
        possession: Some(attacker.possession(&gate, owner(&gate), KeyClass::Device)),
    });
    rewrite(&mut gate, b"frame", &bad_frame, 3010);
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            3011,
            CallId::of(&[b"ans-bad-frame"]),
            ANSWER,
            &approve,
        )),
        core_checkin::words::OTHER_EFFECT
    );
    assert!(gate.folded.people.key_record(&attacker.key()).is_none());

    // (b) Rewrite target verb away from people.enrol_key.
    let mut bad_verb = original.clone();
    bad_verb.verb = REMOVE_KEY;
    rewrite(&mut gate, b"verb", &bad_verb, 3020);
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            3021,
            CallId::of(&[b"ans-bad-verb"]),
            ANSWER,
            &approve,
        )),
        core_checkin::words::OTHER_EFFECT
    );

    // (c) Rewrite original CallId.
    let mut bad_call = original.clone();
    bad_call.call = CallId::of(&[b"forged-call"]).0;
    rewrite(&mut gate, b"call", &bad_call, 3030);
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            3031,
            CallId::of(&[b"ans-bad-call"]),
            ANSWER,
            &approve,
        )),
        core_checkin::words::OTHER_EFFECT
    );
    assert!(gate.folded.people.key_record(&device_new.key()).is_none());
    assert!(enrol_acts_for(&gate, attacker.key()).is_empty());
    assert!(enrol_acts_for(&gate, device_new.key()).is_empty());
}

#[test]
fn handover_refuses_passkey_and_withdrawn_ask() {
    let (mut gate, device_a, _) = hosted();

    // Enrol a Passkey (limited key, Strength::LimitedKey) via device_a's handover.
    let passkey = Device::new();
    let target_pk = passkey.target(&gate, KeyClass::Passkey);
    let ask_pk: AskId = done(call_device(
        &mut gate,
        None,
        3000,
        CallId::of(&[b"file-passkey"]),
        HANDOVER,
        &target_pk,
    ));
    let effect_pk = read_handover(&gate.store.snapshot(), ask_pk)
        .unwrap()
        .0
        .effect;
    confirm_device_rounds(
        &mut gate,
        &device_a,
        CallId::of(&[b"confirm-passkey"]),
        &AnswerArgs {
            ask: ask_pk,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: effect_pk,
        },
        3010,
    )
    .expect("passkey enrolled");

    // Passkey cannot confirm another device's handover.
    let device_new = Device::new();
    let target_new = device_new.target(&gate, KeyClass::Device);
    let ask_new: AskId = done(call_device(
        &mut gate,
        None,
        4000,
        CallId::of(&[b"file-new"]),
        HANDOVER,
        &target_new,
    ));
    let effect_new = read_handover(&gate.store.snapshot(), ask_new)
        .unwrap()
        .0
        .effect;
    let approve_new = AnswerArgs {
        ask: ask_new,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect: effect_new,
    };
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&passkey),
            4010,
            CallId::of(&[b"passkey-tries"]),
            ANSWER,
            &approve_new,
        )),
        core_checkin::words::PROOF_NOT_ACCEPTED
    );
    assert!(gate.folded.people.key_record(&device_new.key()).is_none());

    // Withdrawing the ask closes it and blocks any later approval.
    let () = done(call_device(
        &mut gate,
        Some(&device_a),
        4020,
        CallId::of(&[b"withdraw-new"]),
        WITHDRAW,
        &WithdrawArgs {
            ask: ask_new,
            why: WithdrawReason::RunCancelled,
        },
    ));
    assert_eq!(
        refused_word(call_device(
            &mut gate,
            Some(&device_a),
            4030,
            CallId::of(&[b"approve-after-withdraw"]),
            ANSWER,
            &approve_new,
        )),
        core_checkin::words::CLOSED
    );
    assert!(gate.folded.people.key_record(&device_new.key()).is_none());
}

#[test]
fn pinned_handover_under_raised_line_signs_pin_offer_and_enrolment() {
    let (mut gate, device_a, _) = hosted_with(StoreAt::InMemory, Keystore::in_memory(), true);
    let device_new = Device::new();
    let mut args = device_new.target(&gate, KeyClass::Device);
    let pins = core_vault::signer_pinned(
        &device_new.keys,
        &device_new.handle,
        gate.folded.vault.vault().unwrap(),
    )
    .unwrap();
    args.pinned = Some(pins);

    let ask: AskId = done(call_device(
        &mut gate,
        None,
        3000,
        CallId::of(&[b"file-pinned"]),
        HANDOVER,
        &args,
    ));
    let effect = read_handover(&gate.store.snapshot(), ask).unwrap().0.effect;
    let approve = AnswerArgs {
        ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect,
    };
    let settled = confirm_device_rounds(
        &mut gate,
        &device_a,
        CallId::of(&[b"confirm-pinned"]),
        &approve,
        3010,
    )
    .expect("settled");
    assert_eq!(settled.reply, Reply::ApproveOnce);
    assert!(gate.folded.vault.pins_of(&device_new.key()).is_some());
    let acts = enrol_acts_for(&gate, device_new.key());
    assert_eq!(acts.len(), 1);
    assert_eq!(acts[0].body.signer, device_a.key());
}

#[test]
fn handover_leaves_no_proof_or_work_after_restart_and_ticks() {
    let dir = tempfile::tempdir().unwrap();
    let keys_dir = tempfile::tempdir().unwrap();
    let vault_dir = dir.path().join("vault");
    let (mut gate, device_a, _) = hosted_with(
        StoreAt::Folder(vault_dir.clone()),
        Keystore::open(keys_dir.path()).unwrap(),
        false,
    );
    let device_b = Device::new();
    let target_b = device_b.target(&gate, KeyClass::Device);
    let ask: AskId = done(call_device(
        &mut gate,
        None,
        3000,
        CallId::of(&[b"file-persist"]),
        HANDOVER,
        &target_b,
    ));
    let effect = read_handover(&gate.store.snapshot(), ask).unwrap().0.effect;
    let approve = AnswerArgs {
        ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect,
    };
    let settled = confirm_device_rounds(
        &mut gate,
        &device_a,
        CallId::of(&[b"confirm-persist"]),
        &approve,
        3010,
    )
    .expect("settled");
    assert_eq!(settled.reply, Reply::ApproveOnce);
    let report = gate.tick(at(4000), TickBudget::default());
    assert!(report.refused.is_empty());
    drop(gate);

    // Reopen from disk and tick again: no leftover proof, no extra enrolment, late answer refused.
    let mut reopened = Gate::open(OpenArgs {
        store: StoreAt::Folder(vault_dir),
        keystore: Keystore::open(keys_dir.path()).unwrap(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::HostedFor { account: account() },
        first_person: "Owner".into(),
        times: at(5000),
    })
    .unwrap();
    let report2 = reopened.tick(at(5100), TickBudget::default());
    assert!(report2.refused.is_empty());
    let snap = reopened.store.snapshot();
    let (row, _) = read_ask(&snap, ask).unwrap();
    assert_eq!(row.state, AskState::Spent);
    assert_eq!(settled_go(&row), None);
    assert_eq!(
        read_handover(&snap, ask).unwrap_err().word,
        core_checkin::words::NO_SUCH_ASK
    );
    assert!(reopened.store.markers(&WORK_SETTLED).is_empty());
    assert_eq!(enrol_acts_for(&reopened, device_b.key()).len(), 1);
    assert_eq!(
        refused_word(call_device(
            &mut reopened,
            Some(&device_b),
            5200,
            CallId::of(&[b"late-after-restart"]),
            ANSWER,
            &approve,
        )),
        core_checkin::words::ALREADY_SETTLED
    );
}
