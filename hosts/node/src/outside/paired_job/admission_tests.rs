//! Offline CPU admission, real transient Engine keys, no host effects.
use super::cpu::{Access, Admission, Grant, Journal, Slot};
use super::v2::{self, Body, Fence, Header, Job, Plan, bytes, digest};
use super::*;

fn id(i: u8) -> Id {
    Id::of(Purpose::new("test.paired_job.cpu"), &[&[i]])
}
fn hash(i: u8) -> ContentHash {
    ContentHash::of(&[i])
}
const INPUT: &[u8] = b"fixed test input";

struct Memory {
    slot: Slot,
    requests: BTreeSet<Id>,
    nonces: BTreeSet<[u8; 32]>,
    fail: bool,
}
impl Journal for Memory {
    fn slot(&self) -> &Slot {
        &self.slot
    }
    fn commit(&mut self, h: &Header, _: u64, next: Slot) -> Result<(), Error> {
        if self.fail || !self.requests.insert(h.request_id) || !self.nonces.insert(h.challenge32) {
            return Err(Error::Conflict);
        }
        self.slot = postcard::from_bytes(&bytes(&next)?).unwrap();
        Ok(())
    }
}

struct Lab {
    keys: Keystore,
    issuer: KeyHandle,
    lease_signer: PurposeSigner,
    auth: Authority,
    peer: Peer,
    node: Node,
    grant: Grant,
    journal: Memory,
    header: Header,
    job: Box<Job>,
}
impl Lab {
    fn new() -> Self {
        let mut keys = Keystore::in_memory();
        let (issuer, target, starter) = (keys.generate(), keys.generate(), keys.generate());
        let proved = keys.public(&issuer).unwrap();
        let source = MachineId::of_key(&proved);
        let mut auth = Authority::new(source, 7);
        auth.pair(proved);
        let machine = auth.pair_node(keys.public(&target).unwrap());
        let peer = Peer {
            proved,
            describe: machine,
        }; // Untrusted describe is deliberately wrong.
        let node = Node::new(&keys, &target, id(0), vec!["cpu".into()]);
        let lease_signer = keys.signer_for(&target, v2::LEASE).unwrap();
        let grant = Grant {
            tenant: id(1),
            issuer: source,
            target: machine,
            generation: 7,
            endpoint_epoch: 4,
            grant_ref: id(2),
            projection_hash: hash(3),
            starter: id(4),
            starter_key: keys.public(&starter).unwrap(),
            policy_rev: 5,
            pin: hash(6),
            base: hash(7),
            payload: hash(8),
            contract: hash(9),
            proof_digest: hash(10),
            fence_floor: Fence::InProgram,
            selected: Fence::Container,
            memory_mib: 64,
            disk_mib: 1,
            max_input: 4096,
            max_secs: 60,
            expires_ms: 100_000,
            enabled: true,
        };
        let header = Header {
            v: 2,
            protocol: PROTOCOL_JOB.into(),
            session: [1; 32],
            challenge32: [2; 32],
            request_id: id(20),
            issuer: source,
            target: machine,
            tenant: grant.tenant,
            generation: 7,
            endpoint_epoch: 4,
            grant_ref: grant.grant_ref,
            projection_hash: grant.projection_hash,
            expires_ms: 30_000,
        };
        let input = v2::File {
            length: INPUT.len() as u64,
            blake3: ContentHash::of(INPUT),
            sha256: ring::digest::digest(&ring::digest::SHA256, INPUT)
                .as_ref()
                .try_into()
                .unwrap(),
        };
        let intent = v2::Intent {
            order: id(11),
            starter: grant.starter,
            target: machine,
            grant_ref: grant.grant_ref,
            projection_hash: grant.projection_hash,
            pin: grant.pin,
            input,
            maximum_secs: 5,
            expires_ms: 20_000,
        };
        let submit = Submit {
            issuer: source,
            generation: 7,
            key: v2::attempt_key(intent.order, 1),
            order: intent.order,
            pin: intent.pin,
            starter: intent.starter,
            machine,
            resource: Resource::Cpu,
            maximum_secs: 5,
            issued_at_ms: 1_000,
            not_after_ms: 10_000,
        };
        let signed_submit = sign_submit(&submit, &keys, &issuer).unwrap();
        let plan = Plan {
            starter_signature: keys
                .sign(&starter, v2::INTENT, &intent.signing_bytes().unwrap())
                .unwrap(),
            attempt: 1,
            base: grant.base,
            payload: grant.payload,
            contract: grant.contract,
            proof_digest: grant.proof_digest,
            policy_rev: grant.policy_rev,
            hold_ref: digest(&(grant.projection_hash, submit.key, 5u64)).unwrap(),
            fence_floor: grant.fence_floor,
            selected: grant.selected,
            memory_mib: 64,
            disk_mib: 1,
            inputs_root: digest(&vec![&intent.input]).unwrap(),
            intent,
        };
        let job = Box::new(Job {
            signed_submit,
            plan,
        });
        let journal = Memory {
            slot: Slot::Idle { last_fence: 8 },
            requests: BTreeSet::new(),
            nonces: BTreeSet::new(),
            fail: false,
        };
        Self {
            keys,
            issuer,
            lease_signer,
            auth,
            peer,
            node,
            grant,
            journal,
            header,
            job,
        }
    }
    fn encode(&self, body: Body) -> Vec<u8> {
        let header = self.header.clone();
        let peer_signature = self
            .keys
            .sign(
                &self.issuer,
                v2::REQUEST,
                &v2::request_bytes(&header, &body).unwrap(),
            )
            .unwrap();
        bytes(&v2::Request {
            header,
            body,
            peer_signature,
        })
        .unwrap()
    }
    fn send(&mut self, payload: &[u8], now: u64) -> Result<Admission, Error> {
        let access = Access {
            grant: &self.grant,
            session: [1; 32],
            challenge: self.header.challenge32,
            valid_until_ms: 30_000,
            lease_signer: &self.lease_signer,
        };
        self.node.admit_cpu(
            &self.auth,
            &self.peer,
            payload,
            access,
            &mut self.journal,
            now,
        )
    }
    fn ask(&mut self, body: Body, now: u64) -> Result<Admission, Error> {
        let bytes = self.encode(body);
        let res = self.send(&bytes, now);
        self.header.challenge32[0] += 1;
        self.header.request_id = id(20 + self.header.challenge32[0]);
        res
    }
    fn reserve(&mut self) -> v2::Lease {
        let Admission::Held(lease) = self.ask(Body::Reserve(self.job.clone()), 1_000).unwrap()
        else {
            panic!()
        };
        lease
    }
}

#[test]
fn cpu_is_separate_from_legacy_device_admission() {
    let mut lab = Lab::new();
    for ask in [
        Request::Reserve(lab.job.signed_submit.clone()),
        Request::Submit(lab.job.signed_submit.clone()),
    ] {
        assert_eq!(
            lab.node
                .serve(&lab.auth, &lab.peer, PROTOCOL_JOB, ask, 1_000),
            Err(Error::WrongResource)
        );
    }
    let lease = lab.reserve();
    assert_eq!(lease.core.fence, 9);
    assert!(core_secret::verify(
        &lab.node.public,
        v2::LEASE,
        &lease.core.signing_bytes().unwrap(),
        &lease.signature
    ));
    assert_eq!(lab.node.free_devices(1_000), ["cpu"]);
    let key = lease.core.key;
    let submit = Body::Submit(lab.job.clone(), lease.clone());
    assert_eq!(lab.ask(submit.clone(), 1_000), Err(Error::NotFound));
    let stage = Body::Stage {
        key,
        fence: 9,
        data: INPUT.into(),
    };
    assert_eq!(
        lab.ask(
            Body::Stage {
                key,
                fence: 8,
                data: INPUT.into()
            },
            1_200
        ),
        Err(Error::Conflict)
    );
    assert_eq!(
        lab.ask(
            Body::Stage {
                key,
                fence: 9,
                data: vec![0; INPUT.len()]
            },
            1_200
        ),
        Err(Error::InvalidSubmit)
    );
    assert_eq!(
        lab.ask(stage.clone(), 1_200),
        Ok(Admission::Staged(lab.job.plan.inputs_root))
    );
    assert_eq!(lab.ask(stage, 1_200), Err(Error::Conflict));
    let mut changed = lease;
    changed.core.fence += 1;
    assert_eq!(
        lab.ask(Body::Submit(lab.job.clone(), changed), 1_500),
        Err(Error::Conflict)
    );
    lab.grant.enabled = false;
    assert_eq!(lab.ask(submit.clone(), 1_500), Err(Error::Unauthorized));
    lab.grant.enabled = true;
    lab.journal.fail = true;
    assert_eq!(lab.ask(submit.clone(), 1_500), Err(Error::Conflict));
    assert!(matches!(lab.journal.slot, Slot::Held { .. }));
    lab.journal.fail = false;
    assert_eq!(
        lab.ask(submit.clone(), 6_000),
        Ok(Admission::Running {
            key,
            fence: 9,
            cutoff_ms: 10_000
        })
    );
    assert!(matches!(lab.journal.slot, Slot::Running { .. }));
    assert!(lab.ask(submit, 6_000).is_err());
    assert!(lab.node.jobs.is_empty());
}

#[test]
fn recheck_binding_signatures_window_and_recovery_right() {
    let mut lab = Lab::new();
    let request = Body::Reserve(lab.job.clone());
    let mut bytes = lab.encode(request.clone());
    *bytes.last_mut().unwrap() ^= 1;
    assert_eq!(lab.send(&bytes, 1_000), Err(Error::InvalidSignature));
    assert_eq!(lab.ask(request.clone(), 999), Err(Error::Expired));
    assert_eq!(lab.ask(request.clone(), 10_000), Err(Error::Expired));
    lab.header.endpoint_epoch += 1;
    assert_eq!(lab.ask(request.clone(), 1_000), Err(Error::StaleGeneration));
    lab.header.endpoint_epoch -= 1;
    lab.header.session = [7; 32];
    assert_eq!(lab.ask(request.clone(), 1_000), Err(Error::Unauthorized));
    lab.header.session = [1; 32];
    lab.header.protocol = PROTOCOL_JOB_STATUS.into();
    assert_eq!(lab.ask(request.clone(), 1_000), Err(Error::WrongProtocol));
    lab.header.protocol = PROTOCOL_JOB.into();
    lab.auth.revoke(lab.header.issuer, PROTOCOL_JOB_STATUS);
    assert_eq!(lab.ask(request, 1_000), Err(Error::ProtocolRevoked));
    assert!(matches!(lab.journal.slot, Slot::Idle { .. }));
}

#[test]
fn outer_signature_cannot_override_the_pin_or_inner_signatures() {
    let mut lab = Lab::new();
    let edits: [fn(&mut Job); 13] = [
        |j| j.plan.starter_signature = j.signed_submit.signature.clone(),
        |j| j.signed_submit.signature = j.plan.starter_signature.clone(),
        |j| j.plan.attempt = 0,
        |j| j.plan.attempt = 5,
        |j| j.plan.memory_mib = 129,
        |j| j.plan.disk_mib = 2,
        |j| j.plan.selected = Fence::None,
        |j| j.plan.proof_digest = hash(88),
        |j| j.plan.hold_ref = hash(20),
        |j| j.plan.inputs_root = hash(20),
        |j| j.plan.policy_rev += 1,
        |j| j.plan.intent.input.length += 1,
        |j| j.plan.intent.expires_ms += 1,
    ];
    for edit in edits {
        let mut job = lab.job.clone();
        edit(&mut job);
        assert!(lab.ask(Body::Reserve(job), 1_000).is_err());
    }
    for resource in [
        Resource::WholeDevice("cpu".into()),
        Resource::SharedDevice {
            name: "cpu".into(),
            memory_mib: 64,
            of_mib: 128,
        },
    ] {
        let mut job = lab.job.clone();
        let mut submit = job.signed_submit.submit.clone();
        submit.resource = resource;
        job.signed_submit = sign_submit(&submit, &lab.keys, &lab.issuer).unwrap();
        assert_eq!(
            lab.ask(Body::Reserve(job), 1_000),
            Err(Error::WrongResource)
        );
    }
    assert!(lab.journal.requests.is_empty());
}

#[test]
fn canonical_request_only_and_one_slot() {
    let mut lab = Lab::new();
    let body = Body::Reserve(lab.job.clone());
    let bytes = lab.encode(body.clone());
    for cut in 0..bytes.len() {
        assert!(v2::Request::decode(&bytes[..cut]).is_err());
    }
    let mut bad = bytes.clone();
    bad.push(0);
    assert!(v2::Request::decode(&bad).is_err());
    let mut bad = bytes.clone();
    bad.splice(1..2, [bytes[1] | 128, 0]);
    assert!(v2::Request::decode(&bad).is_err());
    let mut bad = bytes;
    bad[0] = 1;
    assert!(v2::Request::decode(&bad).is_err());
    lab.reserve();
    assert_eq!(lab.ask(body, 1_200), Err(Error::Conflict));
    let mut second = lab.job.clone();
    second.plan.attempt = 2;
    let mut submit = second.signed_submit.submit.clone();
    submit.key = v2::attempt_key(submit.order, 2);
    second.signed_submit = sign_submit(&submit, &lab.keys, &lab.issuer).unwrap();
    second.plan.hold_ref =
        digest(&(lab.grant.projection_hash, submit.key, submit.maximum_secs)).unwrap();
    assert_eq!(
        lab.ask(Body::Reserve(second), 1_200),
        Err(Error::DeviceBusy)
    );
}

#[test]
fn journal_refuses_reused_operation_credentials_and_fence_wrap() {
    let mut lab = Lab::new();
    let used = lab.header.clone();
    let lease = lab.reserve();
    let stage = Body::Stage {
        key: lease.core.key,
        fence: lease.core.fence,
        data: INPUT.into(),
    };
    lab.header.request_id = used.request_id;
    assert_eq!(lab.ask(stage.clone(), 1_200), Err(Error::Conflict));
    lab.header.challenge32 = used.challenge32;
    assert_eq!(lab.ask(stage, 1_200), Err(Error::Conflict));
    assert!(matches!(lab.journal.slot, Slot::Held { staged: None, .. }));

    let mut lab = Lab::new();
    lab.journal.slot = Slot::Idle {
        last_fence: u64::MAX,
    };
    assert_eq!(
        lab.ask(Body::Reserve(lab.job.clone()), 1_000),
        Err(Error::Conflict)
    );
    assert!(lab.journal.requests.is_empty());
}
