//! End-to-end tests for the opening-specific `checkin.answer` Owner decision
//! (`core_gate_bodies::core_body::opening::decide` and `core_gate_bodies::core_body::reaches`).

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::ask::opening;
use core_checkin::ask::{AskRow, Settlement};
use core_checkin::{
    Act, AskTo, Asker, Decision, Guards, Here, ProofKind, Reply, Undo, WithdrawReason, classes,
    decide_with_guards, effects as guarded, read_ask,
};
use core_decls::grant::{EndChoice, GrantId, GrantKind, Holder, OwnerAccess, Reach};
use core_decls::setting::{SlotValue, Value};
use core_gate::call::HandedValue;
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::commit::commit_at;
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs, OpenSudoArgs};
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{
    ActHeader, CallAnswer, CallId, CallReq, CommitPlan, Gate, Origin, Ports, ReceiptEnd, Times,
};
use core_gate_bodies::core_body::opening::{Direct, SudoUse, answer_meta, decide};
use core_gate_bodies::core_body::{self, part_b};
use core_gate_read::judge::{self, ProvedActor};
use core_gate_read::opening::{
    OpeningBinding, OpeningChoice, OpeningRequest, OpeningSource, OpeningTarget,
};
use core_gate_read::types::{CoreAnswer, CoreFacts, OwnerAccessHandle, ReadState};
use core_grant::access::{is_app_or_agent, last_use_row};
use core_grant::fold::{Give, TakeBack, act_kinds};
use core_grant::judge::{OwnerAccessIn, owner_access, setting_key_power};
use core_pack_api::{ActContext, ActInput};
use core_people::acts::{
    KeyClass, PURPOSE_KEY_POSSESSION, PURPOSE_KIT_SECOND, kit_add_second, kit_message,
    possession_message,
};
use core_people::keys::{enrol_key, set_recovery_root_keys};
use core_people::proof::{PURPOSE_CALLER_PROOF, PURPOSE_KIT_CALLER};
use core_people::start::first_owner_key_hosted_with_kit;
use core_people::{PersonId, PersonKind, Presented, Strength};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Want};
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use core_setting::SettingPlace;
use core_vault::{ActBody, SignedAct, log};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const TEST_P: Purpose = Purpose::new("test.opening_owner_decision");
const VERB_OPENED: Name = Name::new("scope.read_roster");
const KEY_OPENED: Name = Name::new("scope.owner_open.read_roster");

fn tid(label: &str) -> Id {
    Id::of(TEST_P, &[label.as_bytes()])
}

fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}

fn world(label: &str) -> Place {
    Place::whole_world(tid(label))
}

fn frame<T: Serialize>(value: &T) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(value).expect("args encode"),
        ..ActInput::default()
    }
    .encode()
}

fn account_id(label: &str) -> Id {
    Id::of(Purpose::new("test.opening.account"), &[label.as_bytes()])
}

struct Device {
    id: PersonId,
    keys: Keystore,
    handle: KeyHandle,
}

impl Device {
    fn generate(person: PersonId) -> Self {
        let mut keys = Keystore::in_memory();
        let handle = keys.generate();
        Self {
            id: person,
            keys,
            handle,
        }
    }

    fn key(&self) -> PublicKey {
        self.keys.public(&self.handle).expect("public key")
    }

    fn possession(&self, gate: &Gate, who: PersonId, class: KeyClass) -> Signature {
        let msg = possession_message(gate.folded.vault.vault(), who, self.key(), class);
        self.keys
            .sign(&self.handle, PURPOSE_KEY_POSSESSION, &msg)
            .expect("possession signs")
    }

    fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let ch = gate.challenge_for(call, t);
        let sig = self
            .keys
            .sign(&self.handle, PURPOSE_CALLER_PROOF, &ch.message())
            .expect("challenge signs");
        Presented::Key {
            key: self.key(),
            signature: sig,
        }
    }
}

struct Kit {
    root: Device,
    anchor: Device,
}

impl Kit {
    fn generate(person: PersonId) -> Self {
        Self {
            root: Device::generate(person),
            anchor: Device::generate(person),
        }
    }

    fn present_kit(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let ch = gate.challenge_for(call, t);
        let msg = ch.message();
        let signature = self
            .root
            .keys
            .sign(&self.root.handle, PURPOSE_CALLER_PROOF, &msg)
            .expect("root signs");
        let second = self
            .anchor
            .keys
            .sign(&self.anchor.handle, PURPOSE_KIT_CALLER, &msg)
            .expect("anchor signs");
        Presented::Kit {
            key: self.root.key(),
            signature,
            second,
        }
    }
}

struct Harness {
    gate: Gate,
    owner: PersonId,
    hosted_account: Option<Id>,
    clock: u64,
}

impl Harness {
    fn open(start: Start, first_person: &str) -> Self {
        let hosted_account = match &start {
            Start::HostedFor { account } => Some(*account),
            _ => None,
        };
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start,
            first_person: first_person.into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner = gate.first_person().expect("first person");
        Self {
            gate,
            owner,
            hosted_account,
            clock: 2_000,
        }
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn tick(&mut self) {
        let t = self.next_time();
        let report = self.gate.tick(t, TickBudget::default());
        assert!(
            report.refused.is_empty(),
            "tick refused: {:?}",
            report.refused
        );
    }

    fn owner_call(&mut self, verb: Name, args: &impl Serialize, place: Place) -> CallAnswer {
        let t = self.next_time();
        let call = CallId::of(&[verb.as_str().as_bytes(), &t.recording.0.to_le_bytes()]);
        let presented = match self.hosted_account {
            Some(acct) => {
                let ch = self.gate.challenge_for(call, t);
                self.gate
                    .vouch_for_sign_in(&ch, self.owner, acct)
                    .expect("host sign-in vouch")
            }
            None => self
                .gate
                .present_signing_key(call, t)
                .unwrap_or(Presented::OneMachine),
        };
        self.gate.call(
            CallReq {
                call,
                verb,
                input: frame(args),
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn owner_done(&mut self, verb: Name, args: &impl Serialize, place: Place) -> Vec<u8> {
        match self.owner_call(verb, args, place) {
            CallAnswer::Done { output, .. } => output,
            CallAnswer::Held { held, .. } => {
                let asks = core_checkin::open_asks(&self.gate.store.snapshot(), self.owner);
                let ask = asks
                    .into_iter()
                    .find(|a| a.held_act == held.0)
                    .expect("expected open ask matching held act");
                let ans = AnswerArgs {
                    ask: ask.id,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::ConfirmByHand,
                    effect: ask.effect,
                };
                match self.owner_call(ANSWER, &ans, place) {
                    CallAnswer::Done { .. } => {}
                    other => panic!("confirm held ask failed: {other:?}"),
                }
                self.tick();
                Vec::new()
            }
            other => panic!("unexpected call answer: {other:?}"),
        }
    }

    fn invite(&mut self, label: &str, kind: PersonKind) -> Device {
        let out = self.owner_done(
            Name::new("people.invite"),
            &InviteArgs {
                kind,
                label: label.into(),
                lasts: 86_400_000,
                by_link: true,
                asks_account: false,
            },
            vault_place(),
        );
        let handed: HandedValue = postcard::from_bytes(&out).expect("handed");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("secret");
        let dev = Device::generate(invited.person);
        let t = self.next_time();
        let ans = accept_on_own_proof(
            &mut self.gate,
            &dev.keys,
            &dev.handle,
            invited.invitation,
            secret,
            &format!("accept-{label}"),
            vault_place(),
            t,
        )
        .expect("accepts");
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        dev
    }

    fn make_owner(&mut self, person: PersonId) -> GrantId {
        let _ = self.owner_done(
            Name::new("grant.make_owner"),
            &Holder::person(person),
            vault_place(),
        );
        self.gate
            .folded
            .grant
            .standing_of(&Holder::person(person))
            .into_iter()
            .find(|g| core_grant::judge::is_owner_grant(g))
            .expect("owner grant")
            .id
    }

    fn enrol_owner_device(&mut self, existing: &Device) -> Device {
        let person = existing.id;
        let kit = Kit::generate(person);
        let dev = Device::generate(person);
        let t = self.next_time();
        let root_draft = set_recovery_root_keys(
            &self.gate.folded.people,
            person,
            kit.root.key(),
            Some(kit.anchor.key()),
            Some(
                kit.root
                    .possession(&self.gate, person, KeyClass::RecoveryRoot),
            ),
        )
        .expect("recovery root draft");
        let view = self.gate.store.snapshot();
        let mut parents = log::heads(&view);
        parents.sort();
        let seq_existing = log::signer_seq(&view, &existing.key()).map_or(1, |s| s.last + 1);
        let root_act = SignedAct::sign(
            ActBody {
                vault: self.gate.folded.vault.vault(),
                kind: root_draft.kind,
                payload: root_draft.payload,
                signer: existing.key(),
                seq: seq_existing,
                parents,
                at: t.authority,
                actor: None,
            },
            &existing.keys,
            &existing.handle,
        )
        .expect("sign recovery root");
        let enrol_draft = enrol_key(
            &self.gate.folded.people,
            person,
            dev.key(),
            KeyClass::Device,
            Some(dev.possession(&self.gate, person, KeyClass::Device)),
        )
        .expect("enrol draft");
        let mut enrol_body = ActBody {
            vault: self.gate.folded.vault.vault(),
            kind: enrol_draft.kind,
            payload: enrol_draft.payload,
            signer: kit.root.key(),
            seq: 1,
            parents: vec![root_act.id()],
            at: t.authority,
            actor: None,
        };
        let second = kit
            .anchor
            .keys
            .sign(
                &kit.anchor.handle,
                PURPOSE_KIT_SECOND,
                &kit_message(&enrol_body, &enrol_body.payload),
            )
            .expect("kit second signs");
        kit_add_second(&mut enrol_body, &second);
        let enrol_act = SignedAct::sign(enrol_body, &kit.root.keys, &kit.root.handle)
            .expect("kit root signs enrol");
        commit_at(
            &mut self.gate,
            CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"enrol-owner-device", person.0.as_bytes()]),
                    verb: Name::new("people.enrol_key"),
                    actor: Holder::person(person),
                    for_whom: Holder::person(person),
                    origin: Origin::Host,
                    place: vault_place(),
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: Batch::new(),
                arrived: Vec::new(),
                acts: vec![root_act, enrol_act],
                clear: Vec::new(),
                keep_answer: None,
            },
            t,
        )
        .expect("enrol owner device commits");
        assert!(
            self.gate
                .folded
                .people
                .key_record(&dev.key())
                .is_some_and(|r| r.owner_grade && !r.limited),
            "enrolled owner device must be owner-grade"
        );
        dev
    }

    fn set_vault_setting(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        let _ = self.owner_done(Name::new("setting.set"), &slot, vault_place());
    }

    fn commit_batch(
        &mut self,
        label: &str,
        actor: PersonId,
        batch: Batch,
        t: Times,
    ) -> Result<(), core_base::register::Refusal> {
        let plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[label.as_bytes(), &t.recording.0.to_le_bytes()]),
                verb: ANSWER,
                actor: Holder::person(actor),
                for_whom: Holder::person(actor),
                origin: Origin::Host,
                place: vault_place(),
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit_at(&mut self.gate, plan, t).map(|_| ())
    }

    fn file_opening_ask(
        &mut self,
        label: &str,
        requester: PersonId,
        requester_kind: PersonKind,
        lineage: BTreeSet<Id>,
        fork: Option<Id>,
        place: Place,
        reach: Reach,
        owners: &[PersonId],
        program: bool,
    ) -> AskRow {
        let t = self.next_time();
        let act = Act {
            held_act: tid(&format!("held-{label}")),
            effect: tid(&format!("effect-{label}")),
            class: classes::REVERSIBLE_WORK,
            reaches: BTreeSet::new(),
            undo: Undo::Undoable,
            reach,
            place,
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        };
        let asker = Asker {
            person: requester,
            kind: requester_kind,
            lineage,
            run: Some(tid(&format!("run-{label}"))),
            fork,
            pack: None,
            slot: None,
            longer_wait_ms: None,
            cutoff: None,
        };
        let here = Here {
            machine: self.gate.machine,
            copy: self.gate.copy.storage,
            now: t.recording,
        };
        let (row, batch) = opening::open(
            &self.gate.store.snapshot(),
            &act,
            &asker,
            owners,
            program,
            &here,
        )
        .expect("opening ask files");
        self.commit_batch(&format!("open-{label}"), requester, batch, t)
            .expect("opening ask commits");
        row
    }
}

fn binding_for(
    read: &ReadState,
    ask: &AskRow,
    owner: PersonId,
    owner_kind: PersonKind,
    key: Name,
    attached: bool,
) -> OpeningBinding {
    let source = match ask.to {
        AskTo::OwnProof(_) => OpeningSource::Program {
            outer: CallId(tid("outer-program")),
        },
        _ => OpeningSource::Direct,
    };
    let target = attached.then(|| OpeningTarget {
        verb: VERB_OPENED,
        frame: frame(&()),
    });
    OpeningBinding {
        vault: read.folded.vault.vault(),
        machine: read.machine,
        ask: ask.id,
        owner,
        owner_kind,
        requester: ask.asker,
        fork: ask.fork,
        place: ask.act.place,
        reach: ask.act.reach,
        source,
        proposal: CallId(tid("proposal-call")),
        request: OpeningRequest {
            key,
            requester_reason: "need opening for this work".into(),
            target,
        },
        effect: Some(ask.act.effect),
        named: Vec::new(),
    }
}

fn prove_for(
    gate: &Gate,
    read: &ReadState,
    call: CallId,
    place: Place,
    presented: Presented,
    origin: &Origin,
    t: Times,
) -> ProvedActor {
    let req = CallReq {
        call,
        verb: ANSWER,
        input: frame(&()),
        presented,
        for_whom: None,
        place,
    };
    let challenge = gate.challenge_for(call, t);
    judge::prove_actor(read, &req, origin, &challenge).expect("actor proves")
}

fn call_ctx(owner: PersonId, place: Place, t: Times, act: Id) -> ActContext {
    let holder = Holder::person(owner);
    ActContext {
        actor: holder,
        for_whom: holder,
        place,
        at: t.authority,
        act,
        settings: BTreeMap::new(),
        scope: core_rows::scope::ScopeValue::nothing(owner.0, t.authority),
    }
}

fn make_facts<'a>(
    read: &'a ReadState,
    signer: Option<PublicKey>,
    owner_access_of: &'a dyn OwnerAccessHandle,
) -> CoreFacts<'a> {
    CoreFacts {
        folded: &read.folded,
        tables: &read.tables,
        machine: read.machine,
        copy: read.copy,
        times: read.times,
        signer,
        large_bytes_of: &|_| Vec::new(),
        called_by: None,
        parent_fields: &[],
        children_in_vault: &|_, _| Vec::new(),
        owner_access_of,
    }
}

fn table_prefixes(batch: &Batch) -> BTreeSet<String> {
    batch
        .wants
        .iter()
        .filter_map(|want| match want {
            Want::Put(d) => Some(d.key.table.as_str().split('.').next().unwrap().to_string()),
            Want::Delete(k) => Some(k.table.as_str().split('.').next().unwrap().to_string()),
            Want::Owe { .. } => None,
        })
        .collect()
}

fn assert_no_side_effect(res: Result<(CoreAnswer, Option<SudoUse>), core_base::register::Refusal>) {
    if let Ok((ans, sudo)) = res {
        assert!(ans.acts.is_empty(), "expected no acts: {:?}", ans.acts);
        assert!(
            ans.batch.wants.is_empty(),
            "expected no batch wants: {:?}",
            ans.batch.wants
        );
        assert!(sudo.is_none(), "expected no sudo use: {:?}", sudo);
    }
}

fn grant_give_body() -> core_gate_read::types::CoreVerb {
    core_body::all()
        .into_iter()
        .find(|v| v.decl.name == part_b::grant::GIVE)
        .expect("grant.give body")
}

fn sign_and_commit_give(
    gate: &mut Gate,
    keys: &Keystore,
    handle: KeyHandle,
    answer: &CoreAnswer,
    actor: PersonId,
    label: &str,
    t: Times,
) {
    let signer = keys.public(&handle).expect("signer key");
    let view = gate.store.snapshot();
    let seq = log::signer_seq(&view, &signer).map_or(1, |s| s.last + 1);
    let mut parents = log::heads(&view);
    parents.sort();
    let acts = answer
        .acts
        .iter()
        .enumerate()
        .map(|(i, draft)| {
            let body = ActBody {
                vault: gate.folded.vault.vault(),
                kind: draft.kind.clone(),
                payload: draft.payload.clone(),
                signer,
                seq: seq + i as u64,
                parents: parents.clone(),
                at: t.authority,
                actor: None,
            };
            SignedAct::sign(body, keys, &handle).expect("act signs")
        })
        .collect();
    let plan = CommitPlan {
        header: ActHeader {
            call: CallId::of(&[label.as_bytes(), &t.recording.0.to_le_bytes()]),
            verb: ANSWER,
            actor: Holder::person(actor),
            for_whom: Holder::person(actor),
            origin: Origin::Host,
            place: vault_place(),
            under: Vec::new(),
            proved: None,
        },
        end: ReceiptEnd::Applied,
        word: None,
        batch: answer.batch.clone(),
        arrived: Vec::new(),
        acts,
        clear: Vec::new(),
        keep_answer: None,
    };
    commit_at(gate, plan, t).expect("settlement + give commits");
}

fn test_self_hosted_human_owner_full_lifecycle() {
    let mut h = Harness::open(Start::OwnersKey, "Ann");
    let requester = h.invite("Requester", PersonKind::Agent);
    let bystander = h.invite("Bystander", PersonKind::Human);
    let owner_key = h
        .gate
        .keystore
        .public(&h.gate.signing_key.expect("owner key"))
        .expect("owner pub");

    // 1. Deny with H and K records exact denial instant, no grants/settings/acts.
    for (label, proof) in [
        ("deny-h", ProofKind::ConfirmByHand),
        ("deny-k", ProofKind::HolderKey),
    ] {
        let ask = h.file_opening_ask(
            label,
            requester.id,
            PersonKind::Agent,
            BTreeSet::new(),
            None,
            world("home"),
            Reach::At(world("home")),
            &[h.owner],
            false,
        );
        let t = h.next_time();
        let read = h.gate.read_state(t);
        let binding = binding_for(&read, &ask, h.owner, PersonKind::Human, KEY_OPENED, true);
        let call = CallId::of(&[binding.call_name(OpeningChoice::Deny, proof).as_bytes()]);
        let presented = h.gate.present_signing_key(call, t).expect("owner key");
        let actor = prove_for(
            &h.gate,
            &read,
            call,
            ask.act.place,
            presented,
            &Origin::Host,
            t,
        );
        let cx = call_ctx(h.owner, ask.act.place, t, tid(label));
        let direct_oa = || OwnerAccess::Direct;
        let facts = make_facts(&read, Some(owner_key), &direct_oa);
        let args = AnswerArgs {
            ask: ask.id,
            reply: Reply::Deny,
            proof,
            effect: ask.act.effect,
        };
        let direct = Direct {
            call,
            origin: &Origin::Host,
            actor: &actor,
            binding: &binding,
            local_write: true,
        };
        let (ans, sudo) =
            decide(&read, &cx, &read.snapshot, &facts, &args, &direct).expect("deny succeeds");
        assert!(sudo.is_none());
        assert!(ans.acts.is_empty());
        let tables = table_prefixes(&ans.batch);
        assert!(tables.contains("checkin"));
        assert!(!tables.contains("grant"));
        assert!(!tables.contains("setting"));
        let decoded: Option<Settlement> = postcard::from_bytes(&ans.output).expect("settlement");
        assert_eq!(
            decoded.as_ref().map(|s| (s.reply, s.at)),
            Some((Reply::Deny, t.authority))
        );
        h.commit_batch(label, h.owner, ans.batch, t)
            .expect("deny commits");
        let (stored, _) = read_ask(&h.gate.store.snapshot(), ask.id).expect("ask stored");
        let settlement = stored.settlement.expect("settled");
        assert_eq!(settlement.reply, Reply::Deny);
        assert_eq!(settlement.by, vec![h.owner]);
        assert_eq!(settlement.at, t.authority);
    }

    // 2. ApproveOnce: allowed ONLY on attached single-machine local write; refused on key-only & multi-machine.
    let ask_once = h.file_opening_ask(
        "once-local",
        requester.id,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        world("home"),
        Reach::At(world("home")),
        &[h.owner],
        false,
    );
    let t = h.next_time();
    let read = h.gate.read_state(t);
    let direct_oa = || OwnerAccess::Direct;
    let facts = make_facts(&read, Some(owner_key), &direct_oa);

    // Key-only ask must refuse ApproveOnce even if local_write is true.
    let key_only_binding = binding_for(
        &read,
        &ask_once,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        false,
    );
    let ko_call = CallId::of(&[key_only_binding
        .call_name(OpeningChoice::ApproveOnce, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let ko_actor = prove_for(
        &h.gate,
        &read,
        ko_call,
        ask_once.act.place,
        h.gate.present_signing_key(ko_call, t).unwrap(),
        &Origin::Host,
        t,
    );
    assert!(
        decide(
            &read,
            &call_ctx(h.owner, ask_once.act.place, t, tid("ko-once")),
            &read.snapshot,
            &facts,
            &AnswerArgs {
                ask: ask_once.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
                effect: ask_once.act.effect,
            },
            &Direct {
                call: ko_call,
                origin: &Origin::Host,
                actor: &ko_actor,
                binding: &key_only_binding,
                local_write: true,
            },
        )
        .is_err(),
        "key-only ask must refuse ApproveOnce"
    );

    // Attached multi-machine write (local_write == false) must refuse ApproveOnce.
    let attached_binding = binding_for(
        &read,
        &ask_once,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let once_call = CallId::of(&[attached_binding
        .call_name(OpeningChoice::ApproveOnce, ProofKind::HolderKey)
        .as_bytes()]);
    let once_actor = prove_for(
        &h.gate,
        &read,
        once_call,
        ask_once.act.place,
        h.gate.present_signing_key(once_call, t).unwrap(),
        &Origin::Host,
        t,
    );
    let once_args = AnswerArgs {
        ask: ask_once.id,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect: ask_once.act.effect,
    };
    assert!(
        decide(
            &read,
            &call_ctx(h.owner, ask_once.act.place, t, tid("multi-once")),
            &read.snapshot,
            &facts,
            &once_args,
            &Direct {
                call: once_call,
                origin: &Origin::Host,
                actor: &once_actor,
                binding: &attached_binding,
                local_write: false,
            },
        )
        .is_err(),
        "multi-machine target must refuse ApproveOnce"
    );

    // StopAsking refused on opening ask.
    assert!(
        decide(
            &read,
            &call_ctx(h.owner, ask_once.act.place, t, tid("stop-asking")),
            &read.snapshot,
            &facts,
            &AnswerArgs {
                ask: ask_once.id,
                reply: Reply::StopAsking,
                proof: ProofKind::ConfirmByHand,
                effect: ask_once.act.effect,
            },
            &Direct {
                call: once_call,
                origin: &Origin::Host,
                actor: &once_actor,
                binding: &attached_binding,
                local_write: true,
            },
        )
        .is_err(),
        "StopAsking must be refused on opening ask"
    );

    // Attached local write succeeds with no signed endorsement and no Grant/Setting rows.
    let (once_ans, once_sudo) = decide(
        &read,
        &call_ctx(h.owner, ask_once.act.place, t, tid("local-once-ok")),
        &read.snapshot,
        &facts,
        &once_args,
        &Direct {
            call: once_call,
            origin: &Origin::Host,
            actor: &once_actor,
            binding: &attached_binding,
            local_write: true,
        },
    )
    .expect("ApproveOnce succeeds on local attached write");
    assert!(once_sudo.is_none());
    assert!(
        once_ans.acts.is_empty(),
        "no checkin.act.open_once endorsement"
    );
    let once_tables = table_prefixes(&once_ans.batch);
    assert!(once_tables.contains("checkin"));
    assert!(!once_tables.contains("grant"));
    assert!(!once_tables.contains("setting"));
    h.commit_batch("once-ok", h.owner, once_ans.batch, t)
        .expect("once commits");
    let (stored_once, _) = read_ask(&h.gate.store.snapshot(), ask_once.id).unwrap();
    assert_eq!(stored_once.settlement.unwrap().reply, Reply::ApproveOnce);

    // 3. ApproveAlways: reach normalization (At(log_place) -> Vault), matches grant.give exactly,
    //    honors person_access_ends_after_ms, never sets Setting K true, opens Named ONLY for requester.
    h.set_vault_setting(
        core_decls::grant::keys::PERSON_ACCESS_ENDS_AFTER_MS,
        Value::Int(60_000),
    );
    let ask_always = h.file_opening_ask(
        "always-vault",
        requester.id,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        vault_place(),
        Reach::At(vault_place()),
        &[h.owner],
        false,
    );
    let t = h.next_time();
    let read = h.gate.read_state(t);
    let binding = binding_for(
        &read,
        &ask_always,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        false,
    );
    let call = CallId::of(&[binding
        .call_name(OpeningChoice::ApproveAlways, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let actor = prove_for(
        &h.gate,
        &read,
        call,
        ask_always.act.place,
        h.gate.present_signing_key(call, t).unwrap(),
        &Origin::Host,
        t,
    );
    let cx = call_ctx(h.owner, ask_always.act.place, t, tid("always-act"));
    let direct_oa = || OwnerAccess::Direct;
    let facts = make_facts(&read, Some(owner_key), &direct_oa);
    let args = AnswerArgs {
        ask: ask_always.id,
        reply: Reply::ApproveAlways,
        proof: ProofKind::ConfirmByHand,
        effect: ask_always.act.effect,
    };
    let direct = Direct {
        call,
        origin: &Origin::Host,
        actor: &actor,
        binding: &binding,
        local_write: false,
    };
    let (always_ans, always_sudo) = decide(&read, &cx, &read.snapshot, &facts, &args, &direct)
        .expect("ApproveAlways succeeds on key-only ask");
    assert!(always_sudo.is_none());
    let always_tables = table_prefixes(&always_ans.batch);
    assert!(always_tables.contains("checkin"));
    assert!(!always_tables.contains("grant"));
    assert!(!always_tables.contains("setting"));
    assert_eq!(always_ans.acts.len(), 1);
    assert_eq!(always_ans.acts[0].kind, act_kinds::GIVE);

    // Compare byte-for-byte with grant.give from core_body::all().
    let expected_give = Give::new(
        Holder::person(requester.id),
        None,
        BTreeSet::from([setting_key_power(&KEY_OPENED).unwrap()]),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let give_ref = (grant_give_body().run)(&cx, &read.snapshot, &frame(&expected_give), &facts)
        .expect("grant.give drafts");
    assert_eq!(always_ans.acts, give_ref.acts);
    let decoded_give: Give = postcard::from_bytes(&always_ans.acts[0].payload).unwrap();
    assert_eq!(decoded_give.holder, Holder::person(requester.id));
    assert_eq!(decoded_give.role, None);
    assert_eq!(
        decoded_give.powers,
        BTreeSet::from([setting_key_power(&KEY_OPENED).unwrap()])
    );
    assert_eq!(decoded_give.reach, Reach::Vault);
    assert_eq!(
        decoded_give.kind,
        GrantKind::OrdinaryEnding {
            end: EndChoice::At(Moment(t.authority.0 + 60_000))
        }
    );
    assert!(decoded_give.line_maxima.is_empty());
    assert!(decoded_give.widens.is_none());

    // Sign and commit the drafted Give act onto the real Gate; verify OwnerAccess::Named ONLY for requester
    // and Setting K stays false!
    let signing_handle = h.gate.signing_key.expect("owner handle");
    let view = h.gate.store.snapshot();
    let seq = log::signer_seq(&view, &owner_key).map_or(1, |s| s.last + 1);
    let mut parents = log::heads(&view);
    parents.sort();
    let signed_give = SignedAct::sign(
        ActBody {
            vault: h.gate.folded.vault.vault(),
            kind: always_ans.acts[0].kind.clone(),
            payload: always_ans.acts[0].payload.clone(),
            signer: owner_key,
            seq,
            parents,
            at: t.authority,
            actor: None,
        },
        &h.gate.keystore,
        &signing_handle,
    )
    .expect("owner signs give");
    let plan = CommitPlan {
        header: ActHeader {
            call: CallId::of(&[b"commit-always"]),
            verb: ANSWER,
            actor: Holder::person(h.owner),
            for_whom: Holder::person(h.owner),
            origin: Origin::Host,
            place: vault_place(),
            under: Vec::new(),
            proved: None,
        },
        end: ReceiptEnd::Applied,
        word: None,
        batch: always_ans.batch.clone(),
        arrived: Vec::new(),
        acts: vec![signed_give],
        clear: Vec::new(),
        keep_answer: None,
    };
    commit_at(&mut h.gate, plan, t).expect("always commits");

    // Verify Setting K is STILL false!
    let setting_val = core_setting::value_in_force(
        &h.gate.store.snapshot(),
        &h.gate.tables.keys,
        &KEY_OPENED,
        &core_setting::ReadAt::vault(),
    )
    .expect("reads setting");
    assert_eq!(
        setting_val.value,
        Value::Bool(false),
        "Always MUST NEVER set Setting K true"
    );

    // Verify OwnerAccess::Named for requester alone, Closed for bystander!
    let check_oa = |who: PersonId| {
        owner_access(
            &OwnerAccessIn {
                caller: Some(who),
                direct_eligible: false,
                verb: &VERB_OPENED,
                at: &Reach::Vault,
                grants: &h.gate.folded.grant,
                people: &h.gate.folded.people,
                chain: &ParentChain::default(),
                authority_now: t.authority,
                recording_now: t.recording,
                pause_after: &Value::Absent,
                setting_open: false,
            },
            |_| None,
        )
    };
    assert!(matches!(
        check_oa(requester.id),
        OwnerAccess::Named { giver, .. } if giver == h.owner
    ));
    assert_eq!(check_oa(bystander.id), OwnerAccess::Closed);

    // Ordinary non-opening ask is rejected by opening::decide and untouched for ordinary answer_proved.
    let ord_t = h.next_time();
    let ord_act = Act {
        held_act: tid("ord-held"),
        effect: tid("ord-eff"),
        class: classes::OUTBOUND_SEND,
        reaches: BTreeSet::new(),
        undo: Undo::OneWayOnceSent,
        reach: Reach::At(world("home")),
        place: world("home"),
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    };
    let ord_plan = core_checkin::AskPlan {
        to: AskTo::Ladder,
        proof: core_checkin::ProofWanted {
            answer: Some([ProofKind::ConfirmByHand, ProofKind::HolderKey].into()),
            quorum: None,
            window_ms: None,
        },
        silence: core_checkin::Silence::Hold,
        mode: core_checkin::Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    let ord_asker = Asker {
        person: requester.id,
        kind: PersonKind::Agent,
        lineage: BTreeSet::new(),
        run: None,
        fork: None,
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    let ord_ladder = core_checkin::Ladder {
        rungs: vec![core_checkin::Rung {
            kind: core_checkin::RungKind::Owners,
            people: vec![h.owner],
            waits_ms: None,
        }],
        skipped: Vec::new(),
    };
    let ord_here = Here {
        machine: h.gate.machine,
        copy: h.gate.copy.storage,
        now: ord_t.recording,
    };
    let (ord_row, ord_batch) = core_checkin::open(
        &h.gate.store.snapshot(),
        &ord_plan,
        &ord_act,
        &ord_asker,
        ord_ladder,
        &ord_here,
    )
    .unwrap();
    h.commit_batch("ord-open", requester.id, ord_batch, ord_t)
        .unwrap();
    let t2 = h.next_time();
    let r2 = h.gate.read_state(t2);
    let ord_binding = binding_for(&r2, &ord_row, h.owner, PersonKind::Human, KEY_OPENED, true);
    let ord_call = CallId::of(&[ord_binding
        .call_name(OpeningChoice::ApproveOnce, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let ord_actor = prove_for(
        &h.gate,
        &r2,
        ord_call,
        ord_row.act.place,
        h.gate.present_signing_key(ord_call, t2).unwrap(),
        &Origin::Host,
        t2,
    );
    let direct_oa2 = || OwnerAccess::Direct;
    let ord_facts = make_facts(&r2, Some(owner_key), &direct_oa2);
    let ord_args = AnswerArgs {
        ask: ord_row.id,
        reply: Reply::ApproveOnce,
        proof: ProofKind::ConfirmByHand,
        effect: ord_row.act.effect,
    };
    assert!(
        decide(
            &r2,
            &call_ctx(h.owner, ord_row.act.place, t2, tid("ord-ans")),
            &r2.snapshot,
            &ord_facts,
            &ord_args,
            &Direct {
                call: ord_call,
                origin: &Origin::Host,
                actor: &ord_actor,
                binding: &ord_binding,
                local_write: true,
            },
        )
        .is_err(),
        "ordinary ask must be rejected by opening::decide"
    );
    let ord_settled = part_b::checkin::answer_proved(
        Strength::Key,
        &call_ctx(h.owner, ord_row.act.place, t2, tid("ord-ans2")),
        &r2.snapshot,
        &frame(&ord_args),
        &ord_facts,
    )
    .expect("ordinary answer_proved stays untouched");
    assert!(!ord_settled.batch.wants.is_empty());
}

fn test_one_machine_store_no_root() {
    let mut h = Harness::open(Start::NoRootYet, "Ann");
    assert!(!h.gate.folded.rooted);
    let requester = h.invite("Scout", PersonKind::Agent).id;

    let ask = h.file_opening_ask(
        "one-machine-always",
        requester,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        world("work"),
        Reach::At(world("work")),
        &[h.owner],
        false,
    );
    let t = h.next_time();
    let read = h.gate.read_state(t);
    let binding = binding_for(&read, &ask, h.owner, PersonKind::Human, KEY_OPENED, true);
    let direct_oa = || OwnerAccess::Direct;
    let facts = make_facts(&read, None, &direct_oa);

    // OneMachine proves no K.
    let k_call = CallId::of(&[binding
        .call_name(OpeningChoice::ApproveAlways, ProofKind::HolderKey)
        .as_bytes()]);
    let k_actor = prove_for(
        &h.gate,
        &read,
        k_call,
        ask.act.place,
        Presented::OneMachine,
        &Origin::Host,
        t,
    );
    assert!(
        decide(
            &read,
            &call_ctx(h.owner, ask.act.place, t, tid("om-k")),
            &read.snapshot,
            &facts,
            &AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveAlways,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            },
            &Direct {
                call: k_call,
                origin: &Origin::Host,
                actor: &k_actor,
                binding: &binding,
                local_write: true,
            },
        )
        .is_err(),
        "OneMachine must refuse HolderKey"
    );

    // OneMachine + H on ApproveAlways puts every Want that grant.give puts, and drafts no acts!
    let h_call = CallId::of(&[binding
        .call_name(OpeningChoice::ApproveAlways, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let h_actor = prove_for(
        &h.gate,
        &read,
        h_call,
        ask.act.place,
        Presented::OneMachine,
        &Origin::Host,
        t,
    );
    let cx = call_ctx(h.owner, ask.act.place, t, tid("om-always"));
    let args = AnswerArgs {
        ask: ask.id,
        reply: Reply::ApproveAlways,
        proof: ProofKind::ConfirmByHand,
        effect: ask.act.effect,
    };
    let (ans, sudo) = decide(
        &read,
        &cx,
        &read.snapshot,
        &facts,
        &args,
        &Direct {
            call: h_call,
            origin: &Origin::Host,
            actor: &h_actor,
            binding: &binding,
            local_write: true,
        },
    )
    .expect("one-machine Always succeeds");
    assert!(sudo.is_none());
    assert!(
        ans.acts.is_empty(),
        "one-machine Always drafts no signed acts"
    );

    let expected_give = Give::new(
        Holder::person(requester),
        None,
        BTreeSet::from([setting_key_power(&KEY_OPENED).unwrap()]),
        Reach::At(world("work")),
        GrantKind::Ordinary,
    );
    let give_ref = (grant_give_body().run)(&cx, &read.snapshot, &frame(&expected_give), &facts)
        .expect("one-machine grant.give");
    assert!(!give_ref.batch.wants.is_empty());
    assert!(is_app_or_agent(
        &Holder::person(requester),
        &read.folded.people
    ));
    for want in &give_ref.batch.wants {
        assert!(
            ans.batch.wants.contains(want),
            "missing grant.give want on one-machine store: {want:?}"
        );
    }
    let tables = table_prefixes(&ans.batch);
    assert!(tables.contains("checkin"));
    assert!(tables.contains("grant"));
    assert!(!tables.contains("setting"));

    h.commit_batch("om-always-commit", h.owner, ans.batch, t)
        .expect("one-machine settlement + grant commits");
    let (stored, _) = read_ask(&h.gate.store.snapshot(), ask.id).unwrap();
    assert_eq!(stored.settlement.unwrap().reply, Reply::ApproveAlways);
    let grant_id = GrantId::of(&[&cx.act.to_stored()]);
    let (grants_after, unreadable) = core_grant::rows::part_from_rows(&h.gate.store.snapshot());
    assert!(unreadable.is_empty());
    let (grant, state) = grants_after
        .grant(&grant_id)
        .expect("one-machine Grant row committed");
    assert_eq!(state, core_grant::GrantState::Standing);
    assert_eq!(grant.holder, Holder::person(requester));
    assert_eq!(grant.giver, core_grant::Giver::Person(h.owner));
    assert_eq!(
        grants_after.opening_since(
            &grant_id,
            &KEY_OPENED,
            &core_scope::ParentChain::alone(world("work")),
            |_| None,
        ),
        Some(t.authority)
    );

    // Uninvited requester id (absent from People, not put out) also matches grant.give.
    let synthetic = PersonId(tid("synthetic-uninvited-requester"));
    let ask_syn = h.file_opening_ask(
        "one-machine-synthetic-always",
        synthetic,
        PersonKind::Human,
        BTreeSet::new(),
        None,
        world("work"),
        Reach::Vault,
        &[h.owner],
        false,
    );
    let t_syn = h.next_time();
    let read_syn = h.gate.read_state(t_syn);
    let bind_syn = binding_for(
        &read_syn,
        &ask_syn,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        false,
    );
    let syn_call = CallId::of(&[bind_syn
        .call_name(OpeningChoice::ApproveAlways, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let syn_actor = prove_for(
        &h.gate,
        &read_syn,
        syn_call,
        ask_syn.act.place,
        Presented::OneMachine,
        &Origin::Host,
        t_syn,
    );
    let syn_cx = call_ctx(h.owner, ask_syn.act.place, t_syn, tid("om-syn-always"));
    let syn_facts = make_facts(&read_syn, None, &direct_oa);
    let (syn_ans, syn_sudo) = decide(
        &read_syn,
        &syn_cx,
        &read_syn.snapshot,
        &syn_facts,
        &AnswerArgs {
            ask: ask_syn.id,
            reply: Reply::ApproveAlways,
            proof: ProofKind::ConfirmByHand,
            effect: ask_syn.act.effect,
        },
        &Direct {
            call: syn_call,
            origin: &Origin::Host,
            actor: &syn_actor,
            binding: &bind_syn,
            local_write: false,
        },
    )
    .expect("one-machine Always succeeds for synthetic requester");
    assert!(syn_sudo.is_none());
    assert!(syn_ans.acts.is_empty());
    let syn_give = Give::new(
        Holder::person(synthetic),
        None,
        BTreeSet::from([setting_key_power(&KEY_OPENED).unwrap()]),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let syn_ref =
        (grant_give_body().run)(&syn_cx, &read_syn.snapshot, &frame(&syn_give), &syn_facts)
            .expect("one-machine grant.give synthetic");
    for want in &syn_ref.batch.wants {
        assert!(syn_ans.batch.wants.contains(want));
    }
}

fn test_hosted_risky_step_up_and_sudo() {
    let acct = account_id("hosted-owner");
    let mut h = Harness::open(Start::HostedFor { account: acct }, "Ann");
    let requester = h.invite("AgentReq", PersonKind::Agent);
    let host_key = h
        .gate
        .keystore
        .public(&h.gate.signing_key.expect("host key"))
        .expect("host pub");

    let ask_a = h.file_opening_ask(
        "hosted-a",
        requester.id,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        world("home"),
        Reach::Vault,
        &[h.owner],
        false,
    );

    // 1. Plain sign-in WITHOUT sudo must fail on ALL replies (including Deny!).
    let t = h.next_time();
    let read = h.gate.read_state(t);
    let binding = binding_for(&read, &ask_a, h.owner, PersonKind::Human, KEY_OPENED, true);
    let direct_oa = || OwnerAccess::Direct;
    let facts = make_facts(&read, Some(host_key), &direct_oa);
    for (reply, choice) in [
        (Reply::Deny, OpeningChoice::Deny),
        (Reply::ApproveOnce, OpeningChoice::ApproveOnce),
        (Reply::ApproveAlways, OpeningChoice::ApproveAlways),
    ] {
        let call = CallId::of(&[binding
            .call_name(choice, ProofKind::ConfirmByHand)
            .as_bytes()]);
        let ch = h.gate.challenge_for(call, t);
        let presented = h.gate.vouch_for_sign_in(&ch, h.owner, acct).unwrap();
        let actor = prove_for(
            &h.gate,
            &read,
            call,
            ask_a.act.place,
            presented,
            &Origin::Host,
            t,
        );
        assert!(
            decide(
                &read,
                &call_ctx(h.owner, ask_a.act.place, t, tid("no-sudo")),
                &read.snapshot,
                &facts,
                &AnswerArgs {
                    ask: ask_a.id,
                    reply,
                    proof: ProofKind::ConfirmByHand,
                    effect: ask_a.act.effect,
                },
                &Direct {
                    call,
                    origin: &Origin::Host,
                    actor: &actor,
                    binding: &binding,
                    local_write: true,
                },
            )
            .is_err(),
            "hosted sign-in without sudo must fail for {reply:?}"
        );
    }

    // 2. Open sudo via real checkin.open_sudo with fresh login attestation!
    let t_sudo = h.next_time();
    let login = h
        .gate
        .attest_fresh_login(h.owner, t_sudo.authority)
        .unwrap();
    let sudo_call = CallId::of(&[b"open-sudo-hosted"]);
    let sudo_ch = h.gate.challenge_for(sudo_call, t_sudo);
    let sudo_pres = h.gate.vouch_for_sign_in(&sudo_ch, h.owner, acct).unwrap();
    let sudo_ans = h.gate.call(
        CallReq {
            call: sudo_call,
            verb: Name::new("checkin.open_sudo"),
            input: frame(&OpenSudoArgs {
                by: ProofKind::FreshLogin,
                login: Some(login),
            }),
            presented: sudo_pres,
            for_whom: None,
            place: vault_place(),
        },
        t_sudo,
    );
    assert!(
        matches!(sudo_ans, CallAnswer::Done { .. }),
        "open_sudo: {sudo_ans:?}"
    );

    // 3. With active sudo, sign-in + K is STILL refused ("sign-in alone proves no K")!
    let t2 = h.next_time();
    let read2 = h.gate.read_state(t2);
    let binding2 = binding_for(&read2, &ask_a, h.owner, PersonKind::Human, KEY_OPENED, true);
    let facts2 = make_facts(&read2, Some(host_key), &direct_oa);
    let k_call = CallId::of(&[binding2
        .call_name(OpeningChoice::ApproveOnce, ProofKind::HolderKey)
        .as_bytes()]);
    let k_ch = h.gate.challenge_for(k_call, t2);
    let k_pres = h.gate.vouch_for_sign_in(&k_ch, h.owner, acct).unwrap();
    let k_actor = prove_for(
        &h.gate,
        &read2,
        k_call,
        ask_a.act.place,
        k_pres,
        &Origin::Host,
        t2,
    );
    assert!(
        decide(
            &read2,
            &call_ctx(h.owner, ask_a.act.place, t2, tid("signin-k")),
            &read2.snapshot,
            &facts2,
            &AnswerArgs {
                ask: ask_a.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask_a.act.effect,
            },
            &Direct {
                call: k_call,
                origin: &Origin::Host,
                actor: &k_actor,
                binding: &binding2,
                local_write: true,
            },
        )
        .is_err(),
        "sign-in must never prove HolderKey even with active sudo"
    );

    // 4. With active sudo, sign-in + H succeeds on ApproveAlways and returns SudoUse!
    let h_call = CallId::of(&[binding2
        .call_name(OpeningChoice::ApproveAlways, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let h_ch = h.gate.challenge_for(h_call, t2);
    let h_pres = h.gate.vouch_for_sign_in(&h_ch, h.owner, acct).unwrap();
    let h_actor = prove_for(
        &h.gate,
        &read2,
        h_call,
        ask_a.act.place,
        h_pres,
        &Origin::Host,
        t2,
    );
    let always_args = AnswerArgs {
        ask: ask_a.id,
        reply: Reply::ApproveAlways,
        proof: ProofKind::ConfirmByHand,
        effect: ask_a.act.effect,
    };
    let (ans_sudo, sudo_use) = decide(
        &read2,
        &call_ctx(h.owner, ask_a.act.place, t2, tid("hosted-sudo-always")),
        &read2.snapshot,
        &facts2,
        &always_args,
        &Direct {
            call: h_call,
            origin: &Origin::Host,
            actor: &h_actor,
            binding: &binding2,
            local_write: true,
        },
    )
    .expect("hosted sign-in + sudo + H succeeds on ApproveAlways");
    let (sudo_person, sudo_row, sudo_idle) = sudo_use.expect("must return SudoUse");
    assert_eq!(sudo_person, h.owner);
    assert_eq!(sudo_row.opened_at, t_sudo.authority);
    assert!(sudo_idle > 0);
    assert_eq!(ans_sudo.acts.len(), 1);
    h.commit_batch("hosted-sudo-settle", h.owner, ans_sudo.batch, t2)
        .expect("commits");

    // 5. Repeated identical answer while sudo is active returns NO side effect AND SudoUse == None!
    let t_rep = h.next_time();
    let read_rep = h.gate.read_state(t_rep);
    let binding_rep = binding_for(
        &read_rep,
        &ask_a,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let facts_rep = make_facts(&read_rep, Some(host_key), &direct_oa);
    let rep_ch = h.gate.challenge_for(h_call, t_rep);
    let rep_pres = h.gate.vouch_for_sign_in(&rep_ch, h.owner, acct).unwrap();
    let rep_actor = prove_for(
        &h.gate,
        &read_rep,
        h_call,
        ask_a.act.place,
        rep_pres,
        &Origin::Host,
        t_rep,
    );
    let (rep_ans, rep_sudo) = decide(
        &read_rep,
        &call_ctx(h.owner, ask_a.act.place, t_rep, tid("hosted-sudo-repeat")),
        &read_rep.snapshot,
        &facts_rep,
        &always_args,
        &Direct {
            call: h_call,
            origin: &Origin::Host,
            actor: &rep_actor,
            binding: &binding_rep,
            local_write: true,
        },
    )
    .expect("idempotent replay returns Ok with no side effects");
    assert!(rep_ans.acts.is_empty(), "replay must draft no second Give");
    assert!(rep_ans.batch.wants.is_empty(), "replay must write no rows");
    assert!(rep_sudo.is_none(), "replay must return SudoUse::None");

    // 6. After sudo expires, sign-in + H is refused again on ALL replies (including Deny)!
    let ask_b = h.file_opening_ask(
        "hosted-b",
        requester.id,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        world("home"),
        Reach::Vault,
        &[h.owner],
        false,
    );
    let t_expired = at(t_sudo.authority.0 + sudo_idle + 5_000);
    let read_exp = h.gate.read_state(t_expired);
    let binding_exp = binding_for(
        &read_exp,
        &ask_b,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let facts_exp = make_facts(&read_exp, Some(host_key), &direct_oa);
    for (reply, choice) in [
        (Reply::Deny, OpeningChoice::Deny),
        (Reply::ApproveOnce, OpeningChoice::ApproveOnce),
        (Reply::ApproveAlways, OpeningChoice::ApproveAlways),
    ] {
        let call = CallId::of(&[binding_exp
            .call_name(choice, ProofKind::ConfirmByHand)
            .as_bytes()]);
        let ch = h.gate.challenge_for(call, t_expired);
        let pres = h.gate.vouch_for_sign_in(&ch, h.owner, acct).unwrap();
        let actor = prove_for(
            &h.gate,
            &read_exp,
            call,
            ask_b.act.place,
            pres,
            &Origin::Host,
            t_expired,
        );
        assert!(
            decide(
                &read_exp,
                &call_ctx(h.owner, ask_b.act.place, t_expired, tid("expired-sudo")),
                &read_exp.snapshot,
                &facts_exp,
                &AnswerArgs {
                    ask: ask_b.id,
                    reply,
                    proof: ProofKind::ConfirmByHand,
                    effect: ask_b.act.effect,
                },
                &Direct {
                    call,
                    origin: &Origin::Host,
                    actor: &actor,
                    binding: &binding_exp,
                    local_write: true,
                },
            )
            .is_err(),
            "expired sudo must fail for {reply:?}"
        );
    }

    // 7. Enrol owner device key + kit; sign-in is now permanently refused, device key & kit work,
    //    and ApproveAlways requires valid owner signing key (refuses None or stale host_key).
    let dev = Device::generate(h.owner);
    let kit = Kit::generate(h.owner);
    let drafts = first_owner_key_hosted_with_kit(
        &h.gate.folded.people,
        h.owner,
        dev.key(),
        dev.possession(&h.gate, h.owner, KeyClass::Device),
        (kit.root.key(), kit.anchor.key()),
        kit.root
            .possession(&h.gate, h.owner, KeyClass::RecoveryRoot),
    )
    .expect("first owner key drafts");
    let host_handle = h.gate.signing_key.unwrap();
    let t_enrol = at(t_expired.authority.0 + 1_000);
    let view = h.gate.store.snapshot();
    let seq = log::signer_seq(&view, &host_key).unwrap().last + 1;
    let mut parents = log::heads(&view);
    parents.sort();
    let mut acts = Vec::new();
    for (ks, handle, seq_n, draft) in [
        (&h.gate.keystore, host_handle, seq, drafts.enrol),
        (&dev.keys, dev.handle, 1, drafts.bind),
        (&dev.keys, dev.handle, 2, drafts.recovery_root),
    ] {
        let act = SignedAct::sign(
            ActBody {
                vault: h.gate.folded.vault.vault(),
                kind: draft.kind,
                payload: draft.payload,
                signer: ks.public(&handle).unwrap(),
                seq: seq_n,
                parents,
                at: t_enrol.authority,
                actor: None,
            },
            ks,
            &handle,
        )
        .unwrap();
        parents = vec![act.id()];
        acts.push(act);
    }
    commit_at(
        &mut h.gate,
        CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"enrol-first-owner-key"]),
                verb: Name::new("people.enrol_key"),
                actor: Holder::person(h.owner),
                for_whom: Holder::person(h.owner),
                origin: Origin::Host,
                place: vault_place(),
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: Batch::new(),
            arrived: Vec::new(),
            acts,
            clear: Vec::new(),
            keep_answer: None,
        },
        t_enrol,
    )
    .expect("owner key + kit enrols");
    assert!(h.gate.folded.people.owner_key_required());

    let t3 = at(t_enrol.authority.0 + 100);
    let read3 = h.gate.read_state(t3);
    let binding3 = binding_for(&read3, &ask_b, h.owner, PersonKind::Human, KEY_OPENED, true);
    let call_always = CallId::of(&[binding3
        .call_name(OpeningChoice::ApproveAlways, ProofKind::HolderKey)
        .as_bytes()]);
    let dev_actor = prove_for(
        &h.gate,
        &read3,
        call_always,
        ask_b.act.place,
        dev.present(&h.gate, call_always, t3),
        &Origin::Host,
        t3,
    );
    let args_always = AnswerArgs {
        ask: ask_b.id,
        reply: Reply::ApproveAlways,
        proof: ProofKind::HolderKey,
        effect: ask_b.act.effect,
    };
    let direct_always = Direct {
        call: call_always,
        origin: &Origin::Host,
        actor: &dev_actor,
        binding: &binding3,
        local_write: true,
    };
    // None signer (as when Gate's signing_key does not speak for this actor) drafts the same Give as grant.give!
    let (none_ans, none_sudo) = decide(
        &read3,
        &call_ctx(h.owner, ask_b.act.place, t3, tid("no-signer-always")),
        &read3.snapshot,
        &make_facts(&read3, None, &direct_oa),
        &args_always,
        &direct_always,
    )
    .expect("rooted ApproveAlways with None signer drafts Give like grant.give");
    assert!(none_sudo.is_none());
    assert_eq!(none_ans.acts.len(), 1);
    // Stale host_key signer after owner_key_required -> ApproveAlways refused!
    assert!(
        decide(
            &read3,
            &call_ctx(h.owner, ask_b.act.place, t3, tid("host-signer-always")),
            &read3.snapshot,
            &make_facts(&read3, Some(host_key), &direct_oa),
            &args_always,
            &direct_always,
        )
        .is_err(),
        "stale host key signer after owner key enrolled must fail"
    );
    // Wrong person's key as signer -> ApproveAlways refused!
    assert!(
        decide(
            &read3,
            &call_ctx(h.owner, ask_b.act.place, t3, tid("wrong-signer-always")),
            &read3.snapshot,
            &make_facts(&read3, Some(requester.key()), &direct_oa),
            &args_always,
            &direct_always,
        )
        .is_err(),
        "wrong person signer must fail ApproveAlways"
    );
    // Recovery root key as signer without Kit proof -> refused!
    assert!(
        decide(
            &read3,
            &call_ctx(h.owner, ask_b.act.place, t3, tid("root-signer-no-kit")),
            &read3.snapshot,
            &make_facts(&read3, Some(kit.root.key()), &direct_oa),
            &args_always,
            &direct_always,
        )
        .is_err(),
        "recovery root signer without Kit proof must fail ApproveAlways"
    );
    // Recovery-box single key (not full kit) -> refused on Deny!
    let box_call = CallId::of(&[binding3
        .call_name(OpeningChoice::Deny, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let box_actor = prove_for(
        &h.gate,
        &read3,
        box_call,
        ask_b.act.place,
        kit.root.present(&h.gate, box_call, t3),
        &Origin::Host,
        t3,
    );
    assert!(
        decide(
            &read3,
            &call_ctx(h.owner, ask_b.act.place, t3, tid("box-deny")),
            &read3.snapshot,
            &make_facts(&read3, None, &direct_oa),
            &AnswerArgs {
                ask: ask_b.id,
                reply: Reply::Deny,
                proof: ProofKind::ConfirmByHand,
                effect: ask_b.act.effect,
            },
            &Direct {
                call: box_call,
                origin: &Origin::Host,
                actor: &box_actor,
                binding: &binding3,
                local_write: true,
            },
        )
        .is_err(),
        "recovery-box single key must fail"
    );
    // Full Kit proof succeeds on K!
    let kit_call = CallId::of(&[binding3
        .call_name(OpeningChoice::ApproveOnce, ProofKind::HolderKey)
        .as_bytes()]);
    let kit_actor = prove_for(
        &h.gate,
        &read3,
        kit_call,
        ask_b.act.place,
        kit.present_kit(&h.gate, kit_call, t3),
        &Origin::Host,
        t3,
    );
    let (kit_ans, kit_sudo) = decide(
        &read3,
        &call_ctx(h.owner, ask_b.act.place, t3, tid("kit-once")),
        &read3.snapshot,
        &make_facts(&read3, None, &direct_oa),
        &AnswerArgs {
            ask: ask_b.id,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: ask_b.act.effect,
        },
        &Direct {
            call: kit_call,
            origin: &Origin::Host,
            actor: &kit_actor,
            binding: &binding3,
            local_write: true,
        },
    )
    .expect("full Kit proof succeeds on K");
    assert!(kit_sudo.is_none());
    assert!(kit_ans.acts.is_empty());

    // Valid device key signer succeeds on ApproveAlways with SudoUse == None!
    let (dev_ans, dev_sudo) = decide(
        &read3,
        &call_ctx(h.owner, ask_b.act.place, t3, tid("dev-always-ok")),
        &read3.snapshot,
        &make_facts(&read3, Some(dev.key()), &direct_oa),
        &args_always,
        &direct_always,
    )
    .expect("device key succeeds on ApproveAlways");
    assert!(dev_sudo.is_none());
    assert_eq!(dev_ans.acts.len(), 1);
    sign_and_commit_give(
        &mut h.gate,
        &dev.keys,
        dev.handle,
        &dev_ans,
        h.owner,
        "dev-give",
        t3,
    );

    // 8. Owner-grade Passkey: H (ConfirmByHand) succeeds, K (HolderKey) is refused!
    let passkey = Device::generate(h.owner);
    let t_pk = at(t3.authority.0 + 100);
    let pk_draft = enrol_key(
        &h.gate.folded.people,
        h.owner,
        passkey.key(),
        KeyClass::Passkey,
        Some(passkey.possession(&h.gate, h.owner, KeyClass::Passkey)),
    )
    .expect("passkey enrol draft");
    let pk_view = h.gate.store.snapshot();
    let pk_seq = log::signer_seq(&pk_view, &dev.key()).unwrap().last + 1;
    let mut pk_parents = log::heads(&pk_view);
    pk_parents.sort();
    let pk_act = SignedAct::sign(
        ActBody {
            vault: h.gate.folded.vault.vault(),
            kind: pk_draft.kind,
            payload: pk_draft.payload,
            signer: dev.key(),
            seq: pk_seq,
            parents: pk_parents,
            at: t_pk.authority,
            actor: None,
        },
        &dev.keys,
        &dev.handle,
    )
    .unwrap();
    commit_at(
        &mut h.gate,
        CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"enrol-owner-passkey"]),
                verb: Name::new("people.enrol_key"),
                actor: Holder::person(h.owner),
                for_whom: Holder::person(h.owner),
                origin: Origin::Host,
                place: vault_place(),
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: Batch::new(),
            arrived: Vec::new(),
            acts: vec![pk_act],
            clear: Vec::new(),
            keep_answer: None,
        },
        t_pk,
    )
    .expect("passkey commits");
    let ask_pk = h.file_opening_ask(
        "hosted-passkey",
        requester.id,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        world("home"),
        Reach::Vault,
        &[h.owner],
        false,
    );
    let t_pk_ans = at(t_pk.authority.0 + 200);
    let read_pk = h.gate.read_state(t_pk_ans);
    let bind_pk = binding_for(
        &read_pk,
        &ask_pk,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let pk_k_call = CallId::of(&[bind_pk
        .call_name(OpeningChoice::Deny, ProofKind::HolderKey)
        .as_bytes()]);
    let pk_k_actor = prove_for(
        &h.gate,
        &read_pk,
        pk_k_call,
        ask_pk.act.place,
        passkey.present(&h.gate, pk_k_call, t_pk_ans),
        &Origin::Host,
        t_pk_ans,
    );
    assert!(
        decide(
            &read_pk,
            &call_ctx(h.owner, ask_pk.act.place, t_pk_ans, tid("pk-k")),
            &read_pk.snapshot,
            &make_facts(&read_pk, Some(passkey.key()), &direct_oa),
            &AnswerArgs {
                ask: ask_pk.id,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: ask_pk.act.effect,
            },
            &Direct {
                call: pk_k_call,
                origin: &Origin::Host,
                actor: &pk_k_actor,
                binding: &bind_pk,
                local_write: true,
            },
        )
        .is_err(),
        "Passkey must not satisfy HolderKey"
    );
    let pk_h_call = CallId::of(&[bind_pk
        .call_name(OpeningChoice::ApproveOnce, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let pk_h_actor = prove_for(
        &h.gate,
        &read_pk,
        pk_h_call,
        ask_pk.act.place,
        passkey.present(&h.gate, pk_h_call, t_pk_ans),
        &Origin::Host,
        t_pk_ans,
    );
    let (pk_ans, pk_sudo) = decide(
        &read_pk,
        &call_ctx(h.owner, ask_pk.act.place, t_pk_ans, tid("pk-h")),
        &read_pk.snapshot,
        &make_facts(&read_pk, Some(passkey.key()), &direct_oa),
        &AnswerArgs {
            ask: ask_pk.id,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: ask_pk.act.effect,
        },
        &Direct {
            call: pk_h_call,
            origin: &Origin::Host,
            actor: &pk_h_actor,
            binding: &bind_pk,
            local_write: true,
        },
    )
    .expect("owner-grade Passkey satisfies ConfirmByHand");
    assert!(pk_sudo.is_none());
    assert!(pk_ans.acts.is_empty());

    // 9. Hosted vault with people.sign_in_changes_risky_settings = true: sign-in + H succeeds
    //    without sudo and returns SudoUse == None, while K stays refused!
    let acct2 = account_id("hosted-relaxed");
    let mut h2 = Harness::open(Start::HostedFor { account: acct2 }, "Ann");
    let req2 = h2.invite("Req2", PersonKind::Agent);
    let host_key2 = h2
        .gate
        .keystore
        .public(&h2.gate.signing_key.unwrap())
        .unwrap();
    // Open sudo briefly to enable people.sign_in_changes_risky_settings, then let sudo expire.
    let t_s2 = h2.next_time();
    let login2 = h2
        .gate
        .attest_fresh_login(h2.owner, t_s2.authority)
        .unwrap();
    let sc2 = CallId::of(&[b"sudo-for-relaxed"]);
    let sch2 = h2.gate.challenge_for(sc2, t_s2);
    let sp2 = h2.gate.vouch_for_sign_in(&sch2, h2.owner, acct2).unwrap();
    let sr2 = h2.gate.call(
        CallReq {
            call: sc2,
            verb: Name::new("checkin.open_sudo"),
            input: frame(&OpenSudoArgs {
                by: ProofKind::FreshLogin,
                login: Some(login2),
            }),
            presented: sp2,
            for_whom: None,
            place: vault_place(),
        },
        t_s2,
    );
    assert!(matches!(sr2, CallAnswer::Done { .. }));
    h2.set_vault_setting(
        Name::new("people.sign_in_changes_risky_settings"),
        Value::Bool(true),
    );
    let ask_r2 = h2.file_opening_ask(
        "hosted-relaxed-ask",
        req2.id,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        world("home"),
        Reach::Vault,
        &[h2.owner],
        false,
    );
    let t_far = at(t_s2.authority.0 + 3_600_000);
    let read_r2 = h2.gate.read_state(t_far);
    let bind_r2 = binding_for(
        &read_r2,
        &ask_r2,
        h2.owner,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let r2_call = CallId::of(&[bind_r2
        .call_name(OpeningChoice::Deny, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let r2_ch = h2.gate.challenge_for(r2_call, t_far);
    let r2_pres = h2.gate.vouch_for_sign_in(&r2_ch, h2.owner, acct2).unwrap();
    let r2_actor = prove_for(
        &h2.gate,
        &read_r2,
        r2_call,
        ask_r2.act.place,
        r2_pres,
        &Origin::Host,
        t_far,
    );
    let (_r2_ans, r2_sudo) = decide(
        &read_r2,
        &call_ctx(h2.owner, ask_r2.act.place, t_far, tid("relaxed-deny")),
        &read_r2.snapshot,
        &make_facts(&read_r2, Some(host_key2), &direct_oa),
        &AnswerArgs {
            ask: ask_r2.id,
            reply: Reply::Deny,
            proof: ProofKind::ConfirmByHand,
            effect: ask_r2.act.effect,
        },
        &Direct {
            call: r2_call,
            origin: &Origin::Host,
            actor: &r2_actor,
            binding: &bind_r2,
            local_write: true,
        },
    )
    .expect("sign_in_changes_risky_settings lets sign-in + H through without sudo");
    assert!(r2_sudo.is_none());
}

fn test_agent_owner_and_reaches_widening() {
    let mut h = Harness::open(Start::OwnersKey, "Ann");
    let agent_pre = h.invite("AgentOwner", PersonKind::Agent);
    let requester = h.invite("Worker", PersonKind::Agent);
    let agent_owner_grant = h.make_owner(agent_pre.id);
    let agent_owner_key = h.enrol_owner_device(&agent_pre);

    let ask = h.file_opening_ask(
        "agent-owner",
        requester.id,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        world("proj"),
        Reach::At(world("proj")),
        &[h.owner, agent_pre.id],
        false,
    );
    let t = h.next_time();
    let read = h.gate.read_state(t);
    let direct_oa = || OwnerAccess::Direct;

    // 1. Pre-promotion non-owner-grade key of Agent Owner must fail on ALL replies (even Deny).
    let binding = binding_for(
        &read,
        &ask,
        agent_pre.id,
        PersonKind::Agent,
        KEY_OPENED,
        true,
    );
    let pre_call = CallId::of(&[binding
        .call_name(OpeningChoice::Deny, ProofKind::HolderKey)
        .as_bytes()]);
    let pre_actor = prove_for(
        &h.gate,
        &read,
        pre_call,
        ask.act.place,
        agent_pre.present(&h.gate, pre_call, t),
        &Origin::Host,
        t,
    );
    assert!(
        decide(
            &read,
            &call_ctx(agent_pre.id, ask.act.place, t, tid("pre-key-deny")),
            &read.snapshot,
            &make_facts(&read, Some(agent_pre.key()), &direct_oa),
            &AnswerArgs {
                ask: ask.id,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            },
            &Direct {
                call: pre_call,
                origin: &Origin::Host,
                actor: &pre_actor,
                binding: &binding,
                local_write: true,
            },
        )
        .is_err(),
        "non-owner-grade key of promoted Owner must be refused"
    );

    // 2. Agent Owner with H (ConfirmByHand) must fail, even if binding lies about owner_kind == Human!
    for spoof_kind in [PersonKind::Agent, PersonKind::Human] {
        let b = binding_for(&read, &ask, agent_pre.id, spoof_kind, KEY_OPENED, true);
        let h_call = CallId::of(&[b
            .call_name(OpeningChoice::Deny, ProofKind::ConfirmByHand)
            .as_bytes()]);
        let actor = prove_for(
            &h.gate,
            &read,
            h_call,
            ask.act.place,
            agent_owner_key.present(&h.gate, h_call, t),
            &Origin::Host,
            t,
        );
        assert!(
            decide(
                &read,
                &call_ctx(agent_pre.id, ask.act.place, t, tid("agent-h")),
                &read.snapshot,
                &make_facts(&read, Some(agent_owner_key.key()), &direct_oa),
                &AnswerArgs {
                    ask: ask.id,
                    reply: Reply::Deny,
                    proof: ProofKind::ConfirmByHand,
                    effect: ask.act.effect,
                },
                &Direct {
                    call: h_call,
                    origin: &Origin::Host,
                    actor: &actor,
                    binding: &b,
                    local_write: true,
                },
            )
            .is_err(),
            "Agent Owner must reject ConfirmByHand (spoof={spoof_kind:?})"
        );
    }

    // 3. core_body::reaches & answer_meta: conditional Grant + WORLD_WIDENING ONLY on ApproveAlways!
    let cx = call_ctx(agent_pre.id, ask.act.place, t, tid("agent-reaches"));
    let facts = make_facts(&read, Some(agent_owner_key.key()), &direct_oa);
    let always_args = AnswerArgs {
        ask: ask.id,
        reply: Reply::ApproveAlways,
        proof: ProofKind::HolderKey,
        effect: ask.act.effect,
    };
    let once_args = AnswerArgs {
        reply: Reply::ApproveOnce,
        ..always_args.clone()
    };
    let deny_args = AnswerArgs {
        reply: Reply::Deny,
        ..always_args.clone()
    };
    let stop_args = AnswerArgs {
        reply: Reply::StopAsking,
        ..always_args.clone()
    };

    let reached_always =
        core_body::reaches(&ANSWER, &cx, &read.snapshot, &frame(&always_args), &facts).unwrap();
    assert_eq!(
        reached_always,
        [part_b::effects::GRANTS, guarded::WORLD_WIDENING]
            .into_iter()
            .collect()
    );
    assert!(
        core_body::reaches(&ANSWER, &cx, &read.snapshot, &frame(&once_args), &facts)
            .unwrap()
            .is_empty()
    );
    assert!(
        core_body::reaches(&ANSWER, &cx, &read.snapshot, &frame(&deny_args), &facts)
            .unwrap()
            .is_empty()
    );
    assert!(
        core_body::reaches(&ANSWER, &cx, &read.snapshot, &frame(&stop_args), &facts)
            .unwrap()
            .is_empty()
    );
    assert!(
        core_body::reaches(&ANSWER, &cx, &read.snapshot, &[], &facts)
            .unwrap()
            .is_empty()
    );
    let meta = answer_meta(&read.snapshot, &always_args).unwrap().unwrap();
    assert!(meta.grants);
    assert!(!meta.program);
    assert_eq!(meta.effects, reached_always);

    // 4. Feed core_body::reaches into core_checkin::decide_with_guards: Agent Owner widening
    //    MUST require AskTo::Affected (core/core-checkin/src/decide.rs:247), while Human Owner does not!
    let answer_verb = core_body::all()
        .into_iter()
        .find(|v| v.decl.name == ANSWER)
        .unwrap()
        .decl;
    let k_call = CallId::of(&[binding
        .call_name(OpeningChoice::ApproveAlways, ProofKind::HolderKey)
        .as_bytes()]);
    let agent_actor = prove_for(
        &h.gate,
        &read,
        k_call,
        ask.act.place,
        agent_owner_key.present(&h.gate, k_call, t),
        &Origin::Host,
        t,
    );
    let agent_power = judge::judge_power(&read, &answer_verb, &agent_actor, None, &ask.act.place)
        .expect("agent owner holds answer power");
    let declared: BTreeSet<Name> = answer_verb.effects.iter().cloned().collect();
    let more: BTreeSet<Name> = core_checkin::undeclared_guarded(&declared, &reached_always)
        .into_iter()
        .map(core_checkin::GuardedEffect::name)
        .collect();
    let wf_agent = judge::wait_facts_reaching(
        &read,
        k_call,
        &answer_verb,
        &frame(&always_args),
        &agent_actor,
        &agent_power,
        &more,
        None,
    );
    let mode = core_checkin::ModeInForce {
        mode: core_checkin::Mode::NeverAsk,
        start: core_checkin::mode::Start::RoleDefault,
        narrowed_by: Vec::new(),
        bypassed_by: Vec::new(),
        floor: false,
        unreadable: false,
    };
    let verdict = core_grant::Verdict::Yes(agent_power.allowed.clone());
    let decision_agent = decide_with_guards(
        &core_checkin::DecideIn {
            power: &verdict,
            act: &wf_agent.act,
            actor: &wf_agent.actor,
            class: None,
            mode: &mode,
            standing: None,
            model: None,
            live_owners: 2,
            veto_window_ms: 0,
        },
        &Guards::default(),
    );
    assert!(
        matches!(decision_agent, Decision::Ask(ref plan) if plan.to == AskTo::Affected),
        "Agent Owner ApproveAlways MUST require affected parties: {decision_agent:?}"
    );

    // Human Owner gets NO WorldWideningByAgent ask!
    let human_binding = binding_for(&read, &ask, h.owner, PersonKind::Human, KEY_OPENED, true);
    let human_call = CallId::of(&[human_binding
        .call_name(OpeningChoice::ApproveAlways, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let human_actor = prove_for(
        &h.gate,
        &read,
        human_call,
        ask.act.place,
        h.gate.present_signing_key(human_call, t).unwrap(),
        &Origin::Host,
        t,
    );
    let human_power = judge::judge_power(&read, &answer_verb, &human_actor, None, &ask.act.place)
        .expect("human owner power");
    let wf_human = judge::wait_facts_reaching(
        &read,
        human_call,
        &answer_verb,
        &frame(&always_args),
        &human_actor,
        &human_power,
        &more,
        None,
    );
    assert!(
        wf_human.act.guarded(PersonKind::Human).is_empty(),
        "Human Owner does not trigger WorldWideningByAgent"
    );

    // 5. Agent Owner with genuine owner-grade K succeeds in opening::decide (both with device signer and None signer)!
    let (agent_none_ans, agent_none_sudo) = decide(
        &read,
        &cx,
        &read.snapshot,
        &make_facts(&read, None, &direct_oa),
        &always_args,
        &Direct {
            call: k_call,
            origin: &Origin::Host,
            actor: &agent_actor,
            binding: &binding,
            local_write: true,
        },
    )
    .expect("Agent Owner with K and None signer succeeds");
    assert!(agent_none_sudo.is_none());
    assert_eq!(agent_none_ans.acts.len(), 1);
    let (agent_ans, agent_sudo) = decide(
        &read,
        &cx,
        &read.snapshot,
        &facts,
        &always_args,
        &Direct {
            call: k_call,
            origin: &Origin::Host,
            actor: &agent_actor,
            binding: &binding,
            local_write: true,
        },
    )
    .expect("Agent Owner with K succeeds");
    assert!(agent_sudo.is_none());
    assert_eq!(agent_ans.acts.len(), 1);

    // 6. Paused Agent Owner Grant (S19) refuses ApproveAlways!
    let pause_t = h.next_time();
    let old_last_use = Batch::new().put(last_use_row(agent_owner_grant, Moment(1), &vault_place()));
    h.commit_batch("pause-agent-owner", h.owner, old_last_use, pause_t)
        .expect("writes old last_use");
    let far_t = at(pause_t.recording.0
        + core_decls::grant::AGENT_ACCESS_PAUSES_AFTER_UNUSED_DEFAULT_MS as u64
        + 10_000);
    let read_paused = h.gate.read_state(far_t);
    let paused_actor = prove_for(
        &h.gate,
        &read_paused,
        k_call,
        ask.act.place,
        agent_owner_key.present(&h.gate, k_call, far_t),
        &Origin::Host,
        far_t,
    );
    assert!(
        decide(
            &read_paused,
            &call_ctx(
                agent_pre.id,
                ask.act.place,
                far_t,
                tid("paused-agent-always")
            ),
            &read_paused.snapshot,
            &make_facts(&read_paused, Some(agent_owner_key.key()), &direct_oa),
            &always_args,
            &Direct {
                call: k_call,
                origin: &Origin::Host,
                actor: &paused_actor,
                binding: &binding,
                local_write: true,
            },
        )
        .is_err(),
        "paused Agent Owner Grant must fail ApproveAlways"
    );
    for (reply, choice, label) in [
        (Reply::Deny, OpeningChoice::Deny, "paused-agent-deny"),
        (
            Reply::ApproveOnce,
            OpeningChoice::ApproveOnce,
            "paused-agent-once",
        ),
    ] {
        let p_call = CallId::of(&[binding.call_name(choice, ProofKind::HolderKey).as_bytes()]);
        let p_actor = prove_for(
            &h.gate,
            &read_paused,
            p_call,
            ask.act.place,
            agent_owner_key.present(&h.gate, p_call, far_t),
            &Origin::Host,
            far_t,
        );
        assert!(
            decide(
                &read_paused,
                &call_ctx(agent_pre.id, ask.act.place, far_t, tid(label)),
                &read_paused.snapshot,
                &make_facts(&read_paused, Some(agent_owner_key.key()), &direct_oa),
                &AnswerArgs {
                    ask: ask.id,
                    reply,
                    proof: ProofKind::HolderKey,
                    effect: ask.act.effect,
                },
                &Direct {
                    call: p_call,
                    origin: &Origin::Host,
                    actor: &p_actor,
                    binding: &binding,
                    local_write: true,
                },
            )
            .is_err(),
            "paused Agent Owner Grant must fail {reply:?}"
        );
    }
}

fn test_sole_owner_program_ask() {
    let mut h = Harness::open(Start::OwnersKey, "Ann");
    let owner_key = h
        .gate
        .keystore
        .public(&h.gate.signing_key.expect("owner key"))
        .unwrap();
    let direct_oa = || OwnerAccess::Direct;

    let ask_prog = h.file_opening_ask(
        "sole-prog",
        h.owner,
        PersonKind::Human,
        BTreeSet::new(),
        None,
        world("home"),
        Reach::Vault,
        &[h.owner],
        true,
    );
    let t = h.next_time();
    let read = h.gate.read_state(t);
    let binding = binding_for(
        &read,
        &ask_prog,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let facts = make_facts(&read, Some(owner_key), &direct_oa);

    // 1. ConfirmByHand (H) refused on ALL replies (including Deny!) for sole-Owner program.
    for (reply, choice) in [
        (Reply::Deny, OpeningChoice::Deny),
        (Reply::ApproveOnce, OpeningChoice::ApproveOnce),
    ] {
        let call = CallId::of(&[binding
            .call_name(choice, ProofKind::ConfirmByHand)
            .as_bytes()]);
        let actor = prove_for(
            &h.gate,
            &read,
            call,
            ask_prog.act.place,
            h.gate.present_signing_key(call, t).unwrap(),
            &Origin::Host,
            t,
        );
        assert!(
            decide(
                &read,
                &call_ctx(h.owner, ask_prog.act.place, t, tid("prog-h")),
                &read.snapshot,
                &facts,
                &AnswerArgs {
                    ask: ask_prog.id,
                    reply,
                    proof: ProofKind::ConfirmByHand,
                    effect: ask_prog.act.effect,
                },
                &Direct {
                    call,
                    origin: &Origin::Host,
                    actor: &actor,
                    binding: &binding,
                    local_write: true,
                },
            )
            .is_err(),
            "sole-Owner program must refuse H on {reply:?}"
        );
    }

    // 2. ApproveAlways refused even with genuine K!
    let always_call = CallId::of(&[binding
        .call_name(OpeningChoice::ApproveAlways, ProofKind::HolderKey)
        .as_bytes()]);
    let always_actor = prove_for(
        &h.gate,
        &read,
        always_call,
        ask_prog.act.place,
        h.gate.present_signing_key(always_call, t).unwrap(),
        &Origin::Host,
        t,
    );
    assert!(
        decide(
            &read,
            &call_ctx(h.owner, ask_prog.act.place, t, tid("prog-always")),
            &read.snapshot,
            &facts,
            &AnswerArgs {
                ask: ask_prog.id,
                reply: Reply::ApproveAlways,
                proof: ProofKind::HolderKey,
                effect: ask_prog.act.effect,
            },
            &Direct {
                call: always_call,
                origin: &Origin::Host,
                actor: &always_actor,
                binding: &binding,
                local_write: true,
            },
        )
        .is_err(),
        "sole-Owner program must refuse ApproveAlways"
    );
    let prog_reaches = core_body::reaches(
        &ANSWER,
        &call_ctx(h.owner, ask_prog.act.place, t, tid("prog-reaches")),
        &read.snapshot,
        &frame(&AnswerArgs {
            ask: ask_prog.id,
            reply: Reply::ApproveAlways,
            proof: ProofKind::HolderKey,
            effect: ask_prog.act.effect,
        }),
        &facts,
    )
    .expect("reaches on program ask");
    assert!(
        prog_reaches.is_empty(),
        "sole-Owner program ask never grants so reaches stays empty"
    );

    // 3. Reusing outer program CallId or proposal CallId as direct.call refused!
    let OpeningSource::Program { outer } = binding.source else {
        panic!("expected program source");
    };
    for bad_call in [outer, binding.proposal] {
        let bad_actor = prove_for(
            &h.gate,
            &read,
            bad_call,
            ask_prog.act.place,
            h.gate.present_signing_key(bad_call, t).unwrap(),
            &Origin::Host,
            t,
        );
        assert!(
            decide(
                &read,
                &call_ctx(h.owner, ask_prog.act.place, t, tid("prog-bad-call")),
                &read.snapshot,
                &facts,
                &AnswerArgs {
                    ask: ask_prog.id,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::HolderKey,
                    effect: ask_prog.act.effect,
                },
                &Direct {
                    call: bad_call,
                    origin: &Origin::Host,
                    actor: &bad_actor,
                    binding: &binding,
                    local_write: true,
                },
            )
            .is_err()
        );
    }

    // 4. Genuine K succeeds on ApproveOnce (attached local write)!
    let ok_call = CallId::of(&[binding
        .call_name(OpeningChoice::ApproveOnce, ProofKind::HolderKey)
        .as_bytes()]);
    let ok_actor = prove_for(
        &h.gate,
        &read,
        ok_call,
        ask_prog.act.place,
        h.gate.present_signing_key(ok_call, t).unwrap(),
        &Origin::Host,
        t,
    );
    let (prog_ans, prog_sudo) = decide(
        &read,
        &call_ctx(h.owner, ask_prog.act.place, t, tid("prog-once-ok")),
        &read.snapshot,
        &facts,
        &AnswerArgs {
            ask: ask_prog.id,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: ask_prog.act.effect,
        },
        &Direct {
            call: ok_call,
            origin: &Origin::Host,
            actor: &ok_actor,
            binding: &binding,
            local_write: true,
        },
    )
    .expect("sole-Owner program ApproveOnce with K succeeds");
    assert!(prog_sudo.is_none());
    assert!(prog_ans.acts.is_empty());

    // 5. Add a second Owner -> sole-Owner program ask is NOW refused even on Deny with K!
    let second = h.invite("Second", PersonKind::Human);
    h.make_owner(second.id);
    let t2 = h.next_time();
    let read2 = h.gate.read_state(t2);
    let binding2 = binding_for(
        &read2,
        &ask_prog,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let deny_call = CallId::of(&[binding2
        .call_name(OpeningChoice::Deny, ProofKind::HolderKey)
        .as_bytes()]);
    let deny_actor = prove_for(
        &h.gate,
        &read2,
        deny_call,
        ask_prog.act.place,
        h.gate.present_signing_key(deny_call, t2).unwrap(),
        &Origin::Host,
        t2,
    );
    assert!(
        decide(
            &read2,
            &call_ctx(h.owner, ask_prog.act.place, t2, tid("not-sole-deny")),
            &read2.snapshot,
            &make_facts(&read2, Some(owner_key), &direct_oa),
            &AnswerArgs {
                ask: ask_prog.id,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: ask_prog.act.effect,
            },
            &Direct {
                call: deny_call,
                origin: &Origin::Host,
                actor: &deny_actor,
                binding: &binding2,
                local_write: true,
            },
        )
        .is_err(),
        "sole-Owner program must fail once a second Owner exists"
    );
}

fn test_strict_live_checks_and_races() {
    let mut h = Harness::open(Start::OwnersKey, "Ann");
    let second_pre = h.invite("Bob", PersonKind::Human);
    let bob_owner_grant = h.make_owner(second_pre.id);
    let bob = h.enrol_owner_device(&second_pre);
    let member = h.invite("Member", PersonKind::Human);
    let requester = h.invite("Req", PersonKind::Agent);
    let owner_key = h
        .gate
        .keystore
        .public(&h.gate.signing_key.expect("owner key"))
        .unwrap();
    let direct_oa = || OwnerAccess::Direct;
    let closed_oa = || OwnerAccess::Closed;

    // Give member checkin.answer power to prove bare checkin.answer power does NOT pass!
    let _ = h.owner_done(
        Name::new("grant.give"),
        &Give::new(
            Holder::person(member.id),
            None,
            BTreeSet::from([ANSWER]),
            Reach::Vault,
            GrantKind::Ordinary,
        ),
        vault_place(),
    );

    let ask = h.file_opening_ask(
        "strict",
        requester.id,
        PersonKind::Agent,
        [bob.id.0].into(),
        None,
        world("home"),
        Reach::At(world("home")),
        &[h.owner, bob.id],
        false,
    );
    let t = h.next_time();
    let read = h.gate.read_state(t);

    // 1. Non-Owner with checkin.answer power refused on Deny!
    let m_bind = binding_for(&read, &ask, member.id, PersonKind::Human, KEY_OPENED, true);
    let m_call = CallId::of(&[m_bind
        .call_name(OpeningChoice::Deny, ProofKind::HolderKey)
        .as_bytes()]);
    let m_actor = prove_for(
        &h.gate,
        &read,
        m_call,
        ask.act.place,
        member.present(&h.gate, m_call, t),
        &Origin::Host,
        t,
    );
    assert!(
        decide(
            &read,
            &call_ctx(member.id, ask.act.place, t, tid("member-deny")),
            &read.snapshot,
            &make_facts(&read, Some(member.key()), &closed_oa),
            &AnswerArgs {
                ask: ask.id,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            },
            &Direct {
                call: m_call,
                origin: &Origin::Host,
                actor: &m_actor,
                binding: &m_bind,
                local_write: true,
            },
        )
        .is_err(),
        "non-Owner with checkin.answer power must fail Deny"
    );

    // 2. CK-2: Bob is in requester's lineage -> Bob cannot even Deny!
    let bob_bind = binding_for(&read, &ask, bob.id, PersonKind::Human, KEY_OPENED, true);
    let bob_call = CallId::of(&[bob_bind
        .call_name(OpeningChoice::Deny, ProofKind::HolderKey)
        .as_bytes()]);
    let bob_actor = prove_for(
        &h.gate,
        &read,
        bob_call,
        ask.act.place,
        bob.present(&h.gate, bob_call, t),
        &Origin::Host,
        t,
    );
    assert!(
        decide(
            &read,
            &call_ctx(bob.id, ask.act.place, t, tid("bob-ck2-deny")),
            &read.snapshot,
            &make_facts(&read, Some(bob.key()), &direct_oa),
            &AnswerArgs {
                ask: ask.id,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            },
            &Direct {
                call: bob_call,
                origin: &Origin::Host,
                actor: &bob_actor,
                binding: &bob_bind,
                local_write: true,
            },
        )
        .is_err(),
        "CK-2 lineage Owner must fail Deny"
    );

    // 3. Non-direct origin, Closed OwnerAccess, called_by, for_whom != actor, wrong effect, wrong reach,
    //    wrong machine all fail on Deny!
    let ann_bind = binding_for(&read, &ask, h.owner, PersonKind::Human, KEY_OPENED, true);
    let ann_call = CallId::of(&[ann_bind
        .call_name(OpeningChoice::Deny, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let ann_actor = prove_for(
        &h.gate,
        &read,
        ann_call,
        ask.act.place,
        h.gate.present_signing_key(ann_call, t).unwrap(),
        &Origin::Host,
        t,
    );
    let base_cx = call_ctx(h.owner, ask.act.place, t, tid("ann-deny"));
    let base_args = AnswerArgs {
        ask: ask.id,
        reply: Reply::Deny,
        proof: ProofKind::ConfirmByHand,
        effect: ask.act.effect,
    };
    let base_facts = make_facts(&read, Some(owner_key), &direct_oa);

    // Non-direct origin
    assert!(
        decide(
            &read,
            &base_cx,
            &read.snapshot,
            &base_facts,
            &base_args,
            &Direct {
                call: ann_call,
                origin: &Origin::FirstCommit,
                actor: &ann_actor,
                binding: &ann_bind,
                local_write: true,
            },
        )
        .is_err()
    );
    // Closed owner_access
    assert!(
        decide(
            &read,
            &base_cx,
            &read.snapshot,
            &make_facts(&read, Some(owner_key), &closed_oa),
            &base_args,
            &Direct {
                call: ann_call,
                origin: &Origin::Host,
                actor: &ann_actor,
                binding: &ann_bind,
                local_write: true,
            },
        )
        .is_err()
    );
    // called_by is Some
    let pack_name = Name::new("mail");
    let mut nested_facts = make_facts(&read, Some(owner_key), &direct_oa);
    nested_facts.called_by = Some(&pack_name);
    assert!(
        decide(
            &read,
            &base_cx,
            &read.snapshot,
            &nested_facts,
            &base_args,
            &Direct {
                call: ann_call,
                origin: &Origin::Host,
                actor: &ann_actor,
                binding: &ann_bind,
                local_write: true,
            },
        )
        .is_err()
    );
    // for_whom != actor
    let mut wrong_for = base_cx.clone();
    wrong_for.for_whom = Holder::person(member.id);
    assert!(
        decide(
            &read,
            &wrong_for,
            &read.snapshot,
            &base_facts,
            &base_args,
            &Direct {
                call: ann_call,
                origin: &Origin::Host,
                actor: &ann_actor,
                binding: &ann_bind,
                local_write: true,
            },
        )
        .is_err()
    );
    // Wrong effect
    assert!(
        decide(
            &read,
            &base_cx,
            &read.snapshot,
            &base_facts,
            &AnswerArgs {
                effect: tid("other-effect"),
                ..base_args.clone()
            },
            &Direct {
                call: ann_call,
                origin: &Origin::Host,
                actor: &ann_actor,
                binding: &ann_bind,
                local_write: true,
            },
        )
        .is_err()
    );
    // Tampered reach in binding
    let mut bad_reach_bind = ann_bind.clone();
    bad_reach_bind.reach = Reach::Vault;
    let bad_reach_call = CallId::of(&[bad_reach_bind
        .call_name(OpeningChoice::Deny, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let bad_reach_actor = prove_for(
        &h.gate,
        &read,
        bad_reach_call,
        ask.act.place,
        h.gate.present_signing_key(bad_reach_call, t).unwrap(),
        &Origin::Host,
        t,
    );
    assert!(
        decide(
            &read,
            &base_cx,
            &read.snapshot,
            &base_facts,
            &base_args,
            &Direct {
                call: bad_reach_call,
                origin: &Origin::Host,
                actor: &bad_reach_actor,
                binding: &bad_reach_bind,
                local_write: true,
            },
        )
        .is_err()
    );
    // Wrong machine
    let mut bad_mach_bind = ann_bind.clone();
    bad_mach_bind.machine = tid("other-machine");
    let bad_mach_call = CallId::of(&[bad_mach_bind
        .call_name(OpeningChoice::Deny, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let bad_mach_actor = prove_for(
        &h.gate,
        &read,
        bad_mach_call,
        ask.act.place,
        h.gate.present_signing_key(bad_mach_call, t).unwrap(),
        &Origin::Host,
        t,
    );
    assert!(
        decide(
            &read,
            &base_cx,
            &read.snapshot,
            &base_facts,
            &base_args,
            &Direct {
                call: bad_mach_call,
                origin: &Origin::Host,
                actor: &bad_mach_actor,
                binding: &bad_mach_bind,
                local_write: true,
            },
        )
        .is_err()
    );

    // 4. Unjoined copy refuses ApproveAlways!
    let mut unjoined_read = h.gate.read_state(t);
    unjoined_read.copy.joined = false;
    let uj_bind = binding_for(
        &unjoined_read,
        &ask,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let uj_call = CallId::of(&[uj_bind
        .call_name(OpeningChoice::ApproveAlways, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let uj_actor = prove_for(
        &h.gate,
        &unjoined_read,
        uj_call,
        ask.act.place,
        h.gate.present_signing_key(uj_call, t).unwrap(),
        &Origin::Host,
        t,
    );
    assert!(
        decide(
            &unjoined_read,
            &call_ctx(h.owner, ask.act.place, t, tid("unjoined-always")),
            &unjoined_read.snapshot,
            &make_facts(&unjoined_read, Some(owner_key), &direct_oa),
            &AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveAlways,
                proof: ProofKind::ConfirmByHand,
                effect: ask.act.effect,
            },
            &Direct {
                call: uj_call,
                origin: &Origin::Host,
                actor: &uj_actor,
                binding: &uj_bind,
                local_write: true,
            },
        )
        .is_err(),
        "unjoined copy must refuse ApproveAlways"
    );

    // 5. Concurrent race on stale snapshot + losing/repeated answers write NO side effect!
    let race_ask = h.file_opening_ask(
        "race",
        requester.id,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        world("home"),
        Reach::At(world("home")),
        &[h.owner, bob.id],
        false,
    );
    let t_race = h.next_time();
    let stale_read = h.gate.read_state(t_race);

    let ann_r_bind = binding_for(
        &stale_read,
        &race_ask,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let ann_r_call = CallId::of(&[ann_r_bind
        .call_name(OpeningChoice::Deny, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let ann_r_actor = prove_for(
        &h.gate,
        &stale_read,
        ann_r_call,
        race_ask.act.place,
        h.gate.present_signing_key(ann_r_call, t_race).unwrap(),
        &Origin::Host,
        t_race,
    );
    let ann_r_args = AnswerArgs {
        ask: race_ask.id,
        reply: Reply::Deny,
        proof: ProofKind::ConfirmByHand,
        effect: race_ask.act.effect,
    };
    let (winner, _) = decide(
        &stale_read,
        &call_ctx(h.owner, race_ask.act.place, t_race, tid("race-winner")),
        &stale_read.snapshot,
        &make_facts(&stale_read, Some(owner_key), &direct_oa),
        &ann_r_args,
        &Direct {
            call: ann_r_call,
            origin: &Origin::Host,
            actor: &ann_r_actor,
            binding: &ann_r_bind,
            local_write: true,
        },
    )
    .expect("winner decides on snapshot");

    let bob_r_bind = binding_for(
        &stale_read,
        &race_ask,
        bob.id,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let bob_r_call = CallId::of(&[bob_r_bind
        .call_name(OpeningChoice::ApproveAlways, ProofKind::HolderKey)
        .as_bytes()]);
    let bob_r_actor = prove_for(
        &h.gate,
        &stale_read,
        bob_r_call,
        race_ask.act.place,
        bob.present(&h.gate, bob_r_call, t_race),
        &Origin::Host,
        t_race,
    );
    let bob_r_args = AnswerArgs {
        ask: race_ask.id,
        reply: Reply::ApproveAlways,
        proof: ProofKind::HolderKey,
        effect: race_ask.act.effect,
    };
    let (loser, _) = decide(
        &stale_read,
        &call_ctx(bob.id, race_ask.act.place, t_race, tid("race-loser")),
        &stale_read.snapshot,
        &make_facts(&stale_read, Some(bob.key()), &direct_oa),
        &bob_r_args,
        &Direct {
            call: bob_r_call,
            origin: &Origin::Host,
            actor: &bob_r_actor,
            binding: &bob_r_bind,
            local_write: true,
        },
    )
    .expect("loser decides on same stale snapshot");

    // Winner commits first; loser's batch fails commit_at with STALE!
    h.commit_batch("race-win", h.owner, winner.batch, t_race)
        .expect("winner commits");
    let stale_err = h
        .commit_batch("race-lose", bob.id, loser.batch, t_race)
        .expect_err("stale loser batch must not commit");
    assert_eq!(stale_err.word, core_gate_read::words::STALE);

    // On fresh snapshot after winner committed:
    // - Bob's ApproveAlways fails ALREADY_SETTLED (no side effect).
    // - Ann's identical Deny replay succeeds with NO side effect (empty batch, empty acts, None sudo).
    let t_after = h.next_time();
    let fresh_read = h.gate.read_state(t_after);
    let bob_fresh_actor = prove_for(
        &h.gate,
        &fresh_read,
        bob_r_call,
        race_ask.act.place,
        bob.present(&h.gate, bob_r_call, t_after),
        &Origin::Host,
        t_after,
    );
    assert!(
        decide(
            &fresh_read,
            &call_ctx(bob.id, race_ask.act.place, t_after, tid("bob-late")),
            &fresh_read.snapshot,
            &make_facts(&fresh_read, Some(bob.key()), &direct_oa),
            &bob_r_args,
            &Direct {
                call: bob_r_call,
                origin: &Origin::Host,
                actor: &bob_fresh_actor,
                binding: &bob_r_bind,
                local_write: true,
            },
        )
        .is_err(),
        "losing Owner after settlement must fail"
    );
    let ann_fresh_actor = prove_for(
        &h.gate,
        &fresh_read,
        ann_r_call,
        race_ask.act.place,
        h.gate.present_signing_key(ann_r_call, t_after).unwrap(),
        &Origin::Host,
        t_after,
    );
    assert_no_side_effect(decide(
        &fresh_read,
        &call_ctx(h.owner, race_ask.act.place, t_after, tid("ann-repeat")),
        &fresh_read.snapshot,
        &make_facts(&fresh_read, Some(owner_key), &direct_oa),
        &ann_r_args,
        &Direct {
            call: ann_r_call,
            origin: &Origin::Host,
            actor: &ann_fresh_actor,
            binding: &ann_r_bind,
            local_write: true,
        },
    ));

    // 6. Revoked Owner (take back Bob's Owner Grant) cannot answer an ask opened while Bob was Owner!
    let bob_ask = h.file_opening_ask(
        "bob-revoked",
        requester.id,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        world("home"),
        Reach::Vault,
        &[h.owner, bob.id],
        false,
    );
    let _ = h.owner_done(
        Name::new("grant.take_back"),
        &TakeBack {
            grant: bob_owner_grant,
        },
        vault_place(),
    );
    let t_rev = h.next_time();
    let read_rev = h.gate.read_state(t_rev);
    let bob_rev_bind = binding_for(
        &read_rev,
        &bob_ask,
        bob.id,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let bob_rev_call = CallId::of(&[bob_rev_bind
        .call_name(OpeningChoice::Deny, ProofKind::HolderKey)
        .as_bytes()]);
    let bob_rev_actor = prove_for(
        &h.gate,
        &read_rev,
        bob_rev_call,
        bob_ask.act.place,
        bob.present(&h.gate, bob_rev_call, t_rev),
        &Origin::Host,
        t_rev,
    );
    assert!(
        decide(
            &read_rev,
            &call_ctx(bob.id, bob_ask.act.place, t_rev, tid("bob-former")),
            &read_rev.snapshot,
            &make_facts(&read_rev, Some(bob.key()), &closed_oa),
            &AnswerArgs {
                ask: bob_ask.id,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: bob_ask.act.effect,
            },
            &Direct {
                call: bob_rev_call,
                origin: &Origin::Host,
                actor: &bob_rev_actor,
                binding: &bob_rev_bind,
                local_write: true,
            },
        )
        .is_err(),
        "former Owner must fail even on Deny"
    );

    // 7. Withdrawn ask is refused on all replies.
    let w_t = h.next_time();
    let w_batch = core_checkin::withdraw(
        &h.gate.store.snapshot(),
        bob_ask.id,
        WithdrawReason::RunCancelled,
        &Here {
            machine: h.gate.machine,
            copy: h.gate.copy.storage,
            now: w_t.recording,
        },
    )
    .expect("withdraws");
    h.commit_batch("withdraw-ask", h.owner, w_batch, w_t)
        .expect("withdraw commits");
    let t_w = h.next_time();
    let read_w = h.gate.read_state(t_w);
    let ann_w_bind = binding_for(
        &read_w,
        &bob_ask,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        true,
    );
    let ann_w_call = CallId::of(&[ann_w_bind
        .call_name(OpeningChoice::Deny, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let ann_w_actor = prove_for(
        &h.gate,
        &read_w,
        ann_w_call,
        bob_ask.act.place,
        h.gate.present_signing_key(ann_w_call, t_w).unwrap(),
        &Origin::Host,
        t_w,
    );
    assert!(
        decide(
            &read_w,
            &call_ctx(h.owner, bob_ask.act.place, t_w, tid("withdrawn-deny")),
            &read_w.snapshot,
            &make_facts(&read_w, Some(owner_key), &direct_oa),
            &AnswerArgs {
                ask: bob_ask.id,
                reply: Reply::Deny,
                proof: ProofKind::ConfirmByHand,
                effect: bob_ask.act.effect,
            },
            &Direct {
                call: ann_w_call,
                origin: &Origin::Host,
                actor: &ann_w_actor,
                binding: &ann_w_bind,
                local_write: true,
            },
        )
        .is_err(),
        "withdrawn ask must be refused"
    );

    // 8. Requester put out -> ApproveAlways refused!
    let gone_ask = h.file_opening_ask(
        "req-gone",
        requester.id,
        PersonKind::Agent,
        BTreeSet::new(),
        None,
        world("home"),
        Reach::Vault,
        &[h.owner],
        false,
    );
    let _ = h.owner_done(
        Name::new("people.put_out"),
        &core_gate::core_body::part_b::people::PutOutArgs {
            person: requester.id,
            how: core_people::acts::PutOutHow::Remove,
        },
        vault_place(),
    );
    let t_g = h.next_time();
    let read_g = h.gate.read_state(t_g);
    let g_bind = binding_for(
        &read_g,
        &gone_ask,
        h.owner,
        PersonKind::Human,
        KEY_OPENED,
        false,
    );
    let g_call = CallId::of(&[g_bind
        .call_name(OpeningChoice::ApproveAlways, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let g_actor = prove_for(
        &h.gate,
        &read_g,
        g_call,
        gone_ask.act.place,
        h.gate.present_signing_key(g_call, t_g).unwrap(),
        &Origin::Host,
        t_g,
    );
    assert!(
        decide(
            &read_g,
            &call_ctx(h.owner, gone_ask.act.place, t_g, tid("gone-req-always")),
            &read_g.snapshot,
            &make_facts(&read_g, Some(owner_key), &direct_oa),
            &AnswerArgs {
                ask: gone_ask.id,
                reply: Reply::ApproveAlways,
                proof: ProofKind::ConfirmByHand,
                effect: gone_ask.act.effect,
            },
            &Direct {
                call: g_call,
                origin: &Origin::Host,
                actor: &g_actor,
                binding: &g_bind,
                local_write: false,
            },
        )
        .is_err(),
        "put-out requester must fail ApproveAlways"
    );
}

#[test]
fn opening_owner_decision() {
    test_self_hosted_human_owner_full_lifecycle();
    test_one_machine_store_no_root();
    test_hosted_risky_step_up_and_sudo();
    test_agent_owner_and_reaches_widening();
    test_sole_owner_program_ask();
    test_strict_live_checks_and_races();
}
