use super::project::{Handed, ProjectId, Revision, SignedRevision, Slice, moves::*};
use core_base::fingerprint::{Id, Purpose};
use core_grant::{GrantPart, RoleTable};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Stamp};
use core_secret::{KeyHandle, Keystore};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::BTreeMap;

const P: Purpose = Purpose::new("test.project");
pub(super) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
pub(super) fn person(s: &str) -> PersonId {
    PersonId::of(&[s.as_bytes()])
}
pub(super) fn people_of(names: &[&str]) -> Vec<PersonId> {
    let mut v: Vec<PersonId> = names.iter().map(|n| person(n)).collect();
    v.sort();
    v
}
pub(super) fn world() -> Id {
    id("world")
}
pub(super) fn vault_place() -> Place {
    Place::whole_world(world())
}

pub(super) struct Machine {
    store: Store,
    pub(super) handle: WriteHandle,
    name: &'static str,
}

impl Machine {
    pub(super) fn new(name: &'static str) -> Machine {
        let (store, handle) = Store::open_in_memory();
        Machine { store, handle, name }
    }
    pub(super) fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    pub(super) fn stamp(&self) -> Stamp {
        Stamp { who: id("gate"), when: Moment(1), basis: id("receipt"), machine: id(self.name) }
    }
    pub(super) fn apply(&mut self, batch: Batch) {
        self.apply_stamped(batch, &self.stamp());
    }
    fn apply_stamped(&mut self, batch: Batch, stamp: &Stamp) {
        self.handle.apply(Change::from_batch(batch, stamp)).expect("the batch applies");
    }
}

/// One commit on the first machine, and the same rows, stamp and all, on the others: what the
/// others would hold after Replica carried them.
pub(super) fn apply_all(machines: &mut [&mut Machine], batch: Batch) {
    let (first, rest) = machines.split_first_mut().unwrap();
    let stamp = first.stamp();
    for m in rest {
        m.apply_stamped(batch.clone(), &stamp);
    }
    first.apply_stamped(batch, &stamp);
}

/// Ann is the sole Owner. Lou is an agent. Everyone has a bound key.
pub(super) struct Vault {
    pub(super) keys: Keystore,
    pub(super) handles: BTreeMap<PersonId, KeyHandle>,
    pub(super) people: PeoplePart,
    grant: GrantPart,
    roles: RoleTable,
}

impl Vault {
    pub(super) fn new() -> Vault {
        let mut keys = Keystore::in_memory();
        let mut handles = BTreeMap::new();
        let mut people = PeoplePart::default();
        for name in ["ann", "bob", "cat", "mia", "nia", "dan", "eve", "lou"] {
            let p = person(name);
            let kind = if name == "lou" { PersonKind::Agent } else { PersonKind::Human };
            people.admit(p, kind);
            let h = keys.generate();
            people.bind_key(p, keys.public(&h).expect("the key was just made"));
            handles.insert(p, h);
        }
        let (grant, _) = core_grant::rows::first_commit(
            person("ann"), Vec::new(), [0; 32], &vault_place(), id("first"), &people,
        ).unwrap();
        let roles = RoleTable::read(&core_grant::default_role_table()).unwrap();
        Vault { keys, handles, people, grant, roles }
    }
    pub(super) fn handed(&self) -> Handed<'_> {
        Handed::from_grant(&self.people, &self.grant, true)
    }
    pub(super) fn sign(&self, body: Revision, who: &str) -> SignedRevision {
        let p = person(who);
        SignedRevision::sign(body, p, &self.keys, &self.handles[&p]).expect("the keystore holds the key")
    }
    pub(super) fn start_values(&self) -> StartValues<'_> {
        StartValues { grant: &self.grant, role_table: Ok(&self.roles), now: Moment(4) }
    }
}

/// A rooted vault: the first commit, then the rooting's seal of the root project by ann.
pub(super) fn rooted(v: &Vault, machines: &mut [&mut Machine]) -> ProjectId {
    let (root, batch) = first_commit(
        &machines[0].view(), person("ann"), PersonKind::Human, vault_place(), Moment(1),
    ).unwrap();
    apply_all(machines, batch);
    let body = draft_seal(&machines[0].view(), root, Moment(2), &v.handed()).expect("a seal's draft");
    let batch = seal(&machines[0].view(), &v.sign(body, "ann"), &v.handed()).unwrap();
    apply_all(machines, batch);
    root
}

pub(super) fn single() -> (Vault, Machine, ProjectId) {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    (v, m, root)
}

pub(super) fn plan(
    name: &str,
    parents: &[ProjectId],
    lead: Option<&str>,
    board: &[&str],
    members: &[&str],
) -> NewCard {
    NewCard {
        name: name.to_string(),
        goal: None,
        lead: lead.map(person),
        board: people_of(board),
        members: people_of(members),
        parents: parents.to_vec(),
        world: world(),
        slice: Slice::whole(),
    }
}

pub(super) fn start(v: &Vault, machines: &mut [&mut Machine], card_plan: NewCard) -> ProjectId {
    let ann = person("ann");
    let (card_id, batch) = propose(
        &machines[0].view(), card_plan, ann, ann, false, &v.people, Moment(3),
    ).unwrap();
    apply_all(machines, batch);
    let view = machines[0].view();
    let birth = v.sign(birth_of(&card(&view, card_id).expect("the card")), "ann");
    let done = confirm(&view, card_id, &birth, &v.start_values(), &v.handed()).expect("ann confirms");
    apply_all(machines, done.batch);
    done.project
}
