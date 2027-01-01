//! In-memory machines apply the batches and retry markers from the public fold.
use super::*;
use crate::types::Times;
use crate::verbs::VerbTable;
use core_decls::grant::powers;
use core_grant::GrantKind;
use core_grant::fold::{FirstGrants, TakeBack, payload as grant_payload};
use core_machine::MachineClass;
use core_pack::{Tables, put_together};
use core_pack_api::{Declaration, Version};
use core_people::PersonKind;
use core_people::acts::{
    Admitted, KIND_KEY_ENROLLED, KIND_KEY_REMOVED, KIND_PERSON_ADMITTED, KIND_PERSON_PUT_OUT,
    KeyClass, KeyEnrolment, KeyRemoval, PURPOSE_KEY_POSSESSION, PutOut, PutOutHow,
    possession_message,
};
use core_rows::replica::CopyState;
use core_rows::scope::Place;
use core_rows::store::{Change, Marker, Op};
use core_scope::{
    Actor, ActorKind, VaultStanding,
    roles::RoomRoles,
    room::{Changed, RoomRoster},
    thread::PrivateThread,
};
use core_secret::{KeyHandle, Keystore};
use core_store::{Store, WriteHandle};
use core_vault::{ActBody, RootedBy, VaultId, vault_id_of};
use serde::Serialize;
use std::sync::Arc;

mod enrolment_pins;
mod joined_backup;
mod order_machine;
mod owner_reach;

mod policy_line;

mod raise_gate;

mod governance;
pub(crate) mod settings;

const P: Purpose = Purpose::new("test.gate_fold");

pub(crate) fn id(name: &str) -> Id {
    Id::of(P, &[name.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("world"))
}

fn stamp() -> Stamp {
    Stamp {
        who: id("gate"),
        when: Moment(1),
        basis: id("receipt"),
        machine: id("machine"),
    }
}

fn tables() -> Arc<Tables> {
    Arc::new(
        put_together(
            &Declaration::new(Name::new("core"), Version::new(1, 0, 0)),
            &[],
        )
        .expect("an empty core declaration"),
    )
}

pub(crate) fn bytes<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("a payload encodes")
}

pub(crate) fn first_person() -> PersonId {
    PersonId::of(&[b"first"])
}

fn human(person: PersonId) -> Actor {
    Actor {
        who: person.0,
        kind: ActorKind::Human,
    }
}

pub(super) fn make_room(
    owner: PersonId,
    place: Place,
    at: u64,
    seed: Option<Id>,
) -> Changed<RoomRoster> {
    RoomRoster::make_seeded(place, RoomRoles::shipped(), &human(owner), Moment(at), seed).unwrap()
}

pub(super) fn start_thread(
    room: &RoomRoster,
    place: Place,
    person: PersonId,
    at: u64,
    seed: Id,
) -> Changed<PrivateThread> {
    PrivateThread::start_seeded(
        room,
        place,
        &human(person),
        VaultStanding::Owner,
        Moment(at),
        Some(seed),
    )
    .unwrap()
}

pub(crate) struct TestMachine {
    store: Store,
    write: WriteHandle,
    pub(crate) folded: Folded,
    pub(crate) tables: Arc<Tables>,
}

impl TestMachine {
    pub(super) fn with_defaults(tables: &Arc<Tables>) -> Self {
        let (store, mut write) = Store::open_in_memory();
        let defaults = core_setting::first_commit(&tables.keys);
        write.apply(Change::from_batch(defaults, &stamp())).unwrap();
        Self {
            store,
            write,
            folded: Folded::empty(),
            tables: tables.clone(),
        }
    }

    pub(super) fn seed(&mut self, batch: Batch) {
        self.folded.store_seq = self
            .write
            .apply(Change::from_batch(batch, &stamp()))
            .unwrap()
            .seq;
    }

    pub(super) fn assert_grants_replay(&self) {
        let read = self.read();
        let rebuilt = Folded::from_log(&read.snapshot, &FoldContext::of(&read)).unwrap();
        assert_eq!(rebuilt.grant, self.folded.grant);
    }

    pub(crate) fn new(tables: &Arc<Tables>, grants: bool) -> TestMachine {
        let (store, mut write) = Store::open_in_memory();
        let first = first_person();
        let rows =
            core_people::person::first_person(first, PersonKind::Human, "the owner", place());
        write
            .apply(Change::from_batch(rows, &stamp()))
            .expect("the first person is written");
        if grants {
            let people = core_people::person::part_from_rows(&store.snapshot());
            let (_, b) = core_grant::rows::first_commit(
                first,
                vec![],
                [1; 32],
                &log::log_place(),
                id("receipt 1"),
                &people,
            )
            .expect("the first Grants");
            write
                .apply(Change::from_batch(b, &stamp()))
                .expect("the first Grants are written");
        }
        let mut m = TestMachine {
            store,
            write,
            folded: Folded::empty(),
            tables: tables.clone(),
        };
        let read = m.read();
        m.folded =
            Folded::from_rows(&read.snapshot, &FoldContext::of(&read)).expect("no root: from rows");
        m
    }

    pub(super) fn read(&self) -> ReadState {
        ReadState {
            snapshot: self.store.snapshot(),
            folded: std::sync::Arc::new(self.folded.clone()),
            tables: self.tables.clone(),
            verbs: Arc::new(VerbTable::default()),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("copy"),
            times: Times {
                recording: Moment(100),
                authority: Moment(100),
            },
        }
    }

    pub(crate) fn view(&self) -> core_store::Snapshot {
        self.store.snapshot()
    }

    #[track_caller]
    pub(super) fn verdict(&self, id: ActId) -> Verdict {
        log::verdict(&self.view(), &id).unwrap_or_else(|| panic!("no verdict for {id:?}"))
    }

    fn apply(&mut self, steps: Vec<FoldStep>, clear: Vec<Marker>) {
        let Some(next) = steps.last().map(|s| s.next.clone()) else {
            return;
        };
        let batch = steps.into_iter().fold(Batch::new(), |b, s| b.and(s.batch));
        let mut change = Change::from_batch(batch, &stamp());
        change.ops.extend(clear.into_iter().map(|m| Op::Clear {
            work: m.work,
            key: m.key,
            token: m.token,
        }));
        let done = self.write.apply(change).expect("the fold's batch applies");
        self.folded = next;
        self.folded.store_seq = done.seq;
    }

    pub(crate) fn take(&mut self, act: &SignedAct) -> FoldOutcome {
        self.take_all(std::slice::from_ref(act))[0]
    }

    pub(crate) fn take_all(&mut self, acts: &[SignedAct]) -> Vec<FoldOutcome> {
        let steps = fold_run(&self.read(), acts).expect("the acts fold");
        let outcomes = steps.iter().map(|s| s.outcome).collect();
        self.apply(steps, vec![]);
        outcomes
    }

    fn tick(&mut self) -> Vec<FoldOutcome> {
        let read = self.read();
        let markers = read.snapshot.markers(&log::WORK_RETRY_HELD);
        let steps = retry_held(&read).expect("the held acts fold");
        let outcomes = steps.iter().map(|s| s.outcome).collect();
        self.apply(steps, markers);
        outcomes
    }
}

pub(crate) struct Signers {
    pub(super) ks: Keystore,
    pub(super) seq: BTreeMap<PublicKey, u64>,
}

impl Signers {
    pub(super) fn new() -> Self {
        Self {
            ks: Keystore::in_memory(),
            seq: BTreeMap::new(),
        }
    }

    pub(super) fn possession(
        &self,
        key: &KeyHandle,
        vault: VaultId,
        person: PersonId,
        class: KeyClass,
    ) -> core_secret::Signature {
        let public = self.ks.public(key).unwrap();
        let message = possession_message(Some(vault), person, public, class);
        self.ks.sign(key, PURPOSE_KEY_POSSESSION, &message).unwrap()
    }

    pub(super) fn device(&self, vault: VaultId, person: PersonId, key: &KeyHandle) -> Vec<u8> {
        bytes(&KeyEnrolment {
            person,
            key: self.ks.public(key).unwrap(),
            class: KeyClass::Device,
            possession: Some(self.possession(key, vault, person, KeyClass::Device)),
        })
    }

    pub(super) fn sign_kit(
        &self,
        root: &KeyHandle,
        kit: &KeyHandle,
        mut body: ActBody,
    ) -> SignedAct {
        let second = self
            .ks
            .sign(
                kit,
                people_acts::PURPOSE_KIT_SECOND,
                &people_acts::kit_message(&body, &body.payload),
            )
            .unwrap();
        people_acts::kit_add_second(&mut body, &second);
        SignedAct::sign(body, &self.ks, root).unwrap()
    }

    pub(super) fn key(&mut self) -> (KeyHandle, PublicKey) {
        let h = self.ks.generate();
        let p = self.ks.public(&h).expect("the key was just made");
        (h, p)
    }

    pub(super) fn body(
        &mut self,
        signer: PublicKey,
        vault: VaultId,
        kind: Name,
        payload: Vec<u8>,
        mut parents: Vec<ActId>,
    ) -> ActBody {
        let seq = self.seq.entry(signer).or_default();
        *seq += 1;
        parents.sort();
        ActBody {
            vault: Some(vault),
            kind,
            payload,
            signer,
            seq: *seq,
            parents,
            at: Moment(10 + *seq),
            actor: None,
        }
    }

    fn with_actor(
        &mut self,
        m: &TestMachine,
        key: &KeyHandle,
        vault: VaultId,
        kind: Name,
        payload: Vec<u8>,
        actor: Option<Id>,
    ) -> SignedAct {
        let signer = self.ks.public(key).unwrap();
        let mut body = self.body(signer, vault, kind, payload, log::heads(&m.view()));
        body.actor = actor;
        SignedAct::sign(body, &self.ks, key).unwrap()
    }

    pub(super) fn sign(
        &mut self,
        key: &KeyHandle,
        vault: VaultId,
        kind: Name,
        payload: Vec<u8>,
        parents: Vec<ActId>,
    ) -> SignedAct {
        let signer = self.ks.public(key).expect("a key of this test");

        let body = self.body(signer, vault, kind, payload, parents);
        SignedAct::sign(body, &self.ks, key).expect("the keystore signs")
    }

    pub(crate) fn next(
        &mut self,
        m: &TestMachine,
        key: &KeyHandle,
        vault: VaultId,
        kind: Name,
        payload: Vec<u8>,
    ) -> SignedAct {
        self.sign(key, vault, kind, payload, log::heads(&m.view()))
    }
}

pub(crate) struct StartA {
    pub(crate) s: Signers,
    pub(crate) owner: KeyHandle,
    owner_pub: PublicKey,
    recovery: KeyHandle,

    kit: KeyHandle,
    recovery_pub: PublicKey,
    pub(crate) vault: VaultId,
    pub(crate) acts: Vec<SignedAct>,

    machine: KeyHandle,
}

pub(crate) fn start_a(m: &TestMachine) -> StartA {
    rooted_chain(m, RootedBy::OwnerKey)
}

fn rooted_chain(m: &TestMachine, by: RootedBy) -> StartA {
    let nonce = match by {
        RootedBy::OwnerKey => [3; 32],
        RootedBy::OurHost => [4; 32],
    };
    let mut s = Signers::new();
    let (owner, owner_pub) = s.key();
    let (recovery, recovery_pub) = s.key();
    let (kit, kit_pub) = s.key();
    let (machine_key, _) = s.key();
    let first = first_person();
    let body = core_vault::start::first_act_body(owner_pub, nonce, by, Moment(1));
    let first_act = SignedAct::sign(body, &s.ks, &owner).expect("the first act is signed");
    s.seq.insert(owner_pub, 1);
    let vault = vault_id_of(&first_act);
    let rows = core_people::person::part_from_rows(&m.view());
    let admit = core_people::person::rooting_admissions(&rows).remove(0);
    let grants = grant_payload(&FirstGrants {
        first_person: first,
        defaults: vec![],
        build_table: [9; 32],
    });
    let mut drafts = vec![
        (admit.kind, admit.payload),
        (grant_kinds::FIRST_GRANTS, grants),
    ];
    if by == RootedBy::OwnerKey {
        let enrol = core_people::keys::enrol_key(&rows, first, owner_pub, KeyClass::Device, None)
            .expect("enrol");
        let possession = s.possession(&recovery, vault, first, KeyClass::RecoveryRoot);

        let root = core_people::keys::set_recovery_root_keys(
            &rows,
            first,
            recovery_pub,
            Some(kit_pub),
            Some(possession),
        )
        .expect("recovery root");
        let profile = core_machine::pairing::first_machine_draft(
            &s.ks,
            &machine_key,
            vault,
            first,
            MachineClass::Yours,
        )
        .expect("the machine signs its identity");

        drafts.extend([
            (enrol.kind, enrol.payload),
            (root.kind, root.payload),
            (profile.kind, profile.payload),
        ]);
    }
    let mut acts = vec![first_act];
    for (kind, payload) in drafts {
        let parent = acts.last().expect("the first act").id();
        let act = s.sign(&owner, vault, kind, payload, vec![parent]);
        acts.push(act);
    }
    StartA {
        s,
        owner,
        owner_pub,
        recovery,
        recovery_pub,
        kit,
        vault,
        acts,
        machine: machine_key,
    }
}

#[derive(Clone, Copy)]
struct Kit {
    root: KeyHandle,
    public: PublicKey,
    second: KeyHandle,
}

impl Kit {
    fn install(
        a: &mut StartA,
        m: &mut TestMachine,
        person: PersonId,
        own: KeyHandle,
    ) -> (Self, SignedAct) {
        let (root, public) = a.s.key();
        let (second, anchor) = a.s.key();
        let proof =
            a.s.possession(&root, a.vault, person, KeyClass::RecoveryRoot);
        let set = people_acts::RecoveryRootSet {
            person,
            root: public,
            anchor,
            possession: Some(proof),
        };
        let act = a.s.next(
            m,
            &own,
            a.vault,
            people_acts::KIND_RECOVERY_ROOT_SET,
            bytes(&set),
        );
        assert_eq!(m.take(&act), FoldOutcome::Counted);
        (
            Self {
                root,
                public,
                second,
            },
            act,
        )
    }

    fn sign(self, a: &mut StartA, kind: Name, payload: Vec<u8>, parents: Vec<ActId>) -> SignedAct {
        let body = a.s.body(self.public, a.vault, kind, payload, parents);
        a.s.sign_kit(&self.root, &self.second, body)
    }

    fn submit(
        self,
        a: &mut StartA,
        m: &mut TestMachine,
        kind: Name,
        payload: Vec<u8>,
    ) -> SignedAct {
        let act = self.sign(a, kind, payload, log::heads(&m.view()));
        assert_eq!(m.take(&act), FoldOutcome::Counted);
        act
    }

    fn pinned_device(
        self,
        a: &mut StartA,
        m: &mut TestMachine,
        person: PersonId,
    ) -> (KeyHandle, [SignedAct; 2]) {
        let (key, _, payload) = enrolment(a, person);
        let pins = enrolment_pins::offered(a, &key);
        let offer = self.submit(a, m, core_vault::part::KIND_SIGNER_PINNED, pins);
        let enrol = self.submit(a, m, KIND_KEY_ENROLLED, payload);
        (key, [offer, enrol])
    }
}

impl StartA {
    fn kit(&self) -> Kit {
        Kit {
            root: self.recovery,
            public: self.recovery_pub,
            second: self.kit,
        }
    }
}

fn as_the_kit(a: &mut StartA, kind: Name, payload: Vec<u8>, parents: Vec<ActId>) -> SignedAct {
    a.kit().sign(a, kind, payload, parents)
}

fn removal(person: PersonId, key: PublicKey) -> Vec<u8> {
    bytes(&KeyRemoval { person, key })
}

fn revoke_grant(given: ActId) -> Vec<u8> {
    grant_payload(&TakeBack {
        grant: GrantId::of(&[&given.0.to_stored()]),
    })
}

fn rooted(tables: &Arc<Tables>) -> (TestMachine, StartA) {
    let mut m = TestMachine::new(tables, false);
    let a = start_a(&m);
    let outcomes = m.take_all(&a.acts);
    assert_eq!(outcomes, vec![FoldOutcome::Counted; a.acts.len()]);
    (m, a)
}

pub(super) fn admission(person: PersonId, kind: PersonKind) -> Vec<u8> {
    bytes(&Admitted {
        person,
        kind,
        invitation: None,
        rooting: false,
        first: false,
    })
}

fn owner_role(person: PersonId) -> Give {
    Give::new(
        Holder::person(person),
        Some(core_grant::roles::OWNER),
        BTreeSet::new(),
        Reach::Vault,
        GrantKind::Ordinary,
    )
}

impl StartA {
    fn by_owner(&mut self, m: &TestMachine, kind: Name, payload: Vec<u8>) -> SignedAct {
        self.s.next(m, &self.owner, self.vault, kind, payload)
    }

    #[track_caller]
    fn submit(&mut self, m: &mut TestMachine, kind: Name, payload: Vec<u8>) -> SignedAct {
        let act = self.by_owner(m, kind, payload);
        assert_eq!(m.take(&act), FoldOutcome::Counted);
        act
    }

    fn give(&mut self, m: &mut TestMachine, give: &Give) -> SignedAct {
        self.submit(m, grant_kinds::GIVE, grant_payload(give))
    }

    fn admit(&mut self, m: &mut TestMachine, person: PersonId, kind: PersonKind) -> SignedAct {
        self.submit(m, KIND_PERSON_ADMITTED, admission(person, kind))
    }

    fn enrol(&mut self, m: &mut TestMachine, person: PersonId) -> (KeyHandle, SignedAct) {
        let (key, _, payload) = enrolment(self, person);
        (key, self.submit(m, KIND_KEY_ENROLLED, payload))
    }

    fn member(
        &mut self,
        m: &mut TestMachine,
        tag: &[u8],
        kind: PersonKind,
    ) -> (PersonId, KeyHandle) {
        let person = PersonId::of(&[tag]);
        self.admit(m, person, kind);
        (person, self.enrol(m, person).0)
    }
}

fn put_out(person: PersonId) -> Vec<u8> {
    bytes(&PutOut {
        person,
        how: PutOutHow::Remove,
    })
}

pub(crate) fn made_an_owner_with_an_owner_key(
    a: &mut StartA,
    m: &mut TestMachine,
    person: PersonId,
) -> (KeyHandle, SignedAct, Vec<SignedAct>) {
    let (first, first_key) = a.enrol(m, person);
    let give = a.give(m, &owner_role(person));
    let (key, by_kit) = an_owner_key_from_their_kit(a, m, person, &first);
    (key, give.clone(), [vec![first_key, give], by_kit].concat())
}

fn an_owner_key_from_their_kit(
    a: &mut StartA,
    m: &mut TestMachine,
    person: PersonId,
    own: &KeyHandle,
) -> (KeyHandle, Vec<SignedAct>) {
    let (kit, set) = Kit::install(a, m, person, *own);
    let (key, public, payload) = enrolment(a, person);
    let enrol = kit.submit(a, m, KIND_KEY_ENROLLED, payload);
    assert!(m.folded.people.key_record(&public).unwrap().owner_grade);
    (key, vec![set, enrol])
}

struct Second {
    m: TestMachine,
    a: StartA,
    p2: PersonId,
    k2: KeyHandle,
    acts: Vec<SignedAct>,
    g2: GrantId,
}

fn give_payload(holder: Holder, power: Name) -> Vec<u8> {
    grant_payload(&give_of(holder, power))
}

fn give_of(holder: Holder, power: Name) -> Give {
    Give::new(
        holder,
        None,
        [power].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    )
}

fn second() -> Second {
    let (mut m, mut a) = rooted(&tables());
    let mut acts = a.acts.clone();
    let p2 = PersonId::of(&[b"second"]);
    let admit = a.admit(&mut m, p2, PersonKind::Human);
    let give = a.give(&mut m, &give_of(Holder::person(p2), powers::READ));
    let (k2, enrol) = a.enrol(&mut m, p2);

    let g2 = GrantId::of(&[&give.id().0.to_stored()]);
    acts.extend([admit, give, enrol]);
    Second {
        m,
        a,
        p2,
        k2,
        acts,
        g2,
    }
}

#[test]
fn a_grant_the_fold_met_before_a_put_out_is_ended_by_it_and_a_let_back_in_revives_none() {
    let Second {
        mut m,
        mut a,
        p2,
        k2,
        g2,
        ..
    } = second();

    let out = a.submit(&mut m, KIND_PERSON_PUT_OUT, put_out(p2));

    let key = a.s.ks.public(&k2).unwrap();
    let until = |m: &TestMachine| m.folded.standing_of(&key).and_then(|s| s.until);
    assert_eq!(until(&m), Some(out.id()));
    assert_eq!(
        m.folded.grant.grant(&g2).map(|(_, state)| state),
        Some(core_grant::GrantState::Ended)
    );

    a.submit(
        &mut m,
        people_acts::KIND_PERSON_LET_BACK_IN,
        bytes(&people_acts::LetBackIn { person: p2 }),
    );
    assert!(m.folded.people.is_in(&p2));
    assert!(m.folded.grant.standing_of(&Holder::person(p2)).is_empty());

    assert_eq!(until(&m), None);
    let again = a.submit(&mut m, KIND_PERSON_PUT_OUT, put_out(p2));
    assert_eq!(until(&m), Some(again.id()));
}

#[test]
fn a_proved_end_that_lands_nothing_is_recorded_as_counting_for_nothing_over_every_earlier_row() {
    let (store, mut write) = Store::open_in_memory();
    let word = core_machine::words::LAST_FULL_COPY;
    let earlier_rows = [
        Verdict::Counted,
        Verdict::CountsForNothing(SIGNER_WITHOUT_STANDING),
        Verdict::Proved,
    ];
    for (n, earlier) in earlier_rows.into_iter().enumerate() {
        let end = ActId(id(&format!("end {n}")));
        let before = match &earlier {
            Verdict::Proved => {
                log::record_end_proof(&store.snapshot(), &end, true, Verdict::Counted)
            }
            v => log::record_verdict(&store.snapshot(), &end, v.clone()),
        };
        write
            .apply(Change::from_batch(
                before.expect("the earlier row"),
                &stamp(),
            ))
            .expect("the earlier row is written");
        let judged = Judged {
            verdict: Verdict::CountsForNothing(word.clone()),
            ends: Some(Name::new("machine.standing")),
        };
        let batch = record(&store.snapshot(), &end, judged)
            .unwrap_or_else(|r| panic!("over {earlier:?}: {}", r.word));
        write
            .apply(Change::from_batch(batch, &stamp()))
            .expect("the fold's word is written");
        assert_eq!(
            log::verdict(&store.snapshot(), &end),
            Some(Verdict::CountsForNothing(word.clone())),
            "over {earlier:?}"
        );
    }
}

#[test]
fn a_once_yes_for_one_put_out_does_not_authorize_a_put_out_of_another_person() {
    use crate::opening::OnceTarget;
    let Second {
        mut m,
        mut a,
        p2,
        k2,
        ..
    } = second();
    let (one, other) = (
        PersonId::of(&[b"first victim"]),
        PersonId::of(&[b"second victim"]),
    );
    for victim in [one, other] {
        a.admit(&mut m, victim, PersonKind::Human);
    }
    let digest = OnceTarget::PeoplePutOut {
        person: one,
        how: PutOutHow::Remove,
    }
    .digest();

    let payload = approval(
        p2,
        Name::new("people.put_out"),
        powers::REMOVE,
        Reach::Vault,
        digest,
        "once",
    );
    a.submit(&mut m, core_checkin::ACT_ONCE_YES, payload);
    let wrong =
        a.s.next(&m, &k2, a.vault, KIND_PERSON_PUT_OUT, put_out(other));
    m.take(&wrong);
    assert!(
        matches!(m.verdict(wrong.id()), Verdict::CountsForNothing(_)),
        "a put-out of another person counts for nothing: {:?}",
        log::verdict(&m.view(), &wrong.id())
    );
    assert!(m.folded.people.is_in(&other));

    let exact =
        a.s.next(&m, &k2, a.vault, KIND_PERSON_PUT_OUT, put_out(one));
    assert_eq!(m.take(&exact), FoldOutcome::Counted);
    assert!(!m.folded.people.is_in(&one));
}

#[test]
fn the_first_grants_count_only_when_the_key_that_roots_the_vault_signs_them() {
    let Second {
        mut m, mut a, k2, ..
    } = second();
    let forged = a.s.sign(
        &k2,
        a.vault,
        grant_kinds::FIRST_GRANTS,
        grant_payload(&FirstGrants {
            first_person: first_person(),
            defaults: vec![],
            build_table: [9; 32],
        }),
        log::heads(&m.view()),
    );
    m.refuses(&forged, NOT_THE_ROOT);
    assert_eq!(m.folded.owners(), &[first_person()]);
}

fn assert_same(x: &Folded, y: &Folded) {
    assert_eq!(x.vault, y.vault);
    assert_eq!(x.people, y.people);
    assert_eq!(x.grant, y.grant);
    assert_eq!(x.machine, y.machine);
    assert_eq!(x.setting, y.setting);
    assert_eq!(x.secret, y.secret);
    assert_eq!(x.copies, y.copies);
    assert_eq!(x.scope, y.scope);
    assert_eq!(x.once_yes, y.once_yes);
    assert_eq!(
        x.values.batch_pack_once_spent,
        y.values.batch_pack_once_spent
    );
    assert_eq!(x.values.ends, y.values.ends);
    assert_eq!(x.rooted, y.rooted);
    assert_eq!(x.order(), y.order());
    assert_eq!(x.owners(), y.owners());
}

fn opened(m: &TestMachine) -> Folded {
    opened_as(m, true)
}

fn opened_as(m: &TestMachine, with_reference: bool) -> Folded {
    let read = m.read();
    let cx = FoldContext::of(&read);
    let (f, words) = fold_log(&read.snapshot, &cx).expect("the log folds at open");
    if with_reference {
        let (reference, reference_words) =
            fold_log_by_the_reference(&read.snapshot, &cx).expect("the reference folds");
        assert_same(&reference, &f);
        let plain = |w: Vec<(ActId, Judged)>| {
            w.into_iter()
                .map(|(id, j)| (id, j.verdict, j.ends.is_some()))
                .collect::<Vec<_>>()
        };
        assert_eq!(plain(reference_words), plain(words));
    }
    f
}

#[test]
fn a_room_made_by_a_signed_act_is_folded_by_scopes_rule() {
    let Second {
        mut m, mut a, k2, ..
    } = second();
    let made = make_room(
        first_person(),
        Place::whole_world(id("the room's world")),
        50,
        None,
    );
    let (kind, payload) = made.as_act();
    let act = a.submit(&mut m, kind, payload);
    assert_eq!(m.verdict(act.id()), Verdict::Counted);
    assert!(m.folded.scope.rooms.contains_key(&made.roster.room()));
    assert!(m.folded.scope.counted(&act.id().0));
    let row = m
        .view()
        .get(&RowKey::by_id(core_scope::TABLE_ROOM, made.roster.room()))
        .expect("the room's row");
    assert_eq!(
        RoomRoster::from_bytes(&row.body).expect("the row reads"),
        made.roster
    );
    assert_eq!(row.place, *made.roster.place());
    let other = make_room(
        first_person(),
        Place::whole_world(id("another world")),
        51,
        None,
    );
    let (kind, payload) = other.as_act();
    let not_by_its_maker = a.s.next(&m, &k2, a.vault, kind, payload);
    m.refuses(&not_by_its_maker, core_scope::words::LOG_LINE_ALTERED);
    assert!(!m.folded.scope.rooms.contains_key(&other.roster.room()));
    assert!(
        m.view()
            .get(&RowKey::by_id(core_scope::TABLE_ROOM, other.roster.room()))
            .is_none()
    );
    assert_same(&opened(&m), &m.folded);
}

#[test]
fn start_a_folded_from_an_empty_state_gives_an_owner_who_can_then_give_a_grant() {
    let Second {
        m, a, p2, g2, acts, ..
    } = second();
    let first = first_person();
    assert!(m.folded.rooted);
    assert_eq!(
        m.folded.rooting(),
        core_people::Rooting::SelfHosted { root: a.owner_pub }
    );
    assert_eq!(m.folded.owners(), &[first]);
    assert_eq!(m.folded.people.person_of_key(&a.owner_pub), Some(first));
    assert!(
        m.folded
            .people
            .key_record(&a.owner_pub)
            .is_some_and(|r| r.owner_grade)
    );
    assert_eq!(
        m.folded.people.recovery_root_of(&first),
        Some(a.recovery_pub)
    );
    assert_eq!(m.folded.machine.everyone_in().len(), 1);
    assert!(m.folded.people.is_in(&p2));
    let standing = m.folded.grant.standing_of(&Holder::person(p2));
    assert_eq!(standing.iter().map(|g| g.id).collect::<Vec<_>>(), vec![g2]);
    let v = m.view();
    let give = &acts[acts.len() - 2];
    assert!(log::in_log(&v, &give.id()));
    assert_eq!(log::verdict(&v, &give.id()), Some(Verdict::Counted));
    assert!(
        v.get(&RowKey::by_id(core_grant::rows::TABLE_GRANT, g2.0))
            .is_some()
    );
    assert!(core_machine::rows::read_machine_row(&v, &m.folded.machine.everyone_in()[0]).is_some());
    assert_same(&opened(&m), &m.folded);
}

#[test]
fn a_give_by_someone_without_the_power_is_kept_in_the_log_and_counts_for_nothing() {
    let Second {
        mut m, mut a, k2, ..
    } = second();
    let first = first_person();
    let before = m.folded.grant.clone();
    let give = a.s.next(
        &m,
        &k2,
        a.vault,
        grant_kinds::GIVE,
        give_payload(Holder::person(first), powers::READ),
    );
    assert_eq!(m.take(&give), FoldOutcome::Refused);
    let v = m.view();
    assert!(log::in_log(&v, &give.id()));
    assert_eq!(
        log::verdict(&v, &give.id()),
        Some(Verdict::CountsForNothing(
            core_grant::words::GIVER_LACKS_POWER
        ))
    );
    assert_eq!(m.folded.grant, before);
    assert_eq!(m.folded.order().last(), Some(&give.id()));
}

#[test]
fn gr_5_the_last_owner_cannot_be_removed() {
    let Second { mut m, mut a, .. } = second();
    let first = first_person();
    let leave = a.by_owner(&m, KIND_PERSON_PUT_OUT, leave(first));
    m.refuses(&leave, core_people::words::LAST_OWNER);
    assert!(m.folded.people.is_in(&first));
    let owner_grant = first_owner_grant(&a);
    let take = a.by_owner(
        &m,
        grant_kinds::TAKE_BACK,
        grant_payload(&TakeBack { grant: owner_grant }),
    );
    m.refuses(&take, core_grant::words::LAST_OWNER);
    assert_eq!(m.folded.owners(), &[first]);
}

#[test]
fn va_10_an_act_held_aside_for_its_signers_enrolment_counts_when_the_enrolment_arrives() {
    let Second {
        m: mut x,
        mut a,
        p2,
        k2,
        acts,
        ..
    } = second();
    let leave = a.s.next(&x, &k2, a.vault, KIND_PERSON_PUT_OUT, leave(p2));
    let (enrolment, before) = acts.split_last().expect("acts");
    let mut y = TestMachine::new(&tables(), false);
    y.take_all(before);
    assert_eq!(y.take(&leave), FoldOutcome::HeldAside);
    let v = y.view();
    assert!(!log::in_log(&v, &leave.id()) && log::held(&v, &leave.id()).is_some());
    assert!(y.folded.people.is_in(&p2));
    assert_eq!(y.take(enrolment), FoldOutcome::Counted);
    assert_eq!(y.view().markers(&log::WORK_RETRY_HELD).len(), 1);
    assert_eq!(y.tick(), vec![FoldOutcome::Counted]);
    assert!(!y.folded.people.is_in(&p2));
    assert!(y.view().markers(&log::WORK_RETRY_HELD).is_empty());
    assert_eq!(x.take(&leave), FoldOutcome::Counted);
    assert_same(&x.folded, &y.folded);
}

#[test]
fn a_signer_the_fold_never_knew_is_held_aside_and_nothing_is_applied() {
    let Second {
        mut m, mut a, p2, ..
    } = second();
    let (stranger, stranger_pub) = a.s.key();
    let before = m.folded.clone();
    let give = a.s.next(
        &m,
        &stranger,
        a.vault,
        grant_kinds::GIVE,
        give_payload(Holder::person(p2), powers::WORK),
    );
    assert_eq!(m.take(&give), FoldOutcome::HeldAside);
    let v = m.view();
    assert!(!log::in_log(&v, &give.id()));
    let held = log::held(&v, &give.id()).expect("a held row");
    assert!(
        held.reasons
            .contains(&core_vault::HeldReason::SignerNotKnown(stranger_pub))
    );
    assert_same(&m.folded, &before);
}

#[test]
fn va_12_with_no_root_the_folded_state_is_made_from_the_rows_of_this_one_machine() {
    let mut m = TestMachine::new(&tables(), true);
    let first = first_person();
    let v = m.view();
    let f = &m.folded;
    assert_eq!(*f.people, core_people::person::part_from_rows(&v));
    assert_eq!(*f.grant, core_grant::rows::part_from_rows(&v).0);
    assert_eq!(*f.setting, core_setting::SettingPart::from_rows(&v));
    assert!(!f.rooted);
    assert_eq!(f.rooting(), core_people::Rooting::None);
    assert_eq!(f.vault.state(), RootState::MadeNotRooted);
    assert_eq!(f.machine.everyone_in(), vec![MachineId(id("copy"))]);
    assert_eq!(f.machine.home(), Some(MachineId(id("copy"))));
    assert!(f.machine.record(&MachineId(id("copy"))).is_none());
    assert_eq!(f.owners(), &[first]);
    let read = m.read();
    assert_same(
        &Folded::at_open(&read.snapshot, &FoldContext::of(&read)).expect("open"),
        f,
    );
    let a = start_a(&m);
    assert!(
        m.take_all(&a.acts)
            .iter()
            .all(|o| *o == FoldOutcome::Counted)
    );
    assert!(m.folded.rooted);
    assert_eq!(m.folded.owners(), &[first]);
    let read = m.read();
    let refused = Folded::from_rows(&read.snapshot, &FoldContext::of(&read))
        .err()
        .map(|r| r.word);
    assert_eq!(refused, Some(crate::folded::ROOTED_STORE));
    assert_same(
        &Folded::at_open(&read.snapshot, &FoldContext::of(&read)).expect("open"),
        &m.folded,
    );
}

#[test]
fn t26_with_no_root_the_one_machine_is_named_by_its_signing_key() {
    let m = TestMachine::new(&tables(), true);
    let (_, key) = Signers::new().key();
    let read = m.read();
    let f = Folded::at_open_of_key(&read.snapshot, &FoldContext::of(&read), &key).expect("open");
    assert_eq!(f.machine.everyone_in(), vec![MachineId::of_key(&key)]);
    assert_eq!(f.machine.home(), Some(MachineId::of_key(&key)));
    assert_eq!(
        f.machine.machine_of_key(&key),
        Some(MachineId::of_key(&key))
    );
    assert_ne!(
        MachineId::of_key(&key),
        MachineId(id("copy")),
        "not the storage id"
    );
}

#[test]
fn va_3_the_commit_check_refuses_what_the_fold_counts() {
    let t = tables();
    let (mut m, mut a) = rooted(&t);
    let first = first_person();
    let heads = log::heads(&m.view());
    let drop_owner_key = a.s.sign(
        &a.owner,
        a.vault,
        KIND_KEY_REMOVED,
        removal(first, a.owner_pub),
        heads,
    );
    let root_removal = removal(first, a.recovery_pub);
    let drop_root = as_the_kit(
        &mut a,
        KIND_KEY_REMOVED,
        root_removal.clone(),
        vec![drop_owner_key.id()],
    );
    let read = m.read();
    let steps = fold_run(&read, &[drop_owner_key.clone(), drop_root]).expect("folds");
    assert_eq!(
        steps.iter().map(|s| s.outcome).collect::<Vec<_>>(),
        vec![FoldOutcome::Refused, FoldOutcome::Counted]
    );
    let after = &steps.last().expect("two steps").next;
    assert_eq!(
        check_ways_remain(&read.folded, after).err().map(|r| r.word),
        Some(core_people::words::RECOVERY_ROOT_MISSING)
    );
    a.s.seq.insert(a.recovery_pub, 0);
    let drop_root_alone = as_the_kit(
        &mut a,
        KIND_KEY_REMOVED,
        root_removal,
        log::heads(&m.view()),
    );
    assert_eq!(m.take(&drop_root_alone), FoldOutcome::Counted);
    assert_eq!(m.verdict(drop_root_alone.id()), Verdict::Proved);
    assert_eq!(
        check_ways_remain(&read.folded, &m.folded)
            .err()
            .map(|r| r.word),
        Some(core_people::words::RECOVERY_ROOT_MISSING)
    );
    assert!(
        m.folded
            .standing_of(&a.recovery_pub)
            .is_some_and(|s| s.until == Some(drop_root_alone.id()))
    );
    let late = a.s.next(
        &m,
        &a.recovery,
        a.vault,
        grant_kinds::GIVE,
        give_payload(Holder::person(first), powers::READ),
    );
    m.refuses(&late, SIGNER_WITHOUT_STANDING);
    m.refuses(&drop_owner_key, core_vault::words::ROOT_STAYS);
    assert_eq!(m.folded.people.person_of_key(&a.owner_pub), Some(first));
    assert!(
        m.folded
            .standing_of(&a.owner_pub)
            .is_some_and(|s| s.until.is_none())
    );
    let by_root = a.by_owner(
        &m,
        grant_kinds::GIVE,
        give_payload(Holder::person(first), powers::READ),
    );
    m.refuses(&by_root, core_grant::words::OWN_WIDENING);
}

fn leave(person: PersonId) -> Vec<u8> {
    bytes(&PutOut {
        person,
        how: PutOutHow::Leave,
    })
}

impl TestMachine {
    #[track_caller]
    fn refuses(&mut self, act: &SignedAct, reason: Name) {
        assert_eq!(self.take(act), FoldOutcome::Refused);
        assert_eq!(self.verdict(act.id()), Verdict::CountsForNothing(reason));
    }
}

fn first_owner_grant(a: &StartA) -> GrantId {
    GrantId::of(&[&a.acts[2].id().0.to_stored(), b"owner"])
}

#[test]
fn va_11_an_end_of_a_key_concurrent_with_its_act_stops_the_act_only_when_it_sorts_first() {
    in_both_orders_of(|| {
        let Second {
            m,
            mut a,
            p2,
            k2,
            acts,
            ..
        } = second();
        let public = a.s.ks.public(&k2).unwrap();
        let out = a.s.next(&m, &k2, a.vault, KIND_PERSON_PUT_OUT, leave(p2));
        let gone = a.by_owner(&m, KIND_KEY_REMOVED, removal(p2, public));
        let m = every_arrival_order(&acts, &[out.clone(), gone.clone()]);
        for act in [&out, &gone] {
            assert_eq!(m.verdict(act.id()), Verdict::Proved);
        }
        assert!(!m.folded.people.is_in(&p2));
        assert_eq!(m.folded.people.person_of_key(&public), None);
        assert!(m.folded.standing_of(&public).unwrap().until.is_some());
        assert!(!m.folded.ancestry().is_ancestor(&out.id(), &gone.id()));
        (out.id(), gone.id())
    });
}

#[test]
fn a_mark_moved_by_a_person_made_an_owner_at_the_same_moment_counts_for_nothing_in_every_arrival_order()
 {
    use core_decls::setting::SetBy;
    use core_setting::MarkMove;
    let key = core_setting::undo_send_window_key();
    let to = if key.set_by == SetBy::Risky {
        SetBy::Normal
    } else {
        SetBy::Risky
    };
    let mark = MarkMove {
        key: key.name.clone(),
        to,
    }
    .encode();
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys.push(key);
    let tables = Arc::new(put_together(&core, &[]).unwrap());
    in_both_orders_of(|| {
        let Second {
            mut a, mut acts, ..
        } = second();
        let mut m = TestMachine::new(&tables, false);
        m.take_all(&acts);
        let person = PersonId::of(&[b"an owner for a while"]);
        acts.push(a.admit(&mut m, person, PersonKind::Human));
        let (key, give, made) = made_an_owner_with_an_owner_key(&mut a, &mut m, person);
        acts.extend(made);
        acts.push(a.submit(&mut m, grant_kinds::TAKE_BACK, revoke_grant(give.id())));
        let again = a.by_owner(&m, grant_kinds::GIVE, grant_payload(&owner_role(person)));
        let unseen =
            a.s.next(&m, &key, a.vault, core_setting::ACT_MOVE_MARK, mark.clone());
        let m = every_arrival_order_on(&tables, &acts, &[again.clone(), unseen.clone()]);
        assert_eq!(m.verdict(again.id()), Verdict::Counted);
        assert!(matches!(
            m.verdict(unseen.id()),
            Verdict::CountsForNothing(_)
        ));
        (again.id(), unseen.id())
    });
}

enum End {
    Concurrent,
    WaitingOnParent,
}

fn removed_signer(end: End) -> (ActId, ActId) {
    let Second {
        mut m,
        mut a,
        p2,
        k2,
        acts,
        ..
    } = second();
    let public = a.s.ks.public(&k2).unwrap();
    let (_, new_key, payload) = enrolment(&mut a, p2);
    let enrol = a.s.next(&m, &k2, a.vault, KIND_KEY_ENROLLED, payload);
    let mut late = Vec::new();
    let parents = match end {
        End::Concurrent => log::heads(&m.view()),
        End::WaitingOnParent => {
            let parent = a.by_owner(
                &m,
                grant_kinds::GIVE,
                give_payload(Holder::person(p2), powers::WORK),
            );
            let id = parent.id();
            late.push(parent);
            vec![id]
        }
    };
    let gone = a.s.sign(
        &a.owner,
        a.vault,
        KIND_KEY_REMOVED,
        removal(p2, public),
        parents,
    );
    assert_eq!(m.take(&enrol), FoldOutcome::Counted);
    assert_eq!(m.folded.people.person_of_key(&new_key), Some(p2));
    let (enrolled, removed) = (enrol.id(), gone.id());
    late.extend([gone, enrol]);
    let m = every_arrival_order(&acts, &late);
    assert_eq!(m.verdict(removed), Verdict::Proved);
    assert_eq!(
        m.verdict(enrolled),
        Verdict::CountsForNothing(SIGNER_WITHOUT_STANDING)
    );
    assert!(log::in_log(&m.view(), &enrolled));
    assert_eq!(m.folded.people.person_of_key(&new_key), None);
    assert_eq!(m.folded.people.person_of_key(&public), None);
    (enrolled, removed)
}

#[test]
fn t2_an_end_that_waits_on_its_parent_reaches_an_act_of_its_moment_in_every_arrival_order() {
    removed_signer(End::WaitingOnParent);
}

#[test]
fn an_act_whose_signer_key_has_an_unseen_proved_end_counts_for_nothing() {
    in_both_orders_of(|| removed_signer(End::Concurrent));
}

#[test]
fn t2_two_owners_of_whom_neither_holds_the_root_never_leave_the_vault_without_an_owner() {
    let mut survivors = BTreeSet::new();
    in_both_orders_of(|| {
        let Second {
            mut m,
            mut a,
            p2,
            k2,
            mut acts,
            ..
        } = second();
        let first = first_person();
        acts.push(a.give(&mut m, &owner_role(p2)));
        let (_, to) = a.s.key();
        acts.push(a.submit(
            &mut m,
            core_vault::part::KIND_ROOT_HANDED_ON,
            bytes(&core_vault::part::RootHandedOn { to }),
        ));
        assert_eq!(m.folded.owners().len(), 2);
        let not_owner =
            a.s.next(&m, &k2, a.vault, KIND_PERSON_PUT_OUT, put_out(first));
        m.refuses(&not_owner, core_people::words::NOT_AN_OWNER_KEY);
        acts.push(not_owner);
        let (key, by_kit) = an_owner_key_from_their_kit(&mut a, &mut m, p2, &k2);
        acts.extend(by_kit);
        let out_second = a.by_owner(&m, KIND_PERSON_PUT_OUT, put_out(p2));
        let out_first =
            a.s.next(&m, &key, a.vault, KIND_PERSON_PUT_OUT, put_out(first));
        for [early, late] in [[&out_first, &out_second], [&out_second, &out_first]] {
            let mut m = TestMachine::new(&tables(), false);
            m.take_all(&acts);
            assert_eq!(m.take(early), FoldOutcome::Counted);
            m.take(late);
            assert_same(&opened(&m), &m.folded);
            let read = m.read();
            let (_, words) = fold_log(&read.snapshot, &FoldContext::of(&read)).unwrap();
            let verdict = |act: &SignedAct| {
                words
                    .iter()
                    .find(|(id, _)| *id == act.id())
                    .unwrap()
                    .1
                    .verdict
                    .clone()
            };
            let (wins, loses, stays, out) = if out_second.id() < out_first.id() {
                (&out_second, &out_first, first, p2)
            } else {
                (&out_first, &out_second, p2, first)
            };
            let position = |act: &SignedAct| {
                m.folded
                    .order()
                    .iter()
                    .position(|id| *id == act.id())
                    .unwrap()
            };
            assert!(position(wins) < position(loses));
            assert_eq!(verdict(wins), Verdict::Proved);
            assert_eq!(
                verdict(loses),
                Verdict::CountsForNothing(core_grant::words::LAST_OWNER)
            );
            assert_eq!(m.folded.owners(), &[stays]);
            assert!(m.folded.people.is_in(&stays) && !m.folded.people.is_in(&out));
            survivors.insert(stays);
        }
        (out_first.id(), out_second.id())
    });
    assert_eq!(survivors.len(), 2);
}

#[test]
fn a_standing_grant_row_that_a_late_take_back_reaches_is_deleted_when_the_log_is_folded_again() {
    in_both_orders_of(|| {
        let Second {
            mut m,
            mut a,
            p2,
            k2,
            mut acts,
            ..
        } = second();
        let owner = a.give(&mut m, &owner_role(p2));
        let take = a.by_owner(&m, grant_kinds::TAKE_BACK, revoke_grant(owner.id()));
        acts.push(owner);
        let holder = Holder::person(first_person());
        let give = Give {
            reach: Reach::At(Place::whole_world(id("a world"))),
            ..give_of(holder, powers::READ)
        };
        let under =
            a.s.next(&m, &k2, a.vault, grant_kinds::GIVE, grant_payload(&give));
        let grant = GrantId::of(&[&under.id().0.to_stored()]);
        let row = RowKey::by_id(core_grant::rows::TABLE_GRANT, grant.0);
        let stands = |view: &core_store::Snapshot| {
            let (part, unreadable) = core_grant::rows::part_from_rows(view);
            assert!(unreadable.is_empty());
            part.standing_of(&holder).iter().any(|g| g.id == grant)
        };
        assert_eq!(m.take(&under), FoldOutcome::Counted);
        assert!(stands(&m.view()));
        let stood = m.view().get(&row).unwrap();
        assert_eq!(m.take(&take), FoldOutcome::Counted);
        assert!(matches!(
            m.verdict(under.id()),
            Verdict::CountsForNothing(_)
        ));
        let live = &m.folded.grant;
        assert!(!live.standing_of(&holder).iter().any(|g| g.id == grant));
        assert!(
            core_grant::rows::rewrite_rows_with_deletes(&m.view(), live, &vault_place()).is_empty()
        );
        assert!(!stands(&m.view()));
        let now = m.view().get(&row);
        assert_eq!(now.is_some(), live.grant(&grant).is_some());
        assert_ne!(now, Some(stood));
        assert_ne!(
            live.grant(&grant).map(|g| g.1),
            Some(core_grant::GrantState::Standing)
        );
        let ids = (take.id(), under.id());
        let merged = every_arrival_order(&acts, &[take, under]);
        assert_same(&m.folded, &merged.folded);
        ids
    });
}

#[test]
fn t2_an_end_never_takes_the_standing_of_the_roots_holder_in_any_arrival_order() {
    for owner in [false, true] {
        let Second {
            mut m,
            mut a,
            p2,
            k2,
            mut acts,
            ..
        } = second();
        let (person, key) = if owner {
            let p3 = PersonId::of(&[b"a second owner"]);
            acts.push(a.admit(&mut m, p3, PersonKind::Human));
            let (key, _, made) = made_an_owner_with_an_owner_key(&mut a, &mut m, p3);
            acts.extend(made);
            (p3, key)
        } else {
            (p2, k2)
        };
        let first = first_person();
        let against_root = a.s.next(
            &m,
            &key,
            a.vault,
            KIND_KEY_REMOVED,
            removal(first, a.owner_pub),
        );
        let out = a.by_owner(&m, KIND_PERSON_PUT_OUT, put_out(person));
        if owner {
            m.refuses(&against_root, core_vault::words::ROOT_STAYS);
        }
        let m = every_arrival_order(&acts, &[against_root.clone(), out.clone()]);
        assert_eq!(m.verdict(out.id()), Verdict::Proved);
        let verdict = log::verdict(&m.view(), &against_root.id());
        assert!(matches!(verdict, Some(Verdict::CountsForNothing(_))));
        if owner {
            assert_eq!(
                verdict,
                Some(Verdict::CountsForNothing(core_vault::words::ROOT_STAYS))
            );
        }
        assert!(!m.folded.people.is_in(&person));
        assert_eq!(m.folded.people.person_of_key(&a.owner_pub), Some(first));
        assert_eq!(m.folded.owners(), &[first]);
    }
}

fn every_arrival_order(base: &[SignedAct], late: &[SignedAct]) -> TestMachine {
    every_arrival_order_on(&tables(), base, late)
}

fn every_arrival_order_on(
    tables: &Arc<Tables>,
    base: &[SignedAct],
    late: &[SignedAct],
) -> TestMachine {
    every_arrival_order_with(tables, base, late, |_, _| {})
}

/// Every arrival order must agree with the first and with the log at reopen.
/// The reference fold depends only on the acts, so compare it once per set.
fn every_arrival_order_with(
    tables: &Arc<Tables>,
    base: &[SignedAct],
    late: &[SignedAct],
    prepare: impl Fn(&mut TestMachine, usize),
) -> TestMachine {
    let orders = orders(late.len());
    let mut first: Option<TestMachine> = None;
    for (index, order) in orders.into_iter().enumerate() {
        let mut m = TestMachine::new(tables, false);
        m.take_all(base);
        prepare(&mut m, index);
        for i in &order {
            arrive(&mut m, &late[*i]);
        }
        assert_same(&opened_as(&m, first.is_none()), &m.folded);
        match &first {
            Some(f) => {
                assert_same(&f.folded, &m.folded);
                for act in late {
                    assert_eq!(
                        log::verdict(&f.view(), &act.id()),
                        log::verdict(&m.view(), &act.id()),
                        "arrival order {order:?}"
                    );
                }
            }
            None => first = Some(m),
        }
    }
    first.expect("one arrival order")
}

pub(crate) fn enrolment(a: &mut StartA, person: PersonId) -> (KeyHandle, PublicKey, Vec<u8>) {
    let (k, public) = a.s.key();
    (k, public, a.s.device(a.vault, person, &k))
}

#[test]
fn t2_two_keys_of_one_person_that_remove_each_other_at_the_same_moment_both_end() {
    let Second {
        mut m,
        mut a,
        p2,
        k2,
        mut acts,
        ..
    } = second();
    let k2_pub = a.s.ks.public(&k2).expect("the second person's key");
    let (k3, k3_pub, enrol) = enrolment(&mut a, p2);
    let enrol = a.s.next(&m, &k2, a.vault, KIND_KEY_ENROLLED, enrol);
    assert_eq!(m.take(&enrol), FoldOutcome::Counted);
    acts.push(enrol);

    let e1 =
        a.s.next(&m, &k2, a.vault, KIND_KEY_REMOVED, removal(p2, k3_pub));
    let e2 =
        a.s.next(&m, &k3, a.vault, KIND_KEY_REMOVED, removal(p2, k2_pub));
    let mut m = every_arrival_order(&acts, &[e1.clone(), e2.clone()]);
    for (end, key) in [(&e1, k3_pub), (&e2, k2_pub)] {
        assert_eq!(m.verdict(end.id()), Verdict::Proved);
        assert_eq!(m.folded.people.person_of_key(&key), None);
        assert!(
            m.folded
                .standing_of(&key)
                .is_some_and(|s| s.until.is_some())
        );
    }
    assert!(m.folded.people.is_in(&p2));
    for key in [&k2, &k3] {
        let (_, k_pub, enrol) = enrolment(&mut a, p2);
        let late = a.s.next(&m, key, a.vault, KIND_KEY_ENROLLED, enrol);
        assert_eq!(m.take(&late), FoldOutcome::Refused);
        assert_eq!(
            m.verdict(late.id()),
            Verdict::CountsForNothing(SIGNER_WITHOUT_STANDING)
        );
        assert_eq!(m.folded.people.person_of_key(&k_pub), None);
    }
}

#[test]
fn t2_a_take_back_reaches_an_act_made_under_the_grant_at_the_same_moment_in_every_arrival_order() {
    for round in 0u8..4 {
        let Second {
            mut m,
            mut a,
            p2,
            k2,
            mut acts,
            ..
        } = second();

        let give = a.give(&mut m, &give_of(Holder::person(p2), powers::INVITE));
        let take = a.by_owner(&m, grant_kinds::TAKE_BACK, revoke_grant(give.id()));
        acts.push(give);
        let p3 = PersonId::of(&[b"third", &[round]]);
        let admit = a.s.next(
            &m,
            &k2,
            a.vault,
            KIND_PERSON_ADMITTED,
            admission(p3, PersonKind::Human),
        );
        assert_eq!(m.take(&admit), FoldOutcome::Counted);
        let m = every_arrival_order(&acts, &[take.clone(), admit.clone()]);
        assert_eq!(m.verdict(take.id()), Verdict::Proved);
        assert!(
            matches!(m.verdict(admit.id()), Verdict::CountsForNothing(_)),
            "round {round}"
        );
        assert!(!m.folded.people.is_in(&p3), "round {round}");
        assert!(log::in_log(&m.view(), &admit.id()));
    }
}
const LINK_SECRET: [u8; 32] = [42; 32];

fn invite_by_link(
    m: &mut TestMachine,
    a: &mut StartA,
    cosigner: &KeyHandle,
    nonce: u8,
) -> core_people::InvitationId {
    use core_people::invitee::{LinkInvite, PURPOSE_INVITER_ADMISSION, invite_by_link};
    let args = LinkInvite {
        inviter: first_person(),
        kind: PersonKind::Human,
        label: "the second person".into(),
        machine: id("copy"),
        now: Moment(10),
        lasts: 1_000,
        nonce: [nonce; 32],
        secret: LINK_SECRET,
        invitee_key: None,
        vault: Some(a.vault),
    };
    let d = invite_by_link(&m.folded.people, args).expect("the invite is drafted");
    let invitation = d.invitation.id;
    let terms = d
        .terms
        .clone()
        .expect("a rooted vault's invitation has terms");
    let cosign = (
        a.s.ks.public(cosigner).expect("a key of this test"),
        a.s.ks
            .sign(cosigner, PURPOSE_INVITER_ADMISSION, &terms.message())
            .expect("the inviter's key signs the terms"),
    );
    let batch = d
        .batch(&m.folded.people, &m.folded.rooting(), Some(cosign), place())
        .expect("the invitation's row");
    m.seed(batch);
    invitation
}

fn invitee_accept(
    m: &TestMachine,
    a: &mut StartA,
    invitation: core_people::InvitationId,
) -> (KeyHandle, PublicKey, SignedAct) {
    use core_people::invitee::{
        PURPOSE_INVITEE_PROOF, PresentedInvitee, invitee_accept_draft, invitee_message,
        prove_invitee,
    };
    let (nh, nk) = a.s.key();
    let ch = core_people::Challenge {
        vault: Some(a.vault),
        machine: id("copy"),
        nonce: [7; 32],
        at: Moment(20),
    };
    let signature =
        a.s.ks
            .sign(
                &nh,
                PURPOSE_INVITEE_PROOF,
                &invitee_message(&ch, &invitation),
            )
            .expect("the invitee signs");
    let presented = PresentedInvitee {
        invitation,
        secret: LINK_SECRET,
        key: nk,
        signature,
    };
    let proved = prove_invitee(&m.view(), &presented, &ch).expect("the invitee is proved");
    let d = invitee_accept_draft(&m.view(), &proved, LINK_SECRET, KeyClass::Device)
        .expect("the accept is drafted");
    let act = a.s.next(m, &nh, a.vault, d.kind, d.payload);
    (nh, nk, act)
}

#[test]
fn an_invitees_accept_signed_by_its_new_key_counts_and_that_key_then_speaks_for_the_new_person() {
    let Second { mut m, mut a, .. } = second();
    let owner = a.owner;
    let invitation = invite_by_link(&mut m, &mut a, &owner, 1);
    let (_, _, good) = invitee_accept(&m, &mut a, invitation);
    let mut wrong: core_people::invitee::InviteeAccepted = good.read().expect("People's payload");
    wrong.secret = [1; 32];
    let (wh, _) = a.s.key();
    let wrong = a.s.next(
        &m,
        &wh,
        a.vault,
        core_people::acts::KIND_INVITEE_ACCEPTED,
        bytes(&wrong),
    );
    m.refuses(&wrong, core_people::words::INVITATION_SECRET_WRONG);
    let (nh, nk, accept) = invitee_accept(&m, &mut a, invitation);
    let person = accept
        .read::<core_people::invitee::InviteeAccepted>()
        .expect("payload")
        .admission
        .terms
        .person;
    assert!(!m.folded.people.is_in(&person));
    assert_eq!(m.take(&accept), FoldOutcome::Counted);
    assert_eq!(m.verdict(accept.id()), Verdict::Counted);
    assert!(m.folded.people.is_in(&person));
    assert_eq!(m.folded.people.person_of_key(&nk), Some(person));
    assert_eq!(
        m.folded.people.key_standing_acts(&nk),
        (Some(accept.id()), None)
    );
    let leave = a.s.next(
        &m,
        &nh,
        a.vault,
        KIND_PERSON_PUT_OUT,
        bytes(&PutOut {
            person,
            how: PutOutHow::Leave,
        }),
    );
    assert_eq!(m.take(&leave), FoldOutcome::Counted);
    assert!(!m.folded.people.is_in(&person));
    assert_same(&opened(&m), &m.folded);
}

#[test]
fn an_invitees_accept_after_the_inviters_key_was_removed_is_refused() {
    let Second { mut m, mut a, .. } = second();

    let (inviter, _) = a.enrol(&mut m, first_person());
    let public = a.s.ks.public(&inviter).unwrap();
    let invitation = invite_by_link(&mut m, &mut a, &inviter, 2);
    a.submit(&mut m, KIND_KEY_REMOVED, removal(first_person(), public));
    let (_, nk, accept) = invitee_accept(&m, &mut a, invitation);
    m.refuses(&accept, core_people::words::NO_VOUCHER);
    assert_eq!(m.folded.people.person_of_key(&nk), None);
}

#[test]
fn three_ends_of_one_moment_of_which_one_saw_another_give_one_state_in_every_arrival_order() {
    use core_machine::acts::{
        KIND_REMOVED, Removal,
        RemovalReason::{ByOwner, GaveUp},
    };
    use core_machine::pairing::{LinkAnswer, answer_pin, redeem, show_link};
    use core_replica::copies::{
        compare_with_home, countersign_compare, keep_compare, point_at_home,
    };
    use core_replica::holding::{Carriage, Holding, record_holding};
    use core_setting::{ACT_SET, SettingActPayload, SettingPlace, SlotWrite};
    use core_vault::checkpoint::{PairingPin, QuorumPolicy};

    let tables = tables();
    let (mut author, mut a) = rooted(&tables);
    let home = author.folded.machine.effective_home().unwrap();
    let mut base = a.acts.clone();
    let paired = [7, 8].map(|nonce| {
        let pin = PairingPin {
            vault: a.vault,
            checkpoint: None,
            quorum: QuorumPolicy::owner_roots([a.owner_pub]),
        };
        let yours = Some(LinkAnswer {
            owner: first_person(),
            class: MachineClass::Yours,
        });
        let (link, shown) = show_link(
            &author.view(),
            &author.folded.machine,
            home,
            [nonce; 32],
            pin,
            Reach::Vault,
            yours,
            None,
            Moment(5),
            place(),
        )
        .unwrap();
        author.seed(shown);
        let (key, _) = a.s.key();
        let reply = answer_pin(&a.s.ks, &key, &link.offer()).unwrap();
        let redeemed = redeem(&author.view(), home, &reply).unwrap();
        author.seed(redeemed.batch);
        for draft in redeemed.acts {
            base.push(a.submit(&mut author, draft.kind, draft.payload));
        }
        (redeemed.machine, key)
    });
    let point = point_at_home(&author.view(), &[], home, Moment(20));
    let records = paired.map(|(machine, key)| {
        let record =
            compare_with_home(&author.view(), &[], &point, machine, &a.s.ks, &key).unwrap();
        countersign_compare(&point, &record, &author.folded.machine, &a.s.ks, &a.machine).unwrap()
    });
    let writes = vec![SlotWrite::set(
        core_machine::settings::KEY_REMOVE_LAST_FULL_COPY,
        SettingPlace::Vault,
        &core_decls::setting::Value::Bool(true),
        vec![],
    )];
    let relax = a.by_owner(&author, ACT_SET, SettingActPayload { writes }.encode());
    let parent = relax.id();
    base.push(relax);
    let [(one, _), (two, _)] = paired;
    let mut end = |key, machine, reason, parent| {
        a.s.sign(
            &key,
            a.vault,
            KIND_REMOVED,
            bytes(&Removal { machine, reason }),
            vec![parent],
        )
    };
    let first = end(a.owner, one, ByOwner, parent);
    let second = end(a.owner, two, ByOwner, first.id());
    let home_gone = end(a.machine, home, GaveUp, parent);
    let late = [first, second, home_gone];
    let m = every_arrival_order_with(&tables, &base, &late, |m, index| {
        // Local copy proofs vary independently of the replicated log.
        if index % 2 == 0 {
            return;
        }
        for record in &records {
            m.seed(keep_compare(record));
        }
        for (machine, _) in paired {
            let holding = Holding {
                machine,
                level: core_machine::settings::ResidenceLevel::FullCopy.residence(),
                carriage: Carriage::whole_vault(),
                compared_at: None,
            };
            m.seed(record_holding(&m.view(), &holding));
        }
    });
    for (act, machine) in late.iter().zip([one, two, home]) {
        assert_eq!(m.verdict(act.id()), Verdict::Proved);
        assert!(!m.folded.machine.is_in(&machine));
    }
}

#[test]
fn removing_the_home_machine_counts_for_nothing_while_the_risky_setting_is_off() {
    use core_machine::acts::RemovalReason;
    let Second { mut m, mut a, .. } = second();
    let home = m.folded.machine.effective_home().expect("the home machine");
    assert!(m.folded.machine.is_in(&home));
    let removal = a.by_owner(
        &m,
        core_machine::acts::KIND_REMOVED,
        bytes(&core_machine::acts::Removal {
            machine: home,
            reason: RemovalReason::ByOwner,
        }),
    );
    m.take(&removal);
    assert_eq!(
        log::verdict(&m.view(), &removal.id()),
        Some(Verdict::CountsForNothing(
            core_machine::words::LAST_FULL_COPY
        ))
    );
    assert!(m.folded.machine.is_in(&home));
}

#[test]
#[ignore]
fn fold_cost_of_a_step_at_the_tip_and_of_folding_again() {
    for n in [100usize, 400] {
        let Second {
            mut m, mut a, p2, ..
        } = second();
        let fork_point = log::heads(&m.view());
        for _ in 0..n {
            let give = a.by_owner(
                &m,
                grant_kinds::GIVE,
                give_payload(Holder::person(p2), powers::READ),
            );
            m.take(&give);
        }
        let tip = a.by_owner(
            &m,
            grant_kinds::GIVE,
            give_payload(Holder::person(p2), powers::READ),
        );
        let t = std::time::Instant::now();
        let step = fold_one(&m.read(), &tip).expect("folds");
        let at_tip = t.elapsed();
        assert_eq!(step.outcome, FoldOutcome::Counted);
        let late = as_the_kit(
            &mut a,
            grant_kinds::GIVE,
            give_payload(Holder::person(p2), powers::WORK),
            fork_point,
        );
        let t = std::time::Instant::now();
        let step = fold_one(&m.read(), &late).expect("folds");
        let again = t.elapsed();
        assert_eq!(step.outcome, FoldOutcome::Counted);
        let acts = log::acts(&m.view());
        let t = std::time::Instant::now();
        assert!(acts.iter().all(SignedAct::verify));
        let verify = t.elapsed();
        println!(
            "log of {} acts: a step at the tip {:?}; a concurrent step, folded again, {:?}; of which checking every signature once {:?}",
            m.folded.order().len(),
            at_tip,
            again,
            verify
        );
    }
}

#[test]
#[ignore]
fn fold_cost_of_a_chain_with_a_hundred_take_backs() {
    let Second {
        mut m, mut a, p2, ..
    } = second();
    let mut before_the_tip = log::heads(&m.view());
    for _ in 0..100 {
        let give = a.by_owner(
            &m,
            grant_kinds::GIVE,
            give_payload(Holder::person(p2), powers::READ),
        );
        m.take(&give);
        before_the_tip = log::heads(&m.view());
        let take = TakeBack {
            grant: GrantId::of(&[&give.id().0.to_stored()]),
        };
        let take = a.by_owner(&m, grant_kinds::TAKE_BACK, grant_payload(&take));
        m.take(&take);
    }
    let read = m.read();
    let cx = FoldContext::of(&read);
    let t = std::time::Instant::now();
    let (f, _) = fold_log(&read.snapshot, &cx).expect("the log folds");
    let whole = t.elapsed();
    let n = f.order().len();
    let late = as_the_kit(
        &mut a,
        grant_kinds::GIVE,
        give_payload(Holder::person(p2), powers::WORK),
        before_the_tip,
    );
    let t = std::time::Instant::now();
    let step = fold_one(&m.read(), &late).expect("folds");
    let again = t.elapsed();
    assert_eq!(step.outcome, FoldOutcome::Counted);
    println!(
        "a chain of {n} acts with 100 take-backs: folded in {whole:?} ({:?} an act); a step of the tip's own moment, folded again, {again:?}",
        whole / n as u32
    );
}

#[test]
fn signer_owner_access_rejects_machine_signed_and_actor_bearing_acts() {
    use core_decls::grant::{OwnerAccess, owner_open_key};
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
    use core_people::invitee::{
        InvitationTerms, InviteeAcceptedByAccount, InviterAdmission,
        PURPOSE_INVITER_ADMISSION_BY_ACCOUNT, secret_commitment,
    };
    use core_people::{InvitationId, acts::KIND_INVITEE_ACCEPTED_BY_ACCOUNT};
    use core_setting::{ACT_SET, SettingActPayload, SettingPlace, SlotId, SlotWrite};

    let verb = Name::new("probe.secret");
    let key = owner_open_key(verb.as_str()).unwrap();
    let power = core_grant::judge::setting_key_power(&key).unwrap();
    let open_key = KeyDecl::new(
        key.clone(),
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky();
    let (mut m, mut a) = settings::probed([open_key]);
    let home = m.folded.machine.first_machine().unwrap();
    a.submit(
        &mut m,
        grant_kinds::GIVE,
        give_payload(Holder::machine(home.0), powers::SIGN_PEOPLE_IN),
    );
    let bob = PersonId::of(&[b"account"]);
    let invitation = InvitationId::of(&[b"invite"]);
    let secret = [7; 32];
    let terms = InvitationTerms {
        vault: Some(a.vault),
        invitation,
        person: bob,
        kind: PersonKind::Human,
        inviter: first_person(),
        machine: home.0,
        ends_at: Moment(10_000),
        secret: secret_commitment(&invitation, &secret),
        invitee_key: None,
    };
    let signature =
        a.s.ks
            .sign(
                &a.owner,
                PURPOSE_INVITER_ADMISSION_BY_ACCOUNT,
                &terms.message(),
            )
            .unwrap();
    let accepted = InviteeAcceptedByAccount {
        admission: InviterAdmission {
            terms,
            key: a.owner_pub,
            signature,
        },
        secret,
        subject: id("bob subject"),
    };
    let accept = a.s.with_actor(
        &m,
        &a.machine,
        a.vault,
        KIND_INVITEE_ACCEPTED_BY_ACCOUNT,
        bytes(&accepted),
        Some(bob.0),
    );
    assert_eq!(m.take(&accept), FoldOutcome::Counted);
    assert!(m.folded.people.is_in(&bob));
    assert_eq!(m.folded.people.account_of(&bob).unwrap().machine, home.0);
    let (bob_key, _) = a.enrol(&mut m, bob);
    let named = a.give(&mut m, &give_of(Holder::person(bob), power));
    let grant = GrantId::of(&[&named.id().0.to_stored()]);
    let slot = SlotId {
        key: key.clone(),
        place: SettingPlace::Vault,
    };

    let check = |m: &TestMachine, a: &mut StartA, setting_open, expected| {
        // Signing the hypothetical acts here must leave the next committed sequence intact.
        let seq = a.s.seq.clone();
        for (signer, actor) in [
            (a.machine, Some(bob.0)),
            (a.machine, None),
            (bob_key, Some(bob.0)),
        ] {
            let act =
                a.s.with_actor(m, &signer, a.vault, Name::new("probe.act"), vec![], actor);
            if signer == a.machine && actor.is_some() {
                assert_eq!(signer_machine(&m.folded, &act), Some(home));
                assert_eq!(signer_proves(&m.folded, &act).map(|p| p.person), Some(bob));
            }
            assert!(direct_signer(&m.folded, &act).is_none());
        }
        for (signer, want) in [(bob_key, expected), (a.owner, OwnerAccess::Direct)] {
            let act =
                a.s.next(m, &signer, a.vault, Name::new("probe.act"), vec![]);
            let proof = direct_signer(&m.folded, &act).unwrap();
            let at = act_at(&m.folded, act.id(), &act);
            let query = core_grant::judge::OwnerAccessAtIn {
                caller: Some(proof.person),
                direct_eligible: proof.owner_grade(),
                verb: &verb,
                at: &Reach::Vault,
                grants: &m.folded.grant,
                people: &m.folded.people,
                chain: &ParentChain::default(),
                act_moment: act.body.at,
                act: &at,
                setting_open,
            };
            assert_eq!(core_grant::judge::owner_access_at(&query), want);
        }
        a.s.seq = seq;
    };
    let named = || OwnerAccess::Named {
        grant,
        giver: first_person(),
    };
    check(&m, &mut a, false, named());
    let open = SettingActPayload {
        writes: vec![SlotWrite::set(
            key,
            SettingPlace::Vault,
            &Value::Bool(true),
            vec![],
        )],
    };
    a.submit(&mut m, ACT_SET, open.encode());
    let revision = m
        .folded
        .setting
        .slot_revision(&slot, &m.tables.keys)
        .unwrap();
    assert_eq!(revision.value, Some(Value::Bool(true)));
    assert_eq!(
        revision.standing,
        core_decls::setting::SlotStanding::Settled
    );
    check(&m, &mut a, true, named());
    a.submit(
        &mut m,
        grant_kinds::TAKE_BACK,
        grant_payload(&TakeBack { grant }),
    );
    check(&m, &mut a, true, OwnerAccess::Closed);
}

#[test]
fn p08_limit_leave_block_atomic_move_issuer_loss_owner_basis_and_restrictions_only() {
    use FoldOutcome::{Counted, Refused};
    use core_grant::{
        BindingId, BindingState, Change as Edit, ChangeSet, EndMembership, GiveV2, GrantTarget,
        Impact, Limit, LimitKind, Membership, Regime, circles::starter,
    };
    let mut v = second();
    let (owner_key, user_key) = (v.a.owner, v.k2);
    let owner = first_person();
    let owners = v.m.folded.grant.owner_selector(&v.m.folded.people);
    assert!(owners[&owner].contains(&v.a.owner_pub));
    assert!(!owners.contains_key(&v.p2));
    let root = first_owner_grant(&v.a);
    let subject = Holder::person(v.p2);
    let now = Moment(100);
    let circle = starter("guests");
    let pins = |v: &Second| v.m.folded.effective_grants(subject, circle, now).pins;
    let before = pins(&v);
    let member = |slot| Membership {
        subject,
        circle: starter(slot),
        pin: None,
        expires: None,
        timed_release: false,
    };
    let set = |change, authored_under| ChangeSet {
        change_set_id: id("membership change"),
        authored_under,
        change,
    };
    let submit = |v: &mut Second, key, edit: ChangeSet, expected| {
        let act = v.a.s.next(&v.m, &key, v.a.vault, edit.kind(), bytes(&edit));
        assert_eq!(v.m.take(&act), expected, "{:?}", edit.change);
        act.id().0
    };
    let write = |v: &mut Second, change| submit(v, owner_key, set(change, Some(root)), Counted);
    let add = write(&mut v, Edit::Bind(member("guests")));
    let guests = BindingId::of(&[&add.to_stored()]);
    let joined = pins(&v);
    assert_ne!(joined.membership, before.membership);
    assert_eq!(joined.limits, before.limits);
    let expand = GiveV2 {
        target: GrantTarget::Conditional(circle),
        powers: [powers::ARCHIVE].into(),
        reach: Reach::Vault,
        regime: Regime::Bound {
            sponsor_basis: root,
        },
        authored_under: root,
        parents: [add].into(),
        change_set_id: id("expansion"),
        kind: core_grant::GrantKind::Ordinary,
    };
    v.a.submit(&mut v.m, grant_kinds::GIVE_V2, bytes(&expand));
    assert_ne!(pins(&v).clause_heads, joined.clause_heads);
    let allowed = |v: &Second, power: Name, at| {
        core_grant::judge_with(
            &subject,
            &power,
            &Reach::Vault,
            &v.m.folded.grant,
            v.m.folded.role_table(),
            &v.m.folded.people,
            &Default::default(),
            Moment(at),
        )
        .is_yes()
    };
    assert!(allowed(&v, powers::ARCHIVE, 100));
    let end = |binding| EndMembership {
        binding,
        keep: BTreeSet::new(),
    };
    let mv = set(
        Edit::Move {
            from: end(guests),
            to: member("collaborators"),
        },
        Some(root),
    );
    let preview =
        v.m.folded
            .grant
            .preview(
                mv.clone(),
                owner,
                now,
                &v.m.folded.people,
                v.m.folded.role_table(),
                &Default::default(),
            )
            .unwrap();
    assert_eq!(preview.change_set_id, mv.change_set_id);
    assert!(matches!(
        &preview.impacts[..],
        [
            Impact::Positive { added: false, .. },
            Impact::Positive { added: true, .. }
        ]
    ));
    assert!(!allowed(&v, powers::WORK, 100));
    let moved = submit(&mut v, owner_key, mv, Counted);
    assert!(!allowed(&v, powers::ARCHIVE, 100));
    assert!(allowed(&v, powers::WORK, 100));
    let leave = Edit::Leave(end(BindingId::of(&[&moved.to_stored()])));
    submit(&mut v, user_key, set(leave, None), Counted);
    assert!(!allowed(&v, powers::WORK, 100));
    assert!(allowed(&v, powers::READ, 100));

    let grant = v.a.give(&mut v.m, &give_of(subject, powers::TAKE_BACK));
    assert_ne!(pins(&v).subject, before.subject);
    let admin = GrantId::of(&[&grant.id().0.to_stored()]);
    let block = |subject, expires| {
        Edit::Block(Limit {
            subject,
            reach: Reach::Vault,
            kind: LimitKind::Deny,
            expires,
        })
    };
    let lockout = block(Holder::person(owner), None);
    submit(&mut v, user_key, set(lockout.clone(), Some(admin)), Refused);
    let refused = submit(&mut v, owner_key, set(lockout, Some(root)), Refused);
    assert_eq!(
        v.m.verdict(ActId(refused)),
        Verdict::CountsForNothing(core_grant::words::LAST_OWNER)
    );
    let deny = set(block(subject, None), Some(admin));
    let limit = submit(&mut v, user_key, deny, Counted);
    assert_ne!(pins(&v).limits, before.limits);
    v.a.submit(&mut v.m, grant_kinds::TAKE_BACK, revoke_grant(grant.id()));
    assert!(!allowed(&v, powers::READ, 100));
    write(&mut v, Edit::ReleaseLimit(limit));
    assert!(allowed(&v, powers::READ, 100));
    write(&mut v, block(subject, Some(Moment(200))));
    assert!(!allowed(&v, powers::READ, 100));
    assert!(allowed(&v, powers::READ, 200));

    let mut c =
        v.m.folded
            .grant
            .circles()
            .find(|c| c.id == circle)
            .unwrap()
            .clone();
    c.restrictions.insert(powers::READ);
    write(&mut v, Edit::Circle(c));
    let add = write(&mut v, Edit::Bind(member("guests")));
    let binding = BindingId::of(&[&add.to_stored()]);
    assert!(allowed(&v, powers::ARCHIVE, 200));
    let leave = set(Edit::Leave(end(binding)), None);
    submit(&mut v, user_key, leave, Counted);
    assert_eq!(
        v.m.folded.grant.binding_state(binding, now),
        Some(BindingState::RestrictionsOnly)
    );
    assert!(!allowed(&v, powers::READ, 200));
    assert!(!allowed(&v, powers::ARCHIVE, 200));
    write(&mut v, Edit::ReleaseRestrictions(binding));
    assert!(allowed(&v, powers::READ, 200));
    let mut timed = member("guests");
    timed.expires = Some(Moment(250));
    timed.timed_release = true;
    write(&mut v, Edit::Bind(timed));
    assert!(!allowed(&v, powers::READ, 249));
    assert!(allowed(&v, powers::READ, 250));
}

#[test]
fn p07_legacy_seven_tags_and_fingerprints_roundtrip_without_circle_collision() {
    use crate::judge::setting_proposal::{check_circle, setting_context};
    use crate::opening::OnceTarget;
    use SettingPlace::*;
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
    use core_setting::{CircleRecord, SettingActPayload, SettingPlace, SlotWrite};
    let key = Name::new("probe.ceiling");
    let (x, y) = (id("same slot id"), id("person"));
    let mut digests = BTreeSet::new();
    let mut rows = BTreeSet::new();
    let places = [
        Vault,
        Project(x),
        Person(x),
        Machine(x),
        Item(x),
        Row(x),
        PersonAtRow { row: x, person: y },
        Circle(x),
    ];
    for (tag, slot) in places.into_iter().enumerate() {
        let tag = [tag as u8];
        let ids = match slot {
            Vault => vec![],
            PersonAtRow { .. } => vec![x.to_stored(), y.to_stored()],
            _ => vec![x.to_stored()],
        };
        let mut bytes = tag.to_vec();
        let mut row_bytes = key.as_str().as_bytes().to_vec();
        row_bytes.push(0);
        row_bytes.extend(tag);
        for stored in &ids {
            bytes.push(stored.len() as u8);
            bytes.extend(stored);
            row_bytes.extend(stored);
        }
        assert_eq!(postcard::from_bytes::<SettingPlace>(&bytes), Ok(slot));
        assert_eq!(postcard::from_bytes::<PlaceKind>(&tag), Ok(slot.kind()));
        let row = core_setting::value_row_key(&key, &slot);
        assert_eq!(row.key, row_bytes);
        assert_eq!(core_setting::slot_of_row_key(&row).unwrap().place, slot);
        assert!(rows.insert(row));
        let key_bytes = key.as_str().as_bytes();
        let mut parts: Vec<&[u8]> = vec![b"setting.clear.v1", key_bytes, &tag];
        parts.extend(ids.iter().map(|i| i.as_slice()));
        let clear = OnceTarget::SettingClear {
            key: key.clone(),
            place: slot,
        };
        assert_eq!(
            clear.digest(),
            Id::of(core_checkin::PURPOSE_ONCE_TARGET, &parts)
        );
        assert!(digests.insert(clear.digest()));
        let value = core_setting::encode_value(&Value::Int(6));
        parts[0] = b"setting.set.v1";
        parts.push(&value);
        let set = OnceTarget::SettingSet {
            key: key.clone(),
            place: slot,
            value: value.clone(),
        };
        assert_eq!(
            set.digest(),
            Id::of(core_checkin::PURPOSE_ONCE_TARGET, &parts)
        );
        assert!(digests.insert(set.digest()));
    }

    let decl = KeyDecl::new(
        key.clone(),
        Value::Int(10),
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Circle]);
    let (mut m, mut a) = settings::probed([decl]);
    let maker = human(first_person());
    let made = make_room(first_person(), place(), 50, None);
    let (kind, bytes) = made.as_act();
    a.submit(&mut m, kind, bytes);
    let record = CircleRecord::of(a.vault.0, &made.roster, None);
    let valid = record.place();
    let other_vault = CircleRecord {
        vault: id("elsewhere"),
        ..record
    };
    let private = CircleRecord {
        personal: Some(y),
        ..record
    };
    let other_project = Place {
        project: core_rows::scope::Axis::One(x),
        ..place()
    };
    let mut refused = Vec::new();
    for (area, slot, ok) in [
        (place(), valid, true),
        (other_project, valid, false),
        (Place::whole_world(y), valid, false),
        (place(), Circle(x), false),
        (place(), other_vault.place(), false),
        (place(), private.place(), false),
    ] {
        let cx = setting_context(&m.folded, area, Some(maker.who));
        let proposal = check_circle(&cx, &m.tables.keys, &key, &slot);
        assert_eq!(proposal.is_ok(), ok);
        let act_at = core_setting::ActAt {
            place: &area,
            actor: maker.who,
            for_whom: maker.who,
            machine: x,
            row: None,
        };
        assert_eq!(cx.slot_fits(&act_at, &slot), ok);
        let value = Value::Int(6);
        let classified = cx.classify_change(
            &m.view(),
            &m.tables.keys,
            &core_setting::Actor::Person(maker.who),
            &core_setting::Kin::default(),
            &key,
            slot,
            Some(&value),
        );
        assert_eq!(classified.is_ok(), ok);
        let write = SlotWrite::set(key.clone(), slot, &value, vec![]);
        let bytes = SettingActPayload {
            writes: vec![write],
        }
        .encode_at(&cx);
        let edit = a.by_owner(&m, core_setting::ACT_SET, bytes);
        let outcome = m.take(&edit);
        if ok {
            assert_eq!(outcome, FoldOutcome::Counted);
        } else {
            assert_eq!(outcome, FoldOutcome::Refused);
            refused.push(edit.id());
        }
    }
    let archived = made
        .roster
        .set_status_by(
            &maker,
            core_scope::VaultStanding::Owner,
            core_scope::log::RoomStatus::Archived,
        )
        .unwrap()
        .unwrap();
    let (kind, bytes) = archived.as_act();
    a.submit(&mut m, kind, bytes);
    let cx = setting_context(&m.folded, place(), Some(maker.who));
    assert!(check_circle(&cx, &m.tables.keys, &key, &valid).is_err());
    let write = SlotWrite::clear(key.clone(), valid, vec![]);
    let bytes = SettingActPayload {
        writes: vec![write],
    }
    .encode_at(&cx);
    let edit = a.by_owner(&m, core_setting::ACT_BATCH, bytes);
    assert_eq!(m.take(&edit), FoldOutcome::Refused);
    refused.push(edit.id());
    let replay = refold(&m.read(), 0).unwrap();
    assert_eq!(*replay.next.setting, *m.folded.setting);
    m.apply(vec![replay], vec![]);
    for id in refused {
        let word = core_setting::words::PLACE_NOT_ADMITTED;
        assert_eq!(m.verdict(id), Verdict::CountsForNothing(word));
    }
}

fn approval(
    requester: PersonId,
    verb: Name,
    power: Name,
    reach: Reach,
    target_digest: Id,
    tag: &str,
) -> Vec<u8> {
    bytes(&core_checkin::OnceYes {
        ask: core_checkin::AskId(id(&format!("ask-{tag}"))),
        held_act: id(&format!("held-{tag}")),
        effect: id(&format!("eff-{tag}")),
        requester,
        verb,
        power,
        opening_key: None,
        reach,
        target_digest,
        program: false,
    })
}

#[test]
fn batch_pack_once_yes_binds_exact_once_id_and_spends_on_close_or_zero_landed() {
    use crate::opening::{
        OnceTarget, PackBatchOnceClose, PackBatchOnceWitness, canonical_batch_upgrade_pins,
        encode_pack_batch_once_close_payload, encode_pack_install_payload,
    };
    use core_pack::{
        ACT_BATCH_ONCE_CLOSE, ACT_INSTALL,
        verbs::{ACCEPT_NON_WIDENING_UPGRADES, ACCEPT_UPGRADE},
    };
    use core_pack_api::{ActPowerDecl, ContentHash, Pin};
    let mut core = core_pack::declaration_part();
    core.act_powers.push(ActPowerDecl::open(ACCEPT_UPGRADE));
    let (mut m, mut a) = rooted(&Arc::new(put_together(&core, &[]).unwrap()));
    let (bob, bob_key) = a.member(&mut m, b"bob-batch-once", PersonKind::Human);
    let (_, carol_key) = a.member(&mut m, b"carol-batch-once", PersonKind::Human);
    let pin = |name, hash| Pin {
        name: Name::new(name),
        version: Version::new(1, 2, 0),
        hash: ContentHash([hash; 32]),
    };
    let p1 = pin("beacon", 0x11);
    let p2 = pin("compass", 0x22);
    let pins = canonical_batch_upgrade_pins(&[p1.clone(), p2.clone()]);
    let digest = OnceTarget::PackAcceptNonWideningUpgrades { pins: pins.clone() }.digest();
    let power = core_decls::grant::act_power_name("pack.accept_upgrade").unwrap();
    let [one, two] = ["one", "two"].map(|tag| {
        let payload = approval(
            bob,
            ACCEPT_NON_WIDENING_UPGRADES,
            power.clone(),
            Reach::Vault,
            digest,
            tag,
        );
        a.submit(&mut m, core_checkin::ACT_ONCE_YES, payload).id().0
    });
    let install = |pin, once_id, close| {
        let witness = PackBatchOnceWitness {
            once_id,
            pins: pins.clone(),
            close,
        };
        encode_pack_install_payload(pin, Some(&witness))
    };
    let close = encode_pack_batch_once_close_payload(&PackBatchOnceClose {
        once_id: two,
        pins: pins.clone(),
    });
    let mut expected = [None, None];
    for (signer, kind, payload, spent) in [
        (
            bob_key,
            ACT_INSTALL,
            install(p1.clone(), one, true),
            Some(0),
        ),
        (bob_key, ACT_INSTALL, install(p2.clone(), one, false), None),
        (carol_key, ACT_BATCH_ONCE_CLOSE, close.clone(), None),
        (bob_key, ACT_BATCH_ONCE_CLOSE, close.clone(), Some(1)),
        (bob_key, ACT_INSTALL, install(p2.clone(), two, true), None),
        (bob_key, ACT_BATCH_ONCE_CLOSE, close, None),
    ] {
        let act = a.s.next(&m, &signer, a.vault, kind, payload);
        if let Some(index) = spent {
            assert_eq!(m.take(&act), FoldOutcome::Counted);
            expected[index] = Some(act.id().0);
        } else {
            m.refuses(&act, core_pack::words::NOT_PROVED);
        }
        let current = [one, two].map(|id| m.folded.once_yes.get(&id).unwrap().spent_by);
        assert_eq!(current, expected);
        let installed = |pin: &Pin| {
            m.folded
                .pins
                .get(&pin.name)
                .is_some_and(|s| s.contains(&pin.hash.0))
        };
        assert!(installed(&p1));
        assert!(!installed(&p2));
    }
    assert_same(&opened(&m), &m.folded);
}

#[test]
fn scope_owner_opened_requires_both_primary_and_secondary_places() {
    use core_grant::fold::Give;
    use core_pack_api::{ActPowerDecl, EffectDecl, PlaceFrom, Undo, VerbDecl};
    use core_project::{ProjectId, Revision, RevisionKind, Seats, SignedRevision, Slice};
    use core_rows::scope::Axis;
    use core_rows::store::Draft;
    use core_scope::acts::{ACT_ROOM_LINKED, head_payload};

    use core_scope::roster_rows::OwnerOpenTarget;

    #[derive(Serialize)]
    struct LinkPair {
        room: Id,
        project: Id,
    }

    let mut core_decl = core_pack::declaration_part();
    core_decl.effects.push(EffectDecl {
        name: Name::new("scope.roster"),
        guarded: false,
    });
    for verb in ["scope.start_thread", "scope.link_room_project"] {
        let vname = Name::new(verb);
        core_decl.verbs.push(VerbDecl {
            place: PlaceFrom::Input,
            power: powers::WORK,
            ..VerbDecl::write(
                vname.clone(),
                Name::new("scope.in"),
                Name::new("scope.out"),
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[Name::new("scope.roster")],
            )
        });
        core_decl.act_powers.push(ActPowerDecl::open(vname));
    }
    let tables = Arc::new(put_together(&core_decl, &[]).unwrap());
    let (mut m, mut a) = rooted(&tables);

    let (bob, bob_key) = a.member(&mut m, b"dual-place-bob", PersonKind::Human);
    let relationship = |label| Place {
        relationship: Axis::One(id(label)),
        ..place()
    };
    let room_place = relationship("dual-room-place");
    let thread_place = relationship("dual-thread-place");
    let project_id = ProjectId::of(&[b"dual-project"]);
    let project_place = Place {
        project: Axis::One(project_id.0),
        ..place()
    };

    let made_room = make_room(first_person(), room_place, 20, Some(id("dual-room-seed")));
    let (rk, rp) = made_room.as_act();

    a.submit(&mut m, rk, rp);
    let grant = |power, place| Give {
        reach: Reach::At(place),
        ..give_of(Holder::person(bob), power)
    };
    a.give(&mut m, &grant(powers::SCOPE_START_THREAD, room_place));
    for (when, seed, allowed) in [(30, "dual-t1", false), (31, "dual-t2", true)] {
        let thread = start_thread(&made_room.roster, thread_place, bob, when, id(seed));
        let once = allowed.then(|| {
            let target = OwnerOpenTarget::StartThread {
                room: made_room.roster.room(),
                place: thread_place,
            };
            let digest = crate::opening::OnceTarget::from_scope(&target).digest();
            let payload = approval(
                bob,
                Name::new("scope.start_thread"),
                powers::SCOPE_START_THREAD,
                Reach::At(thread_place),
                digest,
                "t2",
            );
            a.submit(&mut m, core_checkin::ACT_ONCE_YES, payload).id().0
        });
        let (kind, payload) = thread.as_act();
        let act = a.s.next(&m, &bob_key, a.vault, kind, payload);
        if let Some(id) = once {
            assert_eq!(m.take(&act), FoldOutcome::Counted);
            assert_eq!(
                m.folded.once_yes.get(&id).unwrap().spent_by,
                Some(act.id().0)
            );
        } else {
            assert_eq!(m.take(&act), FoldOutcome::Refused);
        }
        assert_eq!(
            m.folded.scope.threads.contains_key(&thread.roster.thread()),
            allowed
        );
    }
    let link = LinkPair {
        room: made_room.roster.room(),
        project: project_id.0,
    };
    a.give(&mut m, &grant(powers::SCOPE_LINK_ROOM_PROJECT, room_place));
    let link_room = |a: &mut StartA, m: &mut TestMachine| {
        let act =
            a.s.next(m, &bob_key, a.vault, ACT_ROOM_LINKED, head_payload(&link));
        m.take(&act)
    };
    assert_eq!(link_room(&mut a, &mut m), FoldOutcome::Refused);
    let rev = SignedRevision::unsigned(
        Revision {
            project: project_id,
            kind: RevisionKind::Birth,
            follows: None,
            seats: core_project::normalized(&Seats {
                lead: Some(first_person()),
                board: vec![first_person()],
                members: vec![first_person()],
                parents: vec![],
            }),
            goal: None,
            home_room: id("dual-project-home"),
            place: project_place,
            slice: Slice::whole(),
            at: Moment(25),
        },
        first_person(),
    );
    let put_rev = Batch::new().put(Draft::of(
        core_project::read::revision_key(project_id, rev.id()),
        core_project::KIND_REVISION,
        project_place,
        &rev,
    ));

    m.seed(put_rev);
    let handed = core_project::Handed::new(&m.folded.people, [first_person()], false);
    let refresh = core_project::moves::refresh(&m.view(), project_id, &handed).unwrap();

    m.seed(refresh);
    assert!(core_project::read_in_force(&m.view(), project_id).is_some());
    assert_eq!(link_room(&mut a, &mut m), FoldOutcome::Refused);
    a.give(
        &mut m,
        &grant(powers::SCOPE_LINK_ROOM_PROJECT, project_place),
    );
    assert_eq!(link_room(&mut a, &mut m), FoldOutcome::Counted);
    assert_eq!(
        core_scope::room::linked_project(&m.view(), made_room.roster.room()),
        Some(project_id.0)
    );
}

fn orders(n: usize) -> Vec<Vec<usize>> {
    let mut orders: Vec<Vec<usize>> = vec![vec![]];
    for _ in 0..n {
        orders = orders
            .into_iter()
            .flat_map(|o| {
                (0..n)
                    .filter(|i| !o.contains(i))
                    .map(|i| o.iter().copied().chain([i]).collect::<Vec<_>>())
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    orders
}

/// One act arrives; every act it let out of waiting is folded too.
fn arrive(m: &mut TestMachine, act: &SignedAct) {
    m.take(act);
    for _ in 0..8 {
        if m.view().markers(&log::WORK_RETRY_HELD).is_empty() {
            break;
        }
        m.tick();
    }
}

/// Concurrent acts with no shared signer can sort either way. New keys sample
/// fresh IDs until both orderings have run through all their assertions.
pub(super) fn in_both_orders_of(mut case: impl FnMut() -> (ActId, ActId)) {
    let (mut first, mut second) = (false, false);
    for _ in 0..64 {
        let (a, b) = case();
        (first, second) = (first || a < b, second || b < a);
        if first && second {
            return;
        }
    }
    panic!("64 runs with new keys met only one order of the two acts");
}
