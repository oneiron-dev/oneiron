//! Gate-only `ModelChannel` resolution and immutable host registry tests.
//!
//! Exercises pinned stand-ins independently of any catalogue pack, with fresh in-memory
//! vault/machine state, no sockets or network, and exact invocation/payload observation.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::host::Ports;
use core_gate::host::model_channel::{
    ChannelKind, Facts, Link, ModelChannel, ModelPath, ModelPort, Registry, Session, Transport,
};
use core_grant::fold::FirstGrants;
use core_grant::{GrantPart, Reach, act_kinds, default_role_table};
use core_machine::pairing::{LinkAnswer, answer_pin, first_machine_draft, redeem, show_link};
use core_machine::{Handed, MachineClass, MachineId, MachinePart};
use core_pack_api::{
    ActContext, Answer, CompiledBody, ContentHash, CoreCalls, HookOutcome, HookPoint, Pin,
    PortCall, Version,
};
use core_people::{ActDraft, PeoplePart, PersonId, PersonKind, Rooting};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Stamp, View};
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_store::{Store, WriteHandle};
use core_vault::checkpoint::{PairingPin, QuorumPolicy};
use core_vault::{ActId, Ancestry, SignedAct, VaultId};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const MODEL_PORT: Name = Name::new("standin.model");
const GENERATE_OP: Name = Name::new("standin.model.generate");
const EMBED_OP: Name = Name::new("standin.model.embed");
const OUTSIDE_PORT: Name = Name::new("standin.outside");
const OUTSIDE_SEND: Name = Name::new("standin.outside.send");
const EXTRA_OUTSIDE: Name = Name::new("standin.outside.extra");
const ENTRY_FILL: Name = Name::new("standin.fill");
const ENTRY_OTHER: Name = Name::new("standin.other_entry");
const PACK_INPROC: Name = Name::new("standin.inproc");
const PACK_SUPERVISED: Name = Name::new("standin.supervised");
const PACK_PAIRED: Name = Name::new("standin.paired");
const PACK_EXTERNAL: Name = Name::new("standin.external");
const PACK_OTHER: Name = Name::new("standin.unlinked");
const UNUSED_WORD: Name = Name::new("standin.unused");

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("test.model_channel"), &[label.as_bytes()])
}

fn pin_of(pack: Name, minor: u32, tag: &[u8]) -> Pin {
    Pin {
        name: pack,
        version: Version::new(1, minor, 0),
        hash: ContentHash::of(tag),
    }
}

struct StandInBody {
    pin: Pin,
}

impl StandInBody {
    fn new(pin: Pin) -> Arc<dyn CompiledBody + Send + Sync> {
        Arc::new(Self { pin })
    }
}

impl CompiledBody for StandInBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Err(Refusal::new(
            UNUSED_WORD,
            "stand-in body is not called directly",
        ))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct RecordingModelPort {
    reply: Vec<u8>,
    calls: Mutex<Vec<(Id, Vec<u8>)>>,
}

impl RecordingModelPort {
    fn new(reply: &[u8]) -> Arc<Self> {
        Arc::new(Self {
            reply: reply.to_vec(),
            calls: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> Vec<(Id, Vec<u8>)> {
        self.calls.lock().expect("lock calls").clone()
    }
}

impl ModelPort for RecordingModelPort {
    fn accept(&self, generation: Id, bytes: &[u8]) -> Option<Vec<u8>> {
        self.calls
            .lock()
            .expect("lock calls")
            .push((generation, bytes.to_vec()));
        Some(self.reply.clone())
    }
}

struct RecordingHttpPort {
    answer: Vec<u8>,
    calls: Mutex<Vec<(Id, Vec<u8>)>>,
}

impl RecordingHttpPort {
    fn new(answer: &[u8]) -> Arc<Self> {
        Arc::new(Self {
            answer: answer.to_vec(),
            calls: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> Vec<(Id, Vec<u8>)> {
        self.calls.lock().expect("lock calls").clone()
    }
}

impl OutsidePort for RecordingHttpPort {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.calls
            .lock()
            .expect("lock calls")
            .push((act, request.to_vec()));
        SendOutcome::Sent {
            answer: self.answer.clone(),
        }
    }

    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

fn fixed_attest(
    session: Option<Session>,
) -> Option<Arc<dyn Fn() -> Option<Session> + Send + Sync>> {
    Some(Arc::new(move || session.clone()))
}

fn live_attest(
    state: Arc<Mutex<Option<Session>>>,
) -> Option<Arc<dyn Fn() -> Option<Session> + Send + Sync>> {
    Some(Arc::new(move || {
        state.lock().expect("lock session").clone()
    }))
}

fn runtime_path(pack: Name, tag: &[u8], port: Arc<RecordingModelPort>) -> ModelPath {
    let pin = pin_of(pack.clone(), 0, tag);
    ModelPath {
        call: PortCall::new(MODEL_PORT, GENERATE_OP).filled_by(pack),
        entry: ENTRY_FILL,
        pin: pin.clone(),
        body: StandInBody::new(pin),
        transport: Transport::Runtime(port),
        outside: Vec::new(),
    }
}

fn http_path(pack: Name, tag: &[u8], port: Arc<RecordingHttpPort>) -> ModelPath {
    let pin = pin_of(pack.clone(), 0, tag);
    ModelPath {
        call: PortCall::new(MODEL_PORT, GENERATE_OP).filled_by(pack),
        entry: ENTRY_FILL,
        pin: pin.clone(),
        body: StandInBody::new(pin),
        transport: Transport::Http(port),
        outside: Vec::new(),
    }
}

fn dispatch_runtime(
    registry: &Registry,
    bound: ModelChannel,
    facts: &Facts<'_>,
    payload: &[u8],
) -> Option<(Id, Vec<u8>)> {
    registry.with_channel(bound, facts, |transport, generation| match transport {
        Transport::Runtime(port) => (
            generation,
            port.accept(generation, payload).expect("runtime reply"),
        ),
        Transport::Http(_) => panic!("expected runtime transport"),
    })
}

fn dispatch_http(
    registry: &Registry,
    bound: ModelChannel,
    facts: &Facts<'_>,
    payload: &[u8],
) -> Option<(Id, Vec<u8>)> {
    registry.with_channel(bound, facts, |transport, generation| match transport {
        Transport::Http(port) => match port.send(generation, payload) {
            SendOutcome::Sent { answer } => (generation, answer),
            other => panic!("unexpected send outcome: {other:?}"),
        },
        Transport::Runtime(_) => panic!("expected http transport"),
    })
}

struct VaultRig {
    vault: VaultId,
    owner: PersonId,
    other_person: PersonId,
    keystore: Keystore,
    owner_key: KeyHandle,
    home: MachineId,
    rooting: Rooting,
    people: PeoplePart,
    grants: GrantPart,
    machines: MachinePart,
    acts: Vec<SignedAct>,
    head: Option<ActId>,
    seqs: BTreeMap<PublicKey, u64>,
    store: Store,
    writer: WriteHandle,
    next_challenge: u8,
}

impl VaultRig {
    fn new() -> Self {
        let mut keystore = Keystore::in_memory();
        let owner_key = keystore.generate();
        let owner_pub = keystore.public(&owner_key).expect("owner public");
        let home_key = keystore.generate();
        let home_pub = keystore.public(&home_key).expect("home public");
        let other_key = keystore.generate();
        let other_pub = keystore.public(&other_key).expect("other public");

        let vault = VaultId::of(&[b"standin-vault"]);
        let owner = PersonId::of(&[b"owner-person"]);
        let other_person = PersonId::of(&[b"other-person"]);
        let home = MachineId::of_key(&home_pub);

        let mut people = PeoplePart::default();
        people.admit(owner, PersonKind::Human);
        people.bind_key(owner, owner_pub);
        people.admit(other_person, PersonKind::Human);
        people.bind_key(other_person, other_pub);

        let (store, writer) = Store::open_in_memory();
        let mut rig = Self {
            vault,
            owner,
            other_person,
            keystore,
            owner_key,
            home,
            rooting: Rooting::SelfHosted { root: owner_pub },
            people,
            grants: GrantPart::default(),
            machines: MachinePart::default(),
            acts: Vec::new(),
            head: None,
            seqs: BTreeMap::new(),
            store,
            writer,
            next_challenge: 1,
        };

        let first_grants = ActDraft::of(
            act_kinds::FIRST_GRANTS,
            &FirstGrants::of_build(owner, Vec::new()),
        );
        let signed = rig.sign_as_owner(first_grants);
        rig.fold_grant(&signed);

        let first_machine =
            first_machine_draft(&rig.keystore, &home_key, vault, owner, MachineClass::Yours)
                .expect("first machine draft");
        let signed = rig.sign_as_owner(first_machine);
        rig.fold_machine(&signed);
        rig
    }

    fn sign_as_owner(&mut self, draft: ActDraft) -> SignedAct {
        let signer = self.keystore.public(&self.owner_key).expect("owner key");
        let seq = self.seqs.entry(signer).or_insert(0);
        *seq += 1;
        let parents = self.head.into_iter().collect();
        let body = draft.body(Some(self.vault), signer, *seq, parents, Moment(10));
        SignedAct::sign(body, &self.keystore, &self.owner_key).expect("signed act")
    }

    fn fold_grant(&mut self, act: &SignedAct) {
        let ancestry = Ancestry::of(self.acts.iter().chain(std::iter::once(act)));
        let history = ancestry.ancestors(&act.id());
        core_grant::fold_act(
            &mut self.grants,
            act,
            &self.people,
            &default_role_table(),
            &ParentChain::default(),
            &history,
        )
        .expect("fold grant");
        self.acts.push(act.clone());
        self.head = Some(act.id());
    }

    fn fold_machine(&mut self, act: &SignedAct) {
        let ancestry = Ancestry::of(self.acts.iter().chain(std::iter::once(act)));
        let handed = Handed::new(self.rooting, &self.people, &self.grants, &ancestry);
        core_machine::fold_act(&mut self.machines, act, &handed).expect("fold machine");
        self.acts.push(act.clone());
        self.head = Some(act.id());
    }

    fn apply_batch(&mut self, batch: Batch) {
        let stamp = Stamp {
            who: self.owner.id(),
            when: Moment(10),
            basis: test_id("pairing-basis"),
            machine: self.home.id(),
        };
        let change = Change::from_batch(batch, &stamp);
        self.writer.apply(change).expect("apply batch");
    }

    fn pair_machine(&mut self, answer: Option<LinkAnswer>) -> MachineId {
        let challenge = [self.next_challenge; 32];
        self.next_challenge += 1;
        let owner_pub = self.keystore.public(&self.owner_key).expect("owner pub");
        let pin = PairingPin {
            vault: self.vault,
            checkpoint: None,
            quorum: QuorumPolicy::owner_roots([owner_pub]),
        };
        let place = Place::whole_world(test_id("world-home"));
        let (link, batch) = show_link(
            &self.store.snapshot(),
            &self.machines,
            self.home,
            challenge,
            pin,
            Reach::Vault,
            answer,
            None,
            Moment(5),
            place,
        )
        .expect("show link");
        self.apply_batch(batch);

        let peer_key = self.keystore.generate();
        let reply = answer_pin(&self.keystore, &peer_key, &link.offer()).expect("answer pin");
        let redeemed = redeem(&self.store.snapshot(), self.home, &reply).expect("redeem");
        self.apply_batch(redeemed.batch);

        for draft in redeemed.acts {
            let is_give = draft.kind == act_kinds::GIVE;
            let signed = self.sign_as_owner(draft);
            if is_give {
                self.fold_grant(&signed);
            } else {
                self.fold_machine(&signed);
            }
        }
        redeemed.machine
    }
}

fn check_default_closed(rig: &VaultRig) {
    let port = RecordingModelPort::new(b"never");
    let path = runtime_path(PACK_INPROC, b"inproc-v1", port.clone());
    let ports = Ports::default();
    let facts = Facts {
        path: &path,
        vault: rig.vault.id(),
        owner: rig.owner,
        machines: &rig.machines,
    };
    assert!(ports.model_channels.resolve(&facts).is_none());
    assert!(port.calls().is_empty());
}

fn check_four_channels_and_live_handoff(rig: &VaultRig, yours_peer: MachineId) {
    let inproc_port = RecordingModelPort::new(b"inproc-ok");
    let sup_port = RecordingModelPort::new(b"supervised-ok");
    let paired_port = RecordingModelPort::new(b"paired-ok");
    let http_port = RecordingHttpPort::new(b"external-ok");

    let inproc_path = runtime_path(PACK_INPROC, b"inproc-v1", inproc_port.clone());
    let sup_path = runtime_path(PACK_SUPERVISED, b"sup-v1", sup_port.clone());
    let paired_path = runtime_path(PACK_PAIRED, b"paired-v1", paired_port.clone());
    let mut ext_path = http_path(PACK_EXTERNAL, b"ext-v1", http_port.clone());
    ext_path
        .outside
        .push(PortCall::new(OUTSIDE_PORT, OUTSIDE_SEND));

    let ext_dest = test_id("external-dest-a");
    let gen_inproc = test_id("gen-inproc-1");
    let gen_sup = test_id("gen-sup-1");
    let gen_paired = test_id("gen-paired-1");
    let gen_ext = test_id("gen-ext-1");
    let vault = rig.vault.id();

    let registry = Registry::new(vec![
        Link {
            path: inproc_path.clone(),
            expected: ChannelKind::InProcess,
            attest: fixed_attest(Some(Session {
                vault,
                generation: gen_inproc,
                kind: ChannelKind::InProcess,
                transport: inproc_path.transport.clone(),
            })),
        },
        Link {
            path: sup_path.clone(),
            expected: ChannelKind::Supervised,
            attest: fixed_attest(Some(Session {
                vault,
                generation: gen_sup,
                kind: ChannelKind::Supervised,
                transport: sup_path.transport.clone(),
            })),
        },
        Link {
            path: paired_path.clone(),
            expected: ChannelKind::Paired(yours_peer),
            attest: fixed_attest(Some(Session {
                vault,
                generation: gen_paired,
                kind: ChannelKind::Paired(yours_peer),
                transport: paired_path.transport.clone(),
            })),
        },
        Link {
            path: ext_path.clone(),
            expected: ChannelKind::External(ext_dest),
            attest: fixed_attest(Some(Session {
                vault,
                generation: gen_ext,
                kind: ChannelKind::External(ext_dest),
                transport: ext_path.transport.clone(),
            })),
        },
    ]);
    let ports = Ports {
        model_channels: registry,
        ..Ports::default()
    };

    let f_inproc = Facts {
        path: &inproc_path,
        vault,
        owner: rig.owner,
        machines: &rig.machines,
    };
    let c_inproc = ports.model_channels.resolve(&f_inproc).expect("inproc");
    assert_eq!(c_inproc.kind(), ChannelKind::InProcess);
    assert!(ports.model_channels.revalidate(&c_inproc, &f_inproc));
    assert_eq!(
        dispatch_runtime(&ports.model_channels, c_inproc, &f_inproc, b"q-inproc"),
        Some((gen_inproc, b"inproc-ok".to_vec()))
    );
    assert_eq!(
        inproc_port.calls(),
        vec![(gen_inproc, b"q-inproc".to_vec())]
    );

    let f_sup = Facts {
        path: &sup_path,
        vault,
        owner: rig.owner,
        machines: &rig.machines,
    };
    let c_sup = ports.model_channels.resolve(&f_sup).expect("supervised");
    assert_eq!(c_sup.kind(), ChannelKind::Supervised);
    assert!(ports.model_channels.revalidate(&c_sup, &f_sup));
    assert_eq!(
        dispatch_runtime(&ports.model_channels, c_sup, &f_sup, b"q-sup"),
        Some((gen_sup, b"supervised-ok".to_vec()))
    );
    assert_eq!(sup_port.calls(), vec![(gen_sup, b"q-sup".to_vec())]);

    let f_paired = Facts {
        path: &paired_path,
        vault,
        owner: rig.owner,
        machines: &rig.machines,
    };
    let c_paired = ports
        .model_channels
        .resolve(&f_paired)
        .expect("paired yours");
    assert_eq!(c_paired.kind(), ChannelKind::Paired(yours_peer));
    assert!(ports.model_channels.revalidate(&c_paired, &f_paired));
    assert_eq!(
        dispatch_runtime(&ports.model_channels, c_paired, &f_paired, b"q-paired"),
        Some((gen_paired, b"paired-ok".to_vec()))
    );
    assert_eq!(
        paired_port.calls(),
        vec![(gen_paired, b"q-paired".to_vec())]
    );

    let f_ext = Facts {
        path: &ext_path,
        vault,
        owner: rig.owner,
        machines: &rig.machines,
    };
    let c_ext = ports.model_channels.resolve(&f_ext).expect("external");
    assert_eq!(c_ext.kind(), ChannelKind::External(ext_dest));
    assert!(ports.model_channels.revalidate(&c_ext, &f_ext));
    assert_eq!(
        dispatch_http(&ports.model_channels, c_ext, &f_ext, b"q-ext"),
        Some((gen_ext, b"external-ok".to_vec()))
    );
    assert_eq!(http_port.calls(), vec![(gen_ext, b"q-ext".to_vec())]);
}

fn check_build_identity_and_unclassified(rig: &VaultRig) {
    let port = RecordingModelPort::new(b"should-not-run");
    let other_port = RecordingModelPort::new(b"other-port");
    let path = runtime_path(PACK_INPROC, b"pinned-v1", port.clone());
    let vault = rig.vault.id();
    let generation = test_id("gen-id-1");

    let registry = Registry::new(vec![Link {
        path: path.clone(),
        expected: ChannelKind::InProcess,
        attest: fixed_attest(Some(Session {
            vault,
            generation,
            kind: ChannelKind::InProcess,
            transport: path.transport.clone(),
        })),
    }]);

    // Self-reported pin on a different compiled body instance must be rejected.
    let mut impostor_body = path.clone();
    impostor_body.body = StandInBody::new(path.pin.clone());
    assert!(
        registry
            .resolve(&Facts {
                path: &impostor_body,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    // Same body object with altered installed pin (version or hash) must be rejected.
    let mut wrong_version = path.clone();
    wrong_version.pin.version = Version::new(2, 0, 0);
    assert!(
        registry
            .resolve(&Facts {
                path: &wrong_version,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    let mut wrong_hash = path.clone();
    wrong_hash.pin.hash = ContentHash::of(b"tampered-bytes");
    assert!(
        registry
            .resolve(&Facts {
                path: &wrong_hash,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    // Unclassified operation, wrong filler, missing filler, wrong entry, swapped transport.
    let mut wrong_op = path.clone();
    wrong_op.call.operation = EMBED_OP;
    let mut wrong_filler = path.clone();
    wrong_filler.call.filler = Some(PACK_OTHER);
    let mut no_filler = path.clone();
    no_filler.call.filler = None;
    let mut wrong_entry = path.clone();
    wrong_entry.entry = ENTRY_OTHER;
    let mut wrong_transport = path.clone();
    wrong_transport.transport = Transport::Runtime(other_port.clone());

    for bad in [
        &wrong_op,
        &wrong_filler,
        &no_filler,
        &wrong_entry,
        &wrong_transport,
    ] {
        assert!(
            registry
                .resolve(&Facts {
                    path: bad,
                    vault,
                    owner: rig.owner,
                    machines: &rig.machines,
                })
                .is_none()
        );
    }

    // Even when linked, filler mismatch or unfilled call or mismatched body.pin() is rejected.
    let mut mismatched_link_path = path.clone();
    mismatched_link_path.pin = pin_of(PACK_INPROC, 9, b"mismatched-pin");
    let mut unfilled_link_path = path.clone();
    unfilled_link_path.call.filler = None;
    let mut wrong_filler_link_path = path.clone();
    wrong_filler_link_path.call.filler = Some(PACK_OTHER);

    for invalid_path in [
        &mismatched_link_path,
        &unfilled_link_path,
        &wrong_filler_link_path,
    ] {
        let reg = Registry::new(vec![Link {
            path: invalid_path.clone(),
            expected: ChannelKind::InProcess,
            attest: fixed_attest(Some(Session {
                vault,
                generation,
                kind: ChannelKind::InProcess,
                transport: invalid_path.transport.clone(),
            })),
        }]);
        assert!(
            reg.resolve(&Facts {
                path: invalid_path,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
        );
    }

    // Ambiguous duplicate registration must not resolve or pick arbitrarily.
    let dup_reg = Registry::new(vec![
        Link {
            path: path.clone(),
            expected: ChannelKind::InProcess,
            attest: None,
        },
        Link {
            path: path.clone(),
            expected: ChannelKind::InProcess,
            attest: fixed_attest(Some(Session {
                vault,
                generation,
                kind: ChannelKind::InProcess,
                transport: path.transport.clone(),
            })),
        },
    ]);
    assert!(
        dup_reg
            .resolve(&Facts {
                path: &path,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    assert!(port.calls().is_empty());
    assert!(other_port.calls().is_empty());
}

fn check_attestor_transport_and_outside_rules(rig: &VaultRig, yours_peer: MachineId) {
    let vault = rig.vault.id();
    let generation = test_id("gen-rules-1");
    let rt_a = RecordingModelPort::new(b"rt-a");
    let rt_b = RecordingModelPort::new(b"rt-b");
    let http_a = RecordingHttpPort::new(b"http-a");
    let http_b = RecordingHttpPort::new(b"http-b");

    // Absent attestor cannot resolve or dispatch.
    let no_attest_path = runtime_path(PACK_INPROC, b"no-attest", rt_a.clone());
    let no_attest_reg = Registry::new(vec![Link {
        path: no_attest_path.clone(),
        expected: ChannelKind::InProcess,
        attest: None,
    }]);
    assert!(
        no_attest_reg
            .resolve(&Facts {
                path: &no_attest_path,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    // Attestor that signs a status with a different transport object must be rejected.
    let swapped_sess_path = runtime_path(PACK_SUPERVISED, b"swapped", rt_a.clone());
    let swapped_sess_reg = Registry::new(vec![Link {
        path: swapped_sess_path.clone(),
        expected: ChannelKind::Supervised,
        attest: fixed_attest(Some(Session {
            vault,
            generation,
            kind: ChannelKind::Supervised,
            transport: Transport::Runtime(rt_b.clone()),
        })),
    }]);
    assert!(
        swapped_sess_reg
            .resolve(&Facts {
                path: &swapped_sess_path,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    // Ordinary HTTP outside port can attest External, never Paired, InProcess or Supervised.
    let http_for_home = http_path(PACK_PAIRED, b"http-home", http_a.clone());
    for forbidden_kind in [
        ChannelKind::Paired(yours_peer),
        ChannelKind::InProcess,
        ChannelKind::Supervised,
    ] {
        let reg = Registry::new(vec![Link {
            path: http_for_home.clone(),
            expected: forbidden_kind,
            attest: fixed_attest(Some(Session {
                vault,
                generation,
                kind: forbidden_kind,
                transport: http_for_home.transport.clone(),
            })),
        }]);
        assert!(
            reg.resolve(&Facts {
                path: &http_for_home,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
        );
    }

    // External rejects mismatched destination, swapped HTTP port, and undeclared outside calls.
    let ext_dest_a = test_id("ext-dest-a");
    let ext_dest_b = test_id("ext-dest-b");
    let mut ext_path = http_path(PACK_EXTERNAL, b"ext-strict", http_a.clone());
    ext_path
        .outside
        .push(PortCall::new(OUTSIDE_PORT, OUTSIDE_SEND));

    let wrong_dest_reg = Registry::new(vec![Link {
        path: ext_path.clone(),
        expected: ChannelKind::External(ext_dest_a),
        attest: fixed_attest(Some(Session {
            vault,
            generation,
            kind: ChannelKind::External(ext_dest_b),
            transport: ext_path.transport.clone(),
        })),
    }]);
    assert!(
        wrong_dest_reg
            .resolve(&Facts {
                path: &ext_path,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    let wrong_http_reg = Registry::new(vec![Link {
        path: ext_path.clone(),
        expected: ChannelKind::External(ext_dest_a),
        attest: fixed_attest(Some(Session {
            vault,
            generation,
            kind: ChannelKind::External(ext_dest_a),
            transport: Transport::Http(http_b.clone()),
        })),
    }]);
    assert!(
        wrong_http_reg
            .resolve(&Facts {
                path: &ext_path,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    let pinned_outside_reg = Registry::new(vec![Link {
        path: ext_path.clone(),
        expected: ChannelKind::External(ext_dest_a),
        attest: fixed_attest(Some(Session {
            vault,
            generation,
            kind: ChannelKind::External(ext_dest_a),
            transport: ext_path.transport.clone(),
        })),
    }]);
    let mut extra_outside = ext_path.clone();
    extra_outside
        .outside
        .push(PortCall::new(OUTSIDE_PORT, EXTRA_OUTSIDE));
    assert!(
        pinned_outside_reg
            .resolve(&Facts {
                path: &extra_outside,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    // External link with empty linked.outside must still reject an unlisted outside send
    // (resolve returns None, revalidate/with_channel reject, and zero HTTP calls occur).
    let empty_outside_path = http_path(PACK_EXTERNAL, b"ext-empty-outside", http_a.clone());
    let empty_outside_reg = Registry::new(vec![Link {
        path: empty_outside_path.clone(),
        expected: ChannelKind::External(ext_dest_a),
        attest: fixed_attest(Some(Session {
            vault,
            generation,
            kind: ChannelKind::External(ext_dest_a),
            transport: empty_outside_path.transport.clone(),
        })),
    }]);
    let mut unlisted_outside = empty_outside_path.clone();
    unlisted_outside
        .outside
        .push(PortCall::new(OUTSIDE_PORT, OUTSIDE_SEND));
    let unlisted_facts = Facts {
        path: &unlisted_outside,
        vault,
        owner: rig.owner,
        machines: &rig.machines,
    };
    assert!(empty_outside_reg.resolve(&unlisted_facts).is_none());

    let empty_facts = Facts {
        path: &empty_outside_path,
        vault,
        owner: rig.owner,
        machines: &rig.machines,
    };
    let bound_empty = empty_outside_reg
        .resolve(&empty_facts)
        .expect("external link with empty linked.outside allows empty current.outside");
    assert_eq!(bound_empty.kind(), ChannelKind::External(ext_dest_a));
    assert!(!empty_outside_reg.revalidate(&bound_empty, &unlisted_facts));
    assert!(
        dispatch_http(
            &empty_outside_reg,
            bound_empty,
            &unlisted_facts,
            b"unlisted"
        )
        .is_none()
    );
    assert!(http_a.calls().is_empty());

    // Local/home paths (InProcess, Supervised, Paired) with any outside continuation are rejected.
    let outside_cont = vec![PortCall::new(OUTSIDE_PORT, OUTSIDE_SEND)];
    for kind in [
        ChannelKind::InProcess,
        ChannelKind::Supervised,
        ChannelKind::Paired(yours_peer),
    ] {
        let clean_path = runtime_path(PACK_INPROC, b"local-outside", rt_a.clone());
        let mut leaky_facts_path = clean_path.clone();
        leaky_facts_path.outside = outside_cont.clone();

        let reg_clean_link = Registry::new(vec![Link {
            path: clean_path.clone(),
            expected: kind,
            attest: fixed_attest(Some(Session {
                vault,
                generation,
                kind,
                transport: clean_path.transport.clone(),
            })),
        }]);
        assert!(
            reg_clean_link
                .resolve(&Facts {
                    path: &leaky_facts_path,
                    vault,
                    owner: rig.owner,
                    machines: &rig.machines,
                })
                .is_none()
        );

        let reg_leaky_link = Registry::new(vec![Link {
            path: leaky_facts_path.clone(),
            expected: kind,
            attest: fixed_attest(Some(Session {
                vault,
                generation,
                kind,
                transport: leaky_facts_path.transport.clone(),
            })),
        }]);
        assert!(
            reg_leaky_link
                .resolve(&Facts {
                    path: &clean_path,
                    vault,
                    owner: rig.owner,
                    machines: &rig.machines,
                })
                .is_none()
        );
    }

    assert!(rt_a.calls().is_empty());
    assert!(rt_b.calls().is_empty());
    assert!(http_a.calls().is_empty());
    assert!(http_b.calls().is_empty());
}

fn check_paired_standing_class_owner_and_revocation(
    rig: &mut VaultRig,
    yours_peer: MachineId,
    rented_peer: MachineId,
    other_owner_peer: MachineId,
    unanswered_peer: MachineId,
) {
    let vault = rig.vault.id();
    let unknown_key = rig.keystore.generate();
    let unknown_peer = MachineId::of_key(&rig.keystore.public(&unknown_key).expect("unknown key"));
    let rt_port = RecordingModelPort::new(b"paired-answer");
    let http_port = RecordingHttpPort::new(b"fallback-http");
    let gen_1 = test_id("paired-gen-1");

    // Non-Yours, wrong-owner, unanswered, or unknown peers must never resolve as Paired.
    for rejected_peer in [rented_peer, other_owner_peer, unanswered_peer, unknown_peer] {
        let path = runtime_path(PACK_PAIRED, b"paired-check", rt_port.clone());
        let ext_path = ModelPath {
            transport: Transport::Http(http_port.clone()),
            ..path.clone()
        };
        let ext_dest = test_id("no-quiet-fallback");
        let reg = Registry::new(vec![
            Link {
                path: path.clone(),
                expected: ChannelKind::Paired(rejected_peer),
                attest: fixed_attest(Some(Session {
                    vault,
                    generation: gen_1,
                    kind: ChannelKind::Paired(rejected_peer),
                    transport: path.transport.clone(),
                })),
            },
            Link {
                path: ext_path.clone(),
                expected: ChannelKind::External(ext_dest),
                attest: fixed_attest(Some(Session {
                    vault,
                    generation: gen_1,
                    kind: ChannelKind::External(ext_dest),
                    transport: ext_path.transport.clone(),
                })),
            },
        ]);
        assert!(
            reg.resolve(&Facts {
                path: &path,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
        );
    }

    // Wrong vault or failed home claim attempting to switch kind/transport must be rejected.
    let path = runtime_path(PACK_PAIRED, b"paired-vault", rt_port.clone());
    let wrong_vault_reg = Registry::new(vec![Link {
        path: path.clone(),
        expected: ChannelKind::Paired(yours_peer),
        attest: fixed_attest(Some(Session {
            vault: test_id("other-vault"),
            generation: gen_1,
            kind: ChannelKind::Paired(yours_peer),
            transport: path.transport.clone(),
        })),
    }]);
    assert!(
        wrong_vault_reg
            .resolve(&Facts {
                path: &path,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    let switched_kind_reg = Registry::new(vec![Link {
        path: path.clone(),
        expected: ChannelKind::Paired(yours_peer),
        attest: fixed_attest(Some(Session {
            vault,
            generation: gen_1,
            kind: ChannelKind::External(test_id("sneaky-ext")),
            transport: Transport::Http(http_port.clone()),
        })),
    }]);
    assert!(
        switched_kind_reg
            .resolve(&Facts {
                path: &path,
                vault,
                owner: rig.owner,
                machines: &rig.machines,
            })
            .is_none()
    );

    // Live revocation: resolve while peer is in, then remove peer -> revalidate & with_channel fail.
    let live_reg = Registry::new(vec![Link {
        path: path.clone(),
        expected: ChannelKind::Paired(yours_peer),
        attest: fixed_attest(Some(Session {
            vault,
            generation: gen_1,
            kind: ChannelKind::Paired(yours_peer),
            transport: path.transport.clone(),
        })),
    }]);
    let before = Facts {
        path: &path,
        vault,
        owner: rig.owner,
        machines: &rig.machines,
    };
    let bound = live_reg.resolve(&before).expect("valid before removal");
    assert!(live_reg.revalidate(&bound, &before));

    let mut after_machines = rig.machines.clone();
    after_machines.remove(&yours_peer);
    let after = Facts {
        path: &path,
        vault,
        owner: rig.owner,
        machines: &after_machines,
    };
    assert!(!live_reg.revalidate(&bound, &after));
    assert!(dispatch_runtime(&live_reg, bound, &after, b"must-not-send").is_none());
    assert!(live_reg.resolve(&after).is_none());
    assert!(rt_port.calls().is_empty());
    assert!(http_port.calls().is_empty());
}

fn check_generation_rotation_and_witness_isolation(rig: &VaultRig) {
    let vault = rig.vault.id();
    let rt_port = RecordingModelPort::new(b"gen-reply");
    let path = runtime_path(PACK_SUPERVISED, b"sup-gen", rt_port.clone());
    let gen_1 = test_id("sup-gen-1");
    let gen_2 = test_id("sup-gen-2");

    let live_state = Arc::new(Mutex::new(Some(Session {
        vault,
        generation: gen_1,
        kind: ChannelKind::Supervised,
        transport: path.transport.clone(),
    })));
    let reg_a = Registry::new(vec![Link {
        path: path.clone(),
        expected: ChannelKind::Supervised,
        attest: live_attest(live_state.clone()),
    }]);
    let reg_b = Registry::new(vec![Link {
        path: path.clone(),
        expected: ChannelKind::Supervised,
        attest: live_attest(live_state.clone()),
    }]);

    let facts = Facts {
        path: &path,
        vault,
        owner: rig.owner,
        machines: &rig.machines,
    };
    let bound_1 = reg_a.resolve(&facts).expect("resolve gen_1");
    assert!(reg_a.revalidate(&bound_1, &facts));

    // Witness from registry A cannot validate or dispatch on registry B.
    assert!(!reg_b.revalidate(&bound_1, &facts));

    // Witness cannot revalidate if owner, vault or outside continuations change.
    let other_owner_facts = Facts {
        path: &path,
        vault,
        owner: rig.other_person,
        machines: &rig.machines,
    };
    assert!(!reg_a.revalidate(&bound_1, &other_owner_facts));

    let other_vault_facts = Facts {
        path: &path,
        vault: test_id("different-vault"),
        owner: rig.owner,
        machines: &rig.machines,
    };
    assert!(!reg_a.revalidate(&bound_1, &other_vault_facts));

    let mut leaky = path.clone();
    leaky
        .outside
        .push(PortCall::new(OUTSIDE_PORT, OUTSIDE_SEND));
    let leaky_facts = Facts {
        path: &leaky,
        vault,
        owner: rig.owner,
        machines: &rig.machines,
    };
    assert!(!reg_a.revalidate(&bound_1, &leaky_facts));

    // Rotating the live session generation invalidates bound_1 and blocks handoff.
    *live_state.lock().expect("lock state") = Some(Session {
        vault,
        generation: gen_2,
        kind: ChannelKind::Supervised,
        transport: path.transport.clone(),
    });
    assert!(!reg_a.revalidate(&bound_1, &facts));
    assert!(dispatch_runtime(&reg_a, bound_1, &facts, b"stale-gen").is_none());
    assert!(rt_port.calls().is_empty());

    // Dropping the live session invalidates a newly bound witness as well.
    let bound_2 = reg_a.resolve(&facts).expect("resolve gen_2");
    assert!(reg_a.revalidate(&bound_2, &facts));
    *live_state.lock().expect("lock state") = None;
    assert!(!reg_a.revalidate(&bound_2, &facts));
    assert!(dispatch_runtime(&reg_a, bound_2, &facts, b"offline-gen").is_none());
    assert!(rt_port.calls().is_empty());

    // Restoring gen_2 allows a fresh witness to dispatch once with exact gen_2.
    *live_state.lock().expect("lock state") = Some(Session {
        vault,
        generation: gen_2,
        kind: ChannelKind::Supervised,
        transport: path.transport.clone(),
    });
    let bound_3 = reg_a.resolve(&facts).expect("resolve gen_2 again");
    assert!(reg_b.with_channel(bound_3, &facts, |_, _| ()).is_none());
    assert!(rt_port.calls().is_empty());

    let bound_4 = reg_a.resolve(&facts).expect("resolve gen_2 for handoff");
    assert_eq!(
        dispatch_runtime(&reg_a, bound_4, &facts, b"fresh-gen-2"),
        Some((gen_2, b"gen-reply".to_vec()))
    );
    assert_eq!(rt_port.calls(), vec![(gen_2, b"fresh-gen-2".to_vec())]);
}

#[test]
fn gate_proves_the_model_channel() {
    let mut rig = VaultRig::new();
    let yours_peer = rig.pair_machine(Some(LinkAnswer {
        owner: rig.owner,
        class: MachineClass::Yours,
    }));
    let rented_peer = rig.pair_machine(Some(LinkAnswer {
        owner: rig.owner,
        class: MachineClass::Rented,
    }));
    let other_owner_peer = rig.pair_machine(Some(LinkAnswer {
        owner: rig.other_person,
        class: MachineClass::Yours,
    }));
    let unanswered_peer = rig.pair_machine(None);

    check_default_closed(&rig);
    check_four_channels_and_live_handoff(&rig, yours_peer);
    check_build_identity_and_unclassified(&rig);
    check_attestor_transport_and_outside_rules(&rig, yours_peer);
    check_paired_standing_class_owner_and_revocation(
        &mut rig,
        yours_peer,
        rented_peer,
        other_owner_peer,
        unanswered_peer,
    );
    check_generation_rotation_and_witness_isolation(&rig);
}
