//! Issuer clients use the Gate for calls and a second disk reader for durable effects.
use core_base::{Id, Purpose, register::Name};
use core_gate::core_body::part_b::people;
use core_gate::meter::{Mode, Quote};
use core_gate::open::{FORMAT_STAMP, OpenArgs, Start, StoreAt};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times, tick::TickBudget};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::{ActInput, CompiledBody, Declaration};
use core_rows::scope::{Moment, Place};
use core_secret::{FileKey, Keystore};
use core_store::{FolderFiles, Relaxed, Store};
pub(super) use proofs_host::decode;
use serde::Serialize;
use std::sync::Arc;

pub(super) fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.meter"), &[s.as_bytes()])
}
pub(super) fn at(n: u64) -> Times {
    Times {
        authority: Moment(n),
        recording: Moment(n),
    }
}
pub(super) fn home() -> Place {
    Place::whole_world(id("home"))
}
pub(super) fn encode<T: Serialize>(a: &T) -> Vec<u8> {
    postcard::to_allocvec(a).unwrap()
}
#[track_caller]
pub(super) fn meter_refuses<T: std::fmt::Debug>(
    result: Result<T, core_base::register::Refusal>,
    expected: &str,
) {
    let refusal = result.unwrap_err();
    assert_eq!(refusal.word.as_str(), expected, "{refusal}");
}

#[track_caller]
pub(super) fn done(a: CallAnswer) -> (Vec<u8>, Receipt) {
    match a {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("{other:?}"),
    }
}
pub(super) fn owner_request(
    g: &Gate,
    call: CallId,
    verb: Name,
    input: &ActInput,
    place: Place,
    ms: u64,
) -> CallReq {
    CallReq {
        call,
        verb,
        input: input.encode(),
        presented: g.present_signing_key(call, at(ms)).unwrap(),
        place,
        for_whom: None,
    }
}
pub(super) fn host(g: &mut Gate, name: &str, verb: &str, args: Vec<u8>, ms: u64) -> Vec<u8> {
    let call = CallId::of(&[name.as_bytes()]);
    let input = ActInput {
        args,
        ..Default::default()
    };
    let place = core_vault::log::log_place();
    let req = owner_request(g, call, Name::parse(verb).unwrap(), &input, place, ms);
    done(g.call(req, at(ms))).0
}
pub(super) fn tick(g: &mut Gate, t: u64) {
    let report = g.tick(at(t), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

pub(super) struct Disk {
    root: tempfile::TempDir,
    key: Arc<FileKey>,
}
impl Disk {
    pub(super) fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let mut keys = Keystore::open(&root.path().join("keys")).unwrap();
        let (_, key) = keys
            .file_key_for_folder(&root.path().join("vault"))
            .unwrap();
        Self {
            root,
            key: Arc::new(key),
        }
    }
    pub(super) fn snapshot(&self) -> core_store::Snapshot {
        let reader = Relaxed {
            second_reader: true,
            ..Default::default()
        };
        let files = FolderFiles::new(&self.root.path().join("vault"));
        Store::open_on_relaxed(Arc::new(files), self.key.clone(), FORMAT_STAMP, reader)
            .unwrap()
            .0
            .snapshot()
    }

    pub(super) fn gate(
        &self,
        ms: u64,
        decl: Declaration,
        body: impl CompiledBody + Send + Sync + 'static,
        ports: Ports,
    ) -> Gate {
        let store = StoreAt::Folder(self.root.path().join("vault"));
        let keys = Keystore::open(&self.root.path().join("keys")).unwrap();
        OpenArgs::new(store, keys, at(ms))
            .start(Start::OwnersKey)
            .first_person("Anne")
            .compiled(vec![decl])
            .bodies(vec![Arc::new(body)])
            .ports(ports)
            .open()
            .unwrap()
    }
}
pub(super) fn install(mut gate: Gate, decl: Declaration) -> Gate {
    host(&mut gate, "install", "pack.install", decl.encode(), 1100);
    tick(&mut gate, 1110);
    gate
}

pub(super) struct Meter {
    pub buy: Name,
    pub unit: Name,
}

impl Meter {
    pub(super) fn line(self, g: &mut Gate, payer: Id, class: UnitClass) -> LineId {
        let spec = LineSpec {
            payer,
            unit: Unit::new(class, self.unit),
            place: home(),
            issuer: Some(MachineId(g.machine())),
        };
        decode(&host(g, "line", "line.open", encode(&spec), 1700))
    }
    pub(super) fn order(
        self,
        g: &Gate,
        l: LineId,
        client: &str,
        action: &str,
        amount: u64,
        ms: u64,
    ) -> (CallReq, Quote) {
        let call = CallId::of(&[client.as_bytes(), action.as_bytes()]);
        let input = ActInput {
            payer: Some(l.0),
            amount: Some(amount),
            args: action.as_bytes().to_vec(),
            ..Default::default()
        };
        let req = owner_request(g, call, self.buy, &input, home(), ms);
        let request = IssuerRequest {
            issuer: MachineId(g.machine()),
            generation: 1,
            hold: HoldRequest {
                line: l,
                amount,
                unit: Unit::new(UnitClass::Cash, self.unit),
                held_for: HeldFor::Act(call.0),
            },
        };
        let quote = Quote {
            request,
            effect: id(&format!("{client}:{action}")),
            client: MachineId(id(client)),
            person: g.first_person().unwrap().0,
            provider: "recording".into(),
            account: "shared".into(),
            parents: vec![],
            mode: Mode::Measured,
            quantum_ms: 1000,
            units: 1,
            restrictions: vec![],
        };
        (req, quote)
    }
}
pub(super) struct Device {
    pub(super) person: core_people::PersonId,
    keys: Keystore,
    key: core_secret::KeyHandle,
}

impl Device {
    pub(super) fn sign(&self, g: &Gate, req: &mut CallReq, ms: u64) {
        let msg = g.challenge_for(req.call, at(ms)).message();
        req.presented = core_people::Presented::Key {
            key: self.keys.public(&self.key).unwrap(),
            signature: self
                .keys
                .sign(&self.key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                .unwrap(),
        };
    }
}
pub(super) fn invite(g: &mut Gate) -> Device {
    let invitation = people::InviteArgs {
        kind: core_people::PersonKind::Human,
        label: "Bob".into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let link: core_gate::call::HandedValue = decode(&host(
        g,
        "invite",
        "people.invite",
        encode(&invitation),
        1200,
    ));
    let bob: people::Invited = decode(&link.answer);
    let secret = link.value.try_into().unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let call = CallId::of(&[b"accept"]);
    let msg =
        core_people::invitee::invitee_message(&g.challenge_for(call, at(1300)), &bob.invitation);
    let presented = core_people::Presented::Key {
        key: keys.public(&key).unwrap(),
        signature: keys
            .sign(&key, core_people::invitee::PURPOSE_INVITEE_PROOF, &msg)
            .unwrap(),
    };
    let accept = |signed| {
        let args = people::AcceptArgs {
            invitation: bob.invitation,
            secret,
            with: people::AcceptWith::Key {
                class: core_people::acts::KeyClass::Device,
                signed,
            },
        };
        CallReq {
            call,
            verb: people::ACCEPT_INVITE,
            presented: presented.clone(),
            input: proofs_host::openings::plain(&args).encode(),
            for_whom: None,
            place: core_vault::log::log_place(),
        }
    };
    let body = g.prepare_invitee_accept(&accept(None), at(1300)).unwrap();
    let signed = core_vault::SignedAct::sign(body, &keys, &key).unwrap();
    done(g.call(accept(Some(signed)), at(1300)));
    Device {
        person: bob.person,
        keys,
        key,
    }
}
