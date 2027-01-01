use super::*;

mod candidates;
mod hops;
mod own;
mod packs;
mod readers;
mod revocation;
mod rosters;

use crate::folded::Folded;
use crate::verbs::{VerbBody, VerbRow, VerbTable};
use core_checkin::classes;
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind};
use core_grant::fold::{FirstGrants, Give, TakeBack, act_kinds, payload};
use core_grant::{GrantId, GrantKind, GrantPart, default_role_table, fold_act};
use core_machine::{MachineClass, MachinePart, MachineRecord, MachineStanding, Residence};
use core_pack::{Tables, put_together};
use core_pack_api::{ActInput, Declaration, Undo, Version};
use core_people::PeoplePart;
use core_project::Seats;
use core_rows::memory::{NewRecord, Source, WriteContext, Writer, WriterClass};
use core_rows::replica::CopyState;
use core_rows::store::{Batch, Change, Draft, KindDecl, Shape, Stamp};
use core_scope::audience::Shown;
use core_scope::reader::Sources;
use core_secret::{KeyHandle, Keystore};
use core_store::Store;
use core_vault::{ActBody, ActId, SignedAct};
use std::sync::Arc;

const P: Purpose = Purpose::new("test.gate.judge");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn n(s: &'static str) -> Name {
    Name::new(s)
}
fn world(s: &str) -> Place {
    Place::whole_world(id(s))
}
fn at() -> Times {
    Times {
        recording: Moment(100),
        authority: Moment(100),
    }
}

fn notes() -> Declaration {
    let mut d = Declaration::new(n("notes"), Version::new(1, 0, 0));
    d.body = core_pack_api::BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(n("notes.note"), n("notes.note"), Shape::Table),
        KindDecl::new(
            n("notes.memo"),
            core_rows::memory::TABLE_RECORD,
            Shape::Record,
        ),
    ];
    let list = VerbDecl::read(n("notes.list"), n("notes.query"), n("notes.items"));
    let mut show = VerbDecl::read(n("notes.show"), n("notes.query"), n("notes.items"));
    show.shows_to = ShownTo::Input {
        people: true,
        contacts: true,
    };
    d.effects = vec![
        core_pack_api::EffectDecl {
            name: n("notes.keep"),
            guarded: false,
        },
        core_pack_api::EffectDecl {
            name: n("notes.deliver"),
            guarded: false,
        },
        core_pack_api::EffectDecl {
            name: n("notes.words_out"),
            guarded: true,
        },
    ];
    let write = VerbDecl::write(
        n("notes.write"),
        n("notes.text"),
        n("notes.done"),
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: n("notes.write"),
        },
        &[n("notes.keep")],
    );
    // Card T12: that a verb leaves the vault is worked out from the port operations it declares.
    let carry = core_pack_api::PortOperation::new(
        n("notes.wire.carry"),
        core_pack_api::Reach::EffectOutside,
        n("notes.text"),
        n("notes.done"),
    );
    d.ports_offered = vec![
        core_pack_api::PortDecl::new(n("notes.wire"), n("notes.text"), n("notes.done")).with(carry),
    ];
    let send = VerbDecl::write(
        n("notes.send"),
        n("notes.text"),
        n("notes.done"),
        classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[n("notes.deliver")],
    )
    .calling(n("notes.wire"), n("notes.wire.carry"));
    let within = Undo::ByVerbWithin {
        verb: n("notes.write"),
        window: core_setting::KEY_UNDO_SEND_WINDOW_MS,
    };
    let post = VerbDecl::write(
        n("notes.post"),
        n("notes.text"),
        n("notes.done"),
        classes::OUTBOUND_SEND,
        within,
        &[n("notes.deliver")],
    );
    // Reversible work by its class, under an effect the pack itself declares guarded.
    let look_up = VerbDecl::write(
        n("notes.look_up"),
        n("notes.text"),
        n("notes.done"),
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[n("notes.words_out")],
    );
    d.verbs = vec![list, show, write, send, post, look_up];
    d
}
fn mail() -> Declaration {
    let mut d = Declaration::new(n("mail"), Version::new(1, 0, 0));
    d.kinds = vec![KindDecl::new(
        n("mail.message"),
        n("mail.message"),
        Shape::Table,
    )];
    d
}
fn core_declaration() -> Declaration {
    let mut d = core_pack::declaration_part();
    d.kinds.extend(core_memory::kinds());
    d.kinds.extend(core_setting::kinds());
    d.kinds.extend(core_checkin::kinds());
    d.keys.push(
        KeyDecl::new(
            KEY_ROLE_TABLE,
            default_role_table(),
            Value::Map(BTreeMap::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
    );
    d.keys.extend(core_checkin::setting_keys());
    d.keys.push(core_line::cap_key());
    d.keys.push(core_setting::undo_send_window_key());
    d
}

fn delegation_core() -> Declaration {
    let mut core = core_declaration();
    core.kinds.extend(core_project::kinds());
    core.kinds.extend(core_grant::kinds());
    core.keys
        .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
            if decl.name == core_decls::grant::keys::MAX_HOPS {
                decl.at(&[PlaceKind::Vault, PlaceKind::Project])
            } else {
                decl
            }
        }));
    core
}

fn room_declaration() -> Declaration {
    let mut core = core_declaration();
    core.kinds.extend(core_grant::kinds());
    core.keys.extend(core_grant::access::setting_keys());
    core.kinds.extend(core_project::kinds());
    core.kinds.extend(
        core_scope::kinds()
            .into_iter()
            .map(|k| KindDecl::new(k.kind, k.table, Shape::Table)),
    );
    core.keys.push(
        KeyDecl::new(
            core_scope::KEY_DISCLOSURE_PROFILE,
            Value::Text("meet_all_readers".into()),
            Value::Text("meet_all_readers".into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    );
    core
}

struct People {
    ks: Keystore,
    keys: BTreeMap<&'static str, (PersonId, KeyHandle)>,
    people: PeoplePart,
    grants: GrantPart,
    history: BTreeSet<ActId>,
    seq: u64,
    owner: &'static str,
}

impl People {
    /// The first human is the vault's Owner.
    fn new(humans: &[&'static str], agents: &[&'static str]) -> People {
        Self::with_defaults(humans, agents, vec![])
    }

    fn with_defaults(
        humans: &[&'static str],
        agents: &[&'static str],
        defaults: Vec<core_grant::fold::DefaultLine>,
    ) -> People {
        let mut v = People {
            ks: Keystore::in_memory(),
            keys: BTreeMap::new(),
            people: PeoplePart::default(),
            grants: GrantPart::default(),
            history: BTreeSet::new(),
            seq: 0,
            owner: humans[0],
        };
        for (name, kind) in humans
            .iter()
            .map(|h| (*h, PersonKind::Human))
            .chain(agents.iter().map(|a| (*a, PersonKind::Agent)))
        {
            let p = PersonId::of(&[name.as_bytes()]);
            let h = v.ks.generate();
            v.people.admit(p, kind);
            v.people
                .bind_key(p, v.ks.public(&h).expect("the key was just made"));
            v.keys.insert(name, (p, h));
        }
        let first = v.person(humans[0]);
        v.fold(
            humans[0],
            act_kinds::FIRST_GRANTS,
            payload(&FirstGrants {
                first_person: first,
                defaults,
                build_table: [7; 32],
            }),
        )
        .expect("the first Grants fold");
        v
    }

    fn person(&self, name: &str) -> PersonId {
        self.keys[name].0
    }

    fn holder(&self, name: &str) -> Holder {
        Holder::person(self.person(name))
    }

    fn fold(&mut self, by: &str, kind: Name, payload: Vec<u8>) -> Result<ActId, Refusal> {
        self.seq += 1;
        let h = self.keys[by].1;
        let body = ActBody {
            vault: None,
            kind,
            payload,
            signer: self.ks.public(&h).expect("a test key"),
            seq: self.seq,
            parents: vec![],
            at: Moment(50),
            actor: None,
        };
        let act = SignedAct::sign(body, &self.ks, &h).expect("a test key signs");
        fold_act(
            &mut self.grants,
            &act,
            &self.people,
            &default_role_table(),
            &ParentChain::default(),
            &self.history,
        )?;
        self.history.insert(act.id());
        Ok(act.id())
    }

    fn give(&mut self, to: Holder, powers: &[Name], reach: Reach) -> GrantId {
        self.issue(self.owner, to, powers, reach, GrantKind::Ordinary, None)
    }

    fn make_owner(&mut self, person: PersonId) {
        self.issue(
            self.owner,
            Holder::person(person),
            &[],
            Reach::Vault,
            GrantKind::Ordinary,
            Some(core_decls::grant::roles::OWNER),
        );
    }

    fn delegate(&mut self, by: &str, to: Holder, powers: &[Name], reach: Reach) -> GrantId {
        self.issue(
            by,
            to,
            powers,
            reach,
            GrantKind::Delegate {
                ends: Moment(10_000),
            },
            None,
        )
    }

    fn issue(
        &mut self,
        by: &str,
        holder: Holder,
        powers: &[Name],
        reach: Reach,
        kind: GrantKind,
        role: Option<Name>,
    ) -> GrantId {
        let give = Give::new(holder, role, powers.iter().cloned().collect(), reach, kind);
        let act = self.fold(by, act_kinds::GIVE, payload(&give)).unwrap();
        GrantId::of(&[&act.0.to_stored()])
    }

    fn narrow(&mut self, grant: GrantId, place: Place, power: Name) {
        let narrow = core_grant::fold::Narrow {
            grant,
            at: Reach::At(place),
            removes: [power].into(),
            lower_maxima: BTreeMap::new(),
        };
        self.fold(self.owner, act_kinds::NARROW, payload(&narrow))
            .unwrap();
    }

    fn take_back(&mut self, by: &str, grant: GrantId) {
        self.fold(by, act_kinds::TAKE_BACK, payload(&TakeBack { grant }))
            .expect("the giver takes back");
    }

    fn presented(&self, name: &str, challenge: &Challenge) -> Presented {
        let h = self.keys[name].1;
        Presented::Key {
            key: self.ks.public(&h).expect("a test key"),
            signature: self
                .ks
                .sign(
                    &h,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    &challenge.message(),
                )
                .expect("a test key signs"),
        }
    }
}

fn verb_table(tables: &Tables) -> Arc<VerbTable> {
    let rows = tables
        .verbs
        .iter()
        .map(|d| {
            (
                d.name.clone(),
                VerbRow {
                    entry: d.what.clone(),
                    owner: d.owner.clone(),
                    body: VerbBody::NotHere,
                },
            )
        })
        .collect();
    Arc::new(VerbTable::from_rows(rows))
}

fn send_descriptor() -> core_grant::ActPowerDescriptor {
    let verb = n("notes.send");
    let branch = core_decls::grant::act_power_name(verb.as_str()).unwrap();
    core_grant::ActPowerDescriptor::new(
        n("notes"),
        Some([9; 32]),
        verb.clone(),
        verb,
        branch,
        None,
        BTreeSet::new(),
        true,
        Some(core_decls::setting::Loss::SecretLeaving),
    )
    .unwrap()
}

fn sign_in(person: PersonId) -> ProvedActor {
    ProvedActor::Person(Proved {
        person,
        kind: core_people::ProofKind::SignIn,
        strength: core_people::Strength::HostWord,
        owner_grade: false,
    })
}

fn test_read(
    snapshot: core_store::Snapshot,
    mut folded: Folded,
    tables: &Arc<Tables>,
    verbs: &Arc<VerbTable>,
) -> ReadState {
    folded.store_seq = snapshot.seq();
    ReadState {
        snapshot,
        folded: Arc::new(folded),
        tables: tables.clone(),
        verbs: verbs.clone(),
        copy: CopyState {
            storage: id("copy"),
            joined: true,
        },
        machine: id("this machine"),
        times: at(),
    }
}

// Rows and the folded policy can advance independently during a precommit check.
struct TestStore {
    store: Store,
    write: core_store::WriteHandle,
    tables: Arc<Tables>,
    verbs: Arc<VerbTable>,
    owner: PersonId,
}

impl TestStore {
    fn open(owner: PersonId, core: &Declaration, packs: &[Declaration]) -> Self {
        let tables = Arc::new(put_together(core, packs).unwrap());
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).unwrap();
        Self {
            store,
            write,
            verbs: verb_table(&tables),
            tables,
            owner,
        }
    }

    fn new(p: &People, core: &Declaration, packs: &[Declaration]) -> Self {
        let mut db = Self::open(p.person(p.owner), core, packs);
        db.apply_at(core_setting::first_commit(&db.tables.keys), "settings", 5);
        db
    }

    fn apply_at(&mut self, batch: Batch, tag: &str, when: u64) {
        let stamp = Stamp {
            who: self.owner.0,
            when: Moment(when),
            basis: id(tag),
            machine: id("this machine"),
        };
        self.write.apply(Change::from_batch(batch, &stamp)).unwrap();
    }

    fn apply(&mut self, batch: Batch, tag: &str) {
        self.apply_at(batch, tag, 10);
    }

    fn set(&mut self, key: Name, place: core_setting::SettingPlace, value: Value) {
        let change = core_setting::set(
            &self.store.snapshot(),
            &self.tables.keys,
            &key,
            place,
            value,
        )
        .unwrap();
        self.apply(change, key.as_str());
    }

    fn hops(&mut self, place: core_setting::SettingPlace, hops: i64) {
        self.set(core_decls::grant::keys::MAX_HOPS, place, Value::Int(hops));
    }

    fn owner_project(
        &mut self,
        p: &People,
        project: ProjectId,
        place: Place,
        parents: &[ProjectId],
        when: u64,
    ) {
        self.project(
            p,
            project,
            place,
            led_by(self.owner, &[self.owner], parents),
            when,
        );
    }

    fn root(&mut self, place: Place) -> ProjectId {
        let (root, batch) = core_project::moves::first_commit(
            &self.store.snapshot(),
            self.owner,
            PersonKind::Human,
            place,
            Moment(10),
        )
        .unwrap();
        self.apply(batch, "root project");
        root
    }

    fn project(
        &mut self,
        p: &People,
        project: ProjectId,
        place: Place,
        seats: core_project::Seats,
        when: u64,
    ) {
        use core_project::{Revision, RevisionKind, Slice};
        self.receive(
            p,
            Revision {
                project,
                kind: RevisionKind::Birth,
                follows: None,
                seats,
                goal: None,
                home_room: id(&format!("home-{}", project.0)),
                place,
                slice: Slice::whole(),
                at: Moment(when),
            },
        );
    }

    fn change_seats(&mut self, p: &People, project: ProjectId, seats: Seats, when: u64) {
        let mut change =
            core_project::moves::draft_change(&self.store.snapshot(), project, Moment(when))
                .unwrap();
        change.seats = core_project::normalized(&seats);
        self.receive(p, change);
    }

    fn receive(&mut self, p: &People, revision: core_project::Revision) {
        use core_project::{Handed, SignedRevision};
        let when = revision.at.0;
        let rev = SignedRevision::unsigned(revision, self.owner);
        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let batch = core_project::moves::receive(&self.store.snapshot(), &rev, &handed).unwrap();
        self.apply_at(batch, "project", when);
    }

    fn memo(
        &self,
        place: Place,
        label: &str,
        when: u64,
        written_from: Vec<RowKey>,
    ) -> (RowKey, Batch) {
        let kind = self.tables.kinds.get(&n("notes.memo")).unwrap();
        let cx = WriteContext {
            writer: Writer {
                id: self.owner.0,
                class: WriterClass::Human,
            },
            at: Moment(when),
        };
        let record = NewRecord {
            place,
            text: "a memo".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from,
            origin: label.as_bytes().to_vec(),
            occurred: None,
        };
        let (rid, batch) =
            core_memory::put_record(&self.store.snapshot(), kind, &cx, record).unwrap();
        (RowKey::by_id(core_rows::memory::TABLE_RECORD, rid.0), batch)
    }

    fn install(&mut self, decl: &Declaration, place: Place, grant: Option<GrantId>) {
        let (_, batch) = core_pack::install(&self.store.snapshot(), decl, place).unwrap();
        let batch = match grant {
            Some(g) => core_pack::grant_came_with(batch, &decl.name, decl.content_hash(), g.0),
            None => batch,
        };
        self.apply(batch, decl.name.as_str());
    }

    fn room(&mut self, room: &RoomRoster) {
        let key = RowKey::by_id(core_scope::TABLE_ROOM, room.room());
        let row = Draft::new(
            key,
            core_scope::KIND_ROOM_ROSTER,
            *room.place(),
            room.to_bytes(),
        );
        self.apply(Batch::new().put(row), "room");
    }

    fn thread(&mut self, thread: &PrivateThread) {
        let key = RowKey::by_id(core_scope::TABLE_THREAD, thread.thread());
        let row = Draft::new(
            key,
            core_scope::KIND_THREAD_AUDIENCE,
            *thread.place(),
            thread.to_bytes(),
        );
        self.apply(Batch::new().put(row), "thread");
    }

    fn profile(&mut self, profile: core_scope::disclosure::DisclosureProfile) {
        self.set(
            core_scope::KEY_DISCLOSURE_PROFILE,
            core_setting::SettingPlace::Vault,
            Value::Text(profile.as_str().into()),
        );
    }

    fn last_use(&mut self, grant: GrantId, place: Place, when: u64) {
        let row = core_grant::access::last_use_row(grant, Moment(when), &place);
        self.apply_at(Batch::new().put(row), "last use", when);
    }

    fn pause_after(&mut self, ms: i64) {
        self.set(
            core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
            core_setting::SettingPlace::Vault,
            Value::Int(ms),
        );
    }

    /// Unlike `read`, applies the stored grant policy to the folded role table.
    fn read_at(&self, p: &People, when: u64) -> ReadState {
        let mut read = self.read(p);
        Arc::make_mut(&mut read.folded).refresh_role_table(&read.snapshot, &read.tables.keys);
        read.times = Times {
            authority: Moment(when),
            recording: Moment(when),
        };
        read
    }

    fn snapshot(&self, folded: Folded) -> ReadState {
        test_read(self.store.snapshot(), folded, &self.tables, &self.verbs)
    }

    fn read_as(&self, people: &PeoplePart, grants: &GrantPart) -> ReadState {
        let mut folded = Folded::empty();
        folded.people = people.clone().into();
        folded.grant = grants.clone().into();
        folded.setting = core_setting::SettingPart::from_rows(&self.store.snapshot()).into();
        self.snapshot(folded)
    }

    fn read(&self, p: &People) -> ReadState {
        self.read_as(&p.people, &p.grants)
    }
}

fn grant_part(
    tables: &Tables,
    grants: impl IntoIterator<Item = (core_grant::Grant, core_grant::GrantState)>,
) -> GrantPart {
    use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
    let (store, mut write) = Store::open_in_memory();
    write.set_kinds(&tables.kinds).unwrap();
    let mut batch = Batch::new();
    for (grant, state) in grants {
        batch = batch.put(Draft::of(
            RowKey::by_id(TABLE_GRANT, grant.id.0),
            KIND_GRANT,
            core_vault::log::log_place(),
            &GrantRow::vault(grant, state),
        ));
    }
    let stamp = Stamp {
        who: id("ann"),
        when: Moment(10),
        basis: id("grants"),
        machine: id("this machine"),
    };
    write.apply(Change::from_batch(batch, &stamp)).unwrap();
    part_from_rows(&store.snapshot()).0
}

fn project_place(area: Place, project: ProjectId) -> Place {
    Place {
        project: Axis::One(project.0),
        ..area
    }
}

fn led_by(lead: PersonId, members: &[PersonId], parents: &[ProjectId]) -> Seats {
    core_project::normalized(&Seats {
        lead: Some(lead),
        board: vec![lead],
        ..seats(members, parents)
    })
}

fn seats(members: &[PersonId], parents: &[ProjectId]) -> core_project::Seats {
    core_project::Seats {
        lead: None,
        board: Vec::new(),
        members: members.to_vec(),
        parents: parents.to_vec(),
    }
}

fn human(person: PersonId) -> core_scope::Actor {
    core_scope::Actor {
        who: person.0,
        kind: core_scope::ActorKind::Human,
    }
}

fn room(id: Id, place: Place, maker: PersonId, members: &[PersonId]) -> RoomRoster {
    let maker = human(maker);
    let roles = core_scope::roles::RoomRoles::shipped();
    let mut room = RoomRoster::make(id, place, roles, &maker, Moment(10))
        .unwrap()
        .roster;
    for (i, member) in members.iter().enumerate() {
        room = room
            .add(
                &maker,
                member.0,
                core_scope::log::History::Full,
                None,
                Moment(11 + i as u64),
            )
            .unwrap()
            .roster;
    }
    room
}

fn shown(row: &str, place: Place, level: u8) -> Shown {
    Shown {
        row: id(row),
        place,
        written: Moment(10),
        level,
    }
}

fn private_at(read: &ReadState, holder: Holder, place: Place) -> bool {
    reader_at(read, &holder, &place).unwrap().admits_at_in(
        Some(&read.snapshot),
        &place,
        Moment(10),
        level::PRIVATE,
    )
}

fn assert_sight(read: &ReadState, holder: Holder, place: Place, allowed: bool) {
    use core_scope::ScopeValueRules;
    assert_eq!(
        private_at(read, holder, place),
        allowed,
        "reader {holder:?} at {place:?}"
    );
    let scope = scope_now(read, &holder, &place).unwrap();
    assert_eq!(
        scope.admits(&place, Moment(10), level::PRIVATE),
        allowed,
        "scope {holder:?} at {place:?}"
    );
}

struct Vault {
    db: TestStore,
    memo_a: RowKey,
    memo_b: RowKey,
    note: RowKey,
    message: RowKey,
}

impl Vault {
    fn read(&self, p: &People) -> ReadState {
        self.db.read_at(p, 100)
    }

    fn with_machines(&self, p: &People, machines: MachinePart) -> ReadState {
        let mut read = self.read(p);
        Arc::make_mut(&mut read.folded).machine = machines.into();
        read
    }

    fn activate_notes(&mut self) {
        let batch =
            core_pack::lift_hold(&self.db.store.snapshot(), &n("notes"), world("a")).unwrap();
        self.db.apply(batch, "lift notes");
    }
}

fn vault() -> Vault {
    vault_with(&core_declaration(), notes(), None, Batch::new())
}

fn vault_with(
    core: &Declaration,
    pack: Declaration,
    installed: Option<GrantId>,
    extra: Batch,
) -> Vault {
    let mut db = TestStore::open(PersonId(id("ann")), core, &[pack.clone(), mail()]);
    db.apply(
        core_setting::first_commit(&db.tables.keys).and(extra),
        "first commit",
    );
    db.install(&pack, world("a"), installed);
    db.install(&mail(), world("a"), None);
    let (memo_a, a) = db.memo(world("a"), "memo a", 10, Vec::new());
    db.apply(a, "memo a");
    let (memo_b, b) = db.memo(world("b"), "memo b", 10, Vec::new());
    db.apply(b, "memo b");
    let note = RowKey::new(n("notes.note"), b"n1".to_vec());
    let message = RowKey::new(n("mail.message"), b"m1".to_vec());
    let notes = Draft::of(
        note.clone(),
        n("notes.note"),
        world("a"),
        &"a note".to_string(),
    );
    let mail = Draft::of(
        message.clone(),
        n("mail.message"),
        world("a"),
        &"a message".to_string(),
    );
    db.apply(Batch::new().put(notes).put(mail), "sample rows");
    Vault {
        db,
        memo_a,
        memo_b,
        note,
        message,
    }
}

fn show_to(read: &ReadState, place: Place, audience: &[Id]) -> Audience {
    let mut verb = VerbDecl::read(n("notes.show"), n("notes.query"), n("notes.items"));
    verb.shows_to = ShownTo::Input {
        people: true,
        contacts: true,
    };
    let input = InputRead {
        audience: audience.iter().copied().map(Named::Person).collect(),
        ..input_at(place)
    };
    let chain = parent_chain_of(read, &place).unwrap();
    audience_and_route(
        read,
        &verb,
        &input,
        &role_table_in_force(read, &chain).unwrap(),
        None,
        &[],
    )
    .unwrap()
}

fn input_at(place: Place) -> InputRead {
    InputRead {
        place,
        audience: Vec::new(),
        money: None,
        args: Vec::new(),
        recipients: Vec::new(),
    }
}

fn challenge() -> Challenge {
    Challenge {
        vault: None,
        machine: id("this machine"),
        nonce: [3; 32],
        at: Moment(100),
    }
}

fn request(p: &People, caller: &str, verb: &'static str, frame: ActInput) -> CallReq {
    CallReq {
        call: CallId::of(&[verb.as_bytes(), caller.as_bytes()]),
        verb: n(verb),
        input: frame.encode(),
        presented: p.presented(caller, &challenge()),
        for_whom: None,
        place: world("a"),
    }
}

fn nested(chain: Vec<Holder>, carried: Option<crate::types::CarriedBy>) -> Origin {
    Origin::Nested {
        outer: CallId(id("outer")),
        chain,
        fills: None,
        in_fill: 0,
        audience: Vec::new(),
        bound: Vec::new(),
        read: Vec::new(),
        carried,
        ordinal: 0,
    }
}

fn call_from(read: &ReadState, req: &CallReq, origin: &Origin) -> Result<Judged, Refusal> {
    judge_call_with_contributors(read, req, origin, &challenge(), None, None, &[], &[])
        .map(|(judged, _)| judged)
}

fn judged(read: &ReadState, req: &CallReq) -> Result<Judged, Refusal> {
    call_from(read, req, &Origin::Host)
}

fn wait_case(read: &ReadState, p: &People, caller: &str, name: &'static str) -> (Power, WaitFacts) {
    let req = request(p, caller, name, ActInput::default());
    let j = judged(read, &req).unwrap();
    let facts = wait_facts(read, j.call, &j.verb, &req.input, &j.actor, &j.power);
    (j.power, facts)
}

fn word_of<T: std::fmt::Debug>(r: Result<T, Refusal>) -> Name {
    r.expect_err("the call is refused").word
}

// M3 counts chain, role and pause reads across the entire verb list.
#[test]
fn verb_list_reads_its_powers_once_for_the_list() {
    use core_decls::grant::roles;
    let v = vault();
    let mut p = People::new(&["ann", "bob", "cy", "dee", "eve"], &["scribe"]);
    let (ann, bob, cy, dee, scribe) = (
        p.holder("ann"),
        p.holder("bob"),
        p.holder("cy"),
        p.holder("dee"),
        p.holder("scribe"),
    );
    for (to, role, reach) in [
        (bob, roles::ADMIN, Reach::Vault),
        (cy, roles::MEMBER, Reach::At(world("a"))),
        (dee, roles::DEPUTY, Reach::At(world("b"))),
    ] {
        p.issue("ann", to, &[], reach, GrantKind::Ordinary, Some(role));
    }
    p.give(
        scribe,
        &[powers::READ, n("notes.list"), n("notes.write")],
        Reach::At(world("a")),
    );
    p.give(
        pack_holder(&n("notes")),
        &[n("notes.write")],
        Reach::At(world("a")),
    );
    let read = v.read(&p);
    let j = judged(
        &read,
        &request(&p, "ann", "notes.list", ActInput::default()),
    )
    .expect("the Owner is judged");
    let ProvedActor::Person(proved) = j.actor.clone() else {
        panic!("the Owner is proved as a person")
    };
    let person = |name: &str, owner_grade: bool| {
        ProvedActor::Person(Proved {
            person: p.person(name),
            owner_grade,
            ..proved
        })
    };
    let actors: Vec<(&str, ProvedActor)> = vec![
        ("the Owner", person("ann", true)),
        ("the Owner, not at owner grade", person("ann", false)),
        ("an admin at the vault", person("bob", false)),
        ("a member at world a", person("cy", false)),
        ("a deputy at world b", person("dee", false)),
        ("a person with no Grant", person("eve", false)),
        ("an agent with named powers", person("scribe", false)),
        ("a pack under its own Grant", ProvedActor::Pack(n("notes"))),
        (
            "a call carried from the Owner through the agent",
            ProvedActor::Carried {
                outer: j.call,
                first: ann,
                chain: vec![ann, scribe],
                owner_grade: true,
                sign_in_alone: false,
            },
        ),
    ];
    let places = [
        ("world a", world("a"), true),
        ("world b", world("b"), true),
        (
            "a project not in the vault",
            Place {
                project: Axis::One(id("no such project")),
                ..world("a")
            },
            false,
        ),
    ];
    let verbs: Vec<&VerbDecl> = read.tables.verbs.iter().map(|e| &e.what.decl).collect();
    assert!(
        verbs.len() > 3,
        "the bench declares many verbs: {}",
        verbs.len()
    );
    let (mut yes, mut no) = (0, 0);
    for (who, actor) in &actors {
        for (where_, place, chained) in &places {
            reads::take();
            let judge = powers_at(&read, actor, place);
            let listed: Vec<bool> = verbs.iter().map(|d| judge.gives(d)).collect();
            let once = reads::take();
            let one_by_one: Vec<bool> = verbs
                .iter()
                .map(|d| judge_power(&read, d, actor, None, place).is_ok())
                .collect();
            let each = reads::take();
            for ((d, l), o) in verbs.iter().zip(&listed).zip(&one_by_one) {
                assert_eq!(
                    l, o,
                    "{}: {who} at {where_}: the list says {l}, the one-by-one judgement {o}",
                    d.name
                );
            }
            yes += listed.iter().filter(|g| **g).count();
            no += listed.iter().filter(|g| !**g).count();
            // [chain, role table, pause]: each at most once for the list; the chain always once.
            assert!(
                once[0] == 1 && once[1] <= 1 && once[2] <= 1,
                "{who} at {where_}: the list read [chain, role table, pause] {once:?} times for {} verbs",
                verbs.len()
            );
            if *chained {
                assert_eq!(
                    once,
                    [1, 1, 1],
                    "{who} at {where_}: the list reads the chain, the role table in force and the pause once each"
                );
                assert!(
                    each[0] as usize >= verbs.len() && each[1] as usize >= verbs.len(),
                    "{who} at {where_}: one by one reads them once a verb: {each:?}"
                );
            }
        }
    }
    assert!(
        yes > 0 && no > 0,
        "the bench gives some verbs and refuses others: {yes} given, {no} refused"
    );
}

#[test]
fn a_caller_with_no_grant_for_the_power_is_refused_with_grants_word() {
    let v = vault();
    let p = People::new(&["ann", "bob"], &[]);
    let read = v.read(&p);
    let req = request(&p, "bob", "notes.list", ActInput::default());
    assert_eq!(
        word_of(judged(&read, &req)),
        core_grant::words::MISSING_POWER
    );
    judged(
        &read,
        &request(&p, "ann", "notes.list", ActInput::default()),
    )
    .unwrap();
}

#[test]
fn ga_2_a_grant_taken_back_between_the_judgement_and_the_write_is_refused() {
    let v = vault();
    let mut p = People::new(&["ann", "bob"], &[]);
    let bob = p.holder("bob");
    let grant = p.give(bob, &[n("notes.write")], Reach::At(world("a")));
    let first = v.read(&p);
    let j = judged(
        &first,
        &request(&p, "bob", "notes.write", ActInput::default()),
    )
    .expect("bob holds the power at the call");
    assert_eq!(j.under(), vec![grant.0]);
    assert!(
        judge_again(&first, &j).is_ok(),
        "nothing changed: the power is still live"
    );
    p.take_back("ann", grant);
    let newer = v.read(&p);
    let r = judge_again(&newer, &j).unwrap_err();
    assert_eq!(r.word, crate::words::POWER_ENDED);
    assert!(
        r.why.contains(core_grant::words::MISSING_POWER.as_str()),
        "Grant's own word is kept in the reason"
    );
}

#[test]
fn a_proposal_holder_cannot_pass_on_power_with_give_give_role_or_make_pass() {
    use core_grant::EndChoice;
    let v = vault();
    let mut p = People::new(&["ann", "ben"], &["scout"]);
    let scout = p.holder("scout");
    let ben = p.holder("ben");
    let reach = Reach::At(world("a"));
    p.issue(
        "ann",
        scout,
        &[powers::GIVE, powers::ASSIGN_ROLE],
        reach,
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
        None,
    );
    let give = Give::new(
        ben,
        None,
        [n("notes.write")].into(),
        reach,
        GrantKind::Ordinary,
    );
    let args = payload(&give);
    let mut read = v.read(&p);
    let base_entry = read
        .verbs
        .get(&n("notes.list"))
        .expect("the notes verbs are in the table")
        .entry
        .clone();
    let pass_on = [
        ("grant.give", powers::GIVE),
        ("grant.give_role", powers::ASSIGN_ROLE),
        ("grant.make_pass", powers::GIVE),
    ];
    let mut rows: BTreeMap<Name, VerbRow> = read
        .verbs
        .iter()
        .map(|r| (r.entry.decl.name.clone(), r.clone()))
        .collect();
    for (verb, power) in &pass_on {
        let mut decl = VerbDecl::write(
            n(verb),
            n("grant.give"),
            n("grant.nothing"),
            classes::WIDEN_OTHERS_GRANT,
            Undo::ByVerb {
                verb: n("grant.take_back"),
            },
            &[n("notes.keep")],
        );
        decl.power = power.clone();
        let mut entry = base_entry.clone();
        entry.decl = decl;
        rows.insert(
            n(verb),
            VerbRow {
                entry,
                owner: core_pack::CORE,
                body: VerbBody::NotHere,
            },
        );
    }
    read.verbs = Arc::new(VerbTable::from_rows(rows));
    for (verb, _) in &pass_on {
        let frame = ActInput {
            args: args.clone(),
            ..ActInput::default()
        };
        let req = request(&p, "scout", verb, frame);
        assert_eq!(
            word_of(judged(&read, &req)),
            core_grant::words::GIVER_LACKS_POWER,
            "{verb}"
        );
    }
}

#[test]
fn at_the_write_the_key_a_person_was_proved_by_must_still_speak_for_them() {
    let v = vault();
    let mut p = People::new(&["ann", "bob"], &[]);
    let bob = p.holder("bob");
    p.give(bob, &[n("notes.write")], Reach::At(world("a")));
    let first = v.read(&p);
    let j = judged(
        &first,
        &request(&p, "bob", "notes.write", ActInput::default()),
    )
    .expect("bob holds the power at the call");
    assert!(
        judge_again(&first, &j).is_ok(),
        "the key still speaks for bob"
    );
    let bob_handle = p.keys["bob"].1;
    let bob_key = p.ks.public(&bob_handle).expect("bob's key");
    p.people.unbind_key(&bob_key);
    let newer = v.read(&p);
    let r = judge_again(&newer, &j).expect_err("the proof key no longer speaks for bob");
    assert_eq!(r.word, crate::words::POWER_ENDED);
    assert!(
        r.why.contains("no longer speaks for"),
        "the reason names the key: {}",
        r.why
    );
}

// Check-in allows reversible work for a named agent. Machines and packs still ask.
#[test]
fn an_agent_with_no_role_writes_with_no_ask_and_a_guarded_act_a_machine_or_a_pack_still_asks() {
    let v = vault();
    let mut p = People::new(&["ann"], &["scribe"]);
    let scribe = p.holder("scribe");
    p.give(
        scribe,
        &[n("notes.write"), n("notes.look_up")],
        Reach::At(world("a")),
    );
    let read = v.read(&p);
    let look_up = request(&p, "scribe", "notes.look_up", ActInput::default());
    let look_up = judged(&read, &look_up)
        .expect("the agent holds the power")
        .wait;
    assert!(
        matches!(look_up, Waits::Ask { .. }),
        "its pack guards the effect: {look_up:?}"
    );
    let req = request(&p, "scribe", "notes.write", ActInput::default());
    let j = judged(&read, &req).expect("the agent holds the power");
    let go = Waits::Go(GoBasis::NeverAsk {
        bypassed_by: vec![],
    });
    assert_eq!(j.wait, go, "and is asked nothing");
    for actor in [
        ProvedActor::Machine(MachineId(id("a machine"))),
        ProvedActor::Pack(n("mail")),
    ] {
        let facts = wait_facts(&read, j.call, &j.verb, &req.input, &actor, &j.power);
        let waits = does_it_wait(&read, &facts, &j.power, None).expect("Check-in decides");
        let Waits::Ask { plan, ladder } = waits else {
            panic!("the same write waits: {actor:?}")
        };
        let asks = (core_checkin::AskTo::Ladder, Mode::AlwaysAsk);
        assert_eq!((plan.to, plan.mode), asks, "{actor:?}");
        let asked: Vec<_> = ladder.rungs.iter().map(|r| r.people.clone()).collect();
        assert_eq!(
            asked,
            vec![vec![p.person("ann")]],
            "the Owner alone, at once: {actor:?}"
        );
    }
}

// PQ6 uses the undo window of the person the send is for.
#[test]
fn the_undo_send_window_of_a_send_is_read_for_the_person_the_act_is_for() {
    let p = People::new(&["ann", "bob"], &[]);
    let (ann, bob) = (p.holder("ann"), p.holder("bob"));
    let mut v = vault();
    v.db.set(
        core_setting::KEY_UNDO_SEND_WINDOW_MS,
        core_setting::SettingPlace::Person(bob.id),
        Value::Int(10_000),
    );
    let read = v.read(&p);
    let req = request(&p, "ann", "notes.post", ActInput::default());
    let j = judged(&read, &req).expect("the Owner is judged");
    let undo_for = |for_whom| {
        wait_facts_reaching(
            &read,
            j.call,
            &j.verb,
            &req.input,
            &j.actor,
            &j.power,
            &BTreeSet::new(),
            for_whom,
        )
        .act
        .undo
    };
    assert_eq!(
        undo_for(None),
        core_checkin::Undo::OneWay,
        "the actor's own window is off"
    );
    assert_eq!(undo_for(Some(ann)), core_checkin::Undo::OneWay);
    assert_eq!(
        undo_for(Some(bob)),
        core_checkin::Undo::OneWayOnceSent,
        "the window of the person the send is for"
    );
}

#[test]
fn r4_a_row_the_caller_may_not_see_is_neither_scanned_nor_counted_nor_served() {
    let v = vault();
    let mut p = People::new(&["ann", "bob"], &[]);
    let bob = p.holder("bob");
    p.give(bob, &[powers::READ, n("notes.list")], Reach::At(world("a")));
    let read = v.read(&p);
    let j = judged(
        &read,
        &request(&p, "bob", "notes.list", ActInput::default()),
    )
    .expect("bob may list");
    let view = j.view(&read);
    let records = view.scan(&core_rows::memory::TABLE_RECORD, b"");
    assert_eq!(records.len(), 1, "only the memo of world a");
    assert_eq!(
        core_memory::count_rows(
            &view,
            &ScopeValue {
                reader: bob.id,
                at: Moment(100),
                sights: vec![Sight {
                    place: world("b"),
                    window: Window::ALWAYS,
                    floor: u8::MAX
                }]
            },
            &core_rows::memory::TABLE_RECORD,
            &core_rows::memory::Filter::default()
        ),
        0,
        "a count through the view never meets the withheld row"
    );
    let cut = view.scan_range(&core_rows::memory::TABLE_RECORD, b"", None, 1);
    assert_eq!(cut.len(), 1);
    assert_eq!(
        RowKey::new(core_rows::memory::TABLE_RECORD, cut[0].0.clone()),
        v.memo_a,
        "narrowed before the cut"
    );
    assert!(view.get(&v.memo_b).is_none());
    assert!(
        view.get(&v.note).is_some(),
        "the pack's own plain table is given to its body"
    );
    assert!(
        view.get(&v.message).is_none(),
        "another pack's table is not given"
    );
    assert!(
        view.get(&core_setting::default_row_key(&KEY_ROLE_TABLE))
            .is_none(),
        "the core's own tables are not given to a pack's body"
    );
    let served: Vec<RowKey> = view.served().into_iter().map(|s| s.key).collect();
    let expected: BTreeSet<RowKey> = [v.memo_a.clone(), v.note.clone()].into_iter().collect();
    assert_eq!(
        served,
        expected.into_iter().collect::<Vec<_>>(),
        "served: the memo of world a and the note, in key order"
    );
}

// VIEWS-N5 skips a withheld first page without consuming the visible row limit.
#[test]
fn a_range_read_in_windows_passes_a_withheld_row_and_gives_the_next_one() {
    let v = vault();
    assert!(
        v.memo_b.key < v.memo_a.key,
        "the withheld memo sorts first, so the first window holds only it"
    );
    let mut p = People::new(&["ann", "bob"], &[]);
    let bob = p.holder("bob");
    p.give(bob, &[powers::READ, n("notes.list")], Reach::At(world("a")));
    let read = v.read(&p);
    let view = judged(
        &read,
        &request(&p, "bob", "notes.list", ActInput::default()),
    )
    .expect("bob may list")
    .view(&read);
    let table = &core_rows::memory::TABLE_RECORD;
    let keys = |rows: Vec<(Vec<u8>, core_rows::store::Row)>| {
        rows.into_iter()
            .map(|(k, _)| RowKey::new(table.clone(), k))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        keys(view.scan_range(table, b"", None, 1)),
        vec![v.memo_a.clone()],
        "the cut at one"
    );
    assert_eq!(
        keys(view.scan_range(table, b"", None, 5)),
        vec![v.memo_a.clone()],
        "the range ends"
    );
    assert!(
        view.scan_range(table, &[v.memo_a.key.as_slice(), &[0]].concat(), None, 1)
            .is_empty(),
        "after it"
    );
}

#[test]
fn t13_a_packs_grant_that_came_with_an_install_counts_only_while_its_hash_is_in_force() {
    let mut p = People::new(&["ann"], &[]);
    let grant = p.give(
        pack_holder(&n("notes")),
        &[n("notes.write")],
        Reach::At(world("a")),
    );
    let job = Origin::Job {
        pack: n("notes"),
        job: n("notes.sweep"),
        work: id("work"),
    };
    let req = request(&p, "ann", "notes.write", ActInput::default());
    let run = |read: &ReadState| call_from(read, &req, &job);
    run(&vault().read(&p)).expect("independently granted power");
    let mut v = vault_with(&core_declaration(), notes(), Some(grant), Batch::new());
    let candidate = v.read(&p);
    assert_eq!(word_of(run(&candidate)), core_grant::words::MISSING_POWER);
    v.activate_notes();
    let active = v.read(&p);
    let j = run(&active).unwrap();
    assert_eq!(j.under(), [grant.0]);
    assert_eq!(judge_again(&active, &j).unwrap().under.len(), 1);
    assert_eq!(
        word_of(judge_again(&candidate, &j)),
        words::READ_STATE_OLDER
    );

    let off = core_pack::switch_off(&v.db.store.snapshot(), &n("notes"), world("a")).unwrap();
    v.db.apply(off, "switch off");
    let ended = judge_again(&v.read(&p), &j).unwrap_err();
    assert_eq!(ended.word, crate::words::POWER_ENDED);
    assert!(ended.why.contains("content hash"), "{}", ended.why);
}

#[test]
fn t10_a_guard_is_a_risky_setting_the_owner_switches_off_and_a_grant_of_the_owners_names() {
    let guard = GuardedEffect::KeysOrRecoveryChange;
    let key = guard.switch_key().expect("the guard has a switch");
    let reached: BTreeSet<Name> = [guard.name()].into_iter().collect();
    let mut p = People::new(&["ann", "bob", "cy"], &[]);
    let (ann, bob, cy) = (p.holder("ann"), p.holder("bob"), p.holder("cy"));
    p.give(
        bob,
        &[
            n("notes.write"),
            core_grant::judge::setting_key_power(&key).expect("the key is named by a power"),
        ],
        Reach::Vault,
    );
    p.give(cy, &[n("notes.write")], Reach::Vault);
    let waits = |v: &Vault, caller: &'static str| {
        let read = v.read(&p);
        let req = request(&p, caller, "notes.write", ActInput::default());
        let j = judged(&read, &req).expect("the caller holds the power");
        // The Owner's proof is of owner grade here (the bench's keys are not); nobody else's is.
        let ProvedActor::Person(proved) = j.actor.clone() else {
            panic!("a person is proved")
        };
        let actor = ProvedActor::Person(Proved {
            owner_grade: caller == "ann",
            ..proved
        });
        let facts = wait_facts_reaching(
            &read, j.call, &j.verb, &req.input, &actor, &j.power, &reached, None,
        );
        does_it_wait(&read, &facts, &j.power, None).expect("Check-in decides")
    };
    let mut v = vault();
    let Waits::Ask { plan, ladder } = waits(&v, "ann") else {
        panic!("the Owner's own guarded act is held")
    };
    assert_eq!(
        plan.to,
        core_checkin::AskTo::OwnProof(PersonId(ann.id)),
        "for her one confirm on her own proof"
    );
    assert_eq!(
        ladder
            .rungs
            .iter()
            .map(|r| r.people.clone())
            .collect::<Vec<_>>(),
        vec![vec![PersonId(ann.id)]],
        "one rung, the actor"
    );
    assert_eq!(
        waits(&v, "bob"),
        Waits::Go(GoBasis::GuardGranted(vec![guard])),
        "a Grant of the Owner's names the guard for bob"
    );
    assert!(
        matches!(waits(&v, "cy"), Waits::Ask { plan, .. } if plan.to == core_checkin::AskTo::Ladder),
        "no Grant names it for cy: an ask to the ladder"
    );
    v.db.set(key, core_setting::SettingPlace::Vault, Value::Bool(false));
    assert_eq!(
        waits(&v, "ann"),
        Waits::Go(GoBasis::GuardOff(vec![guard])),
        "switched off: the Owner's own act goes"
    );
    assert!(
        matches!(waits(&v, "cy"), Waits::Ask { .. }),
        "the Owner's switch speaks for the Owner's own act only"
    );
}

#[test]
fn t10_widening_off_reads_model_and_honors_vault_row() {
    use core_checkin::{Author, ModeRow, Subject, Whom, mode_row_id};
    use core_decls::grant::roles;

    let key = GuardedEffect::WorldWideningByAgent
        .switch_key()
        .expect("world widening has a switch");
    let reached: BTreeSet<Name> = [core_checkin::effects::WORLD_WIDENING]
        .into_iter()
        .collect();
    let mut p = People::new(&["ann"], &["bot"]);
    let bot = p.holder("bot");
    p.issue(
        "ann",
        bot,
        &[n("notes.write")],
        Reach::Vault,
        GrantKind::Ordinary,
        Some(roles::DEPUTY),
    );

    let sure = TypedAnswer::Label {
        label: core_checkin::port::labels::GO,
        chance_permille: 990,
    };
    let unsure = TypedAnswer::Label {
        label: core_checkin::port::labels::GO,
        chance_permille: 500,
    };
    let facts_for = |read: &ReadState, class: Name, undo: core_checkin::Undo| {
        let req = request(&p, "bot", "notes.write", ActInput::default());
        let j = judged(read, &req).expect("bot holds the power");
        assert_eq!(j.power.agent, AgentReach::Acts);
        let mut facts = wait_facts_reaching(
            read, j.call, &j.verb, &req.input, &j.actor, &j.power, &reached, None,
        );
        assert_eq!(facts.actor.role, Some(roles::DEPUTY));
        assert_eq!(facts.actor.kind, PersonKind::Agent);
        assert!(!facts.actor.is_owner);
        facts.act.class = class;
        facts.act.undo = undo;
        (j.power, facts)
    };

    let mut v = vault();
    let read_on = v.read(&p);
    let (power_on, add_on) = facts_for(&read_on, classes::MEMBER_ADD, core_checkin::Undo::Undoable);
    assert!(!reads_a_model(&read_on, &add_on, &power_on));
    assert!(matches!(
        does_it_wait(&read_on, &add_on, &power_on, Some(&sure)).expect("decides"),
        Waits::Ask { plan, .. } if plan.to == core_checkin::AskTo::Affected && plan.mode == Mode::AlwaysAsk
    ));

    v.db.set(key, core_setting::SettingPlace::Vault, Value::Bool(false));
    let read_off = v.read(&p);
    let (power_off, add_off) =
        facts_for(&read_off, classes::MEMBER_ADD, core_checkin::Undo::Undoable);
    assert!(
        reads_a_model(&read_off, &add_off, &power_off),
        "widening off exposes MEMBER_ADD's AskWhenUnsure so the Gate calls the sure-model port"
    );
    assert_eq!(
        does_it_wait(&read_off, &add_off, &power_off, Some(&sure)).expect("decides"),
        Waits::Go(GoBasis::ModelSure)
    );
    for answer in [None, Some(&unsure)] {
        assert!(matches!(
            does_it_wait(&read_off, &add_off, &power_off, answer).expect("decides"),
            Waits::Ask { plan, .. } if plan.to == core_checkin::AskTo::Ladder && plan.mode == Mode::AskWhenUnsure
        ));
    }
    let (power_widen, widen_off) = facts_for(
        &read_off,
        classes::WIDEN_OTHERS_GRANT,
        core_checkin::Undo::OneWay,
    );
    assert!(matches!(
        does_it_wait(&read_off, &widen_off, &power_widen, Some(&sure)).expect("decides"),
        Waits::Ask { plan, .. } if plan.to == core_checkin::AskTo::Ladder && plan.mode == Mode::AskWhenUnsure
    ));

    let about = Subject::Class(classes::WIDEN_OTHERS_GRANT);
    let author = Author::PolicyHolder(p.person("ann"));
    let vault_row = ModeRow {
        id: mode_row_id(&about, &Reach::Vault, &Whom::Role(roles::DEPUTY), &author),
        about,
        at: Reach::Vault,
        whom: Whom::Role(roles::DEPUTY),
        mode: Mode::NeverAsk,
        author,
    };
    let row = core_checkin::write_row(
        &v.db.store.snapshot(),
        &core_checkin::RowChange::Put(vault_row.clone()),
        world("a"),
    )
    .unwrap();
    v.db.apply(row, "widening mode");
    let read_row = v.read(&p);
    let (power_row, widen_row) = facts_for(
        &read_row,
        classes::WIDEN_OTHERS_GRANT,
        core_checkin::Undo::OneWay,
    );
    assert!(!reads_a_model(&read_row, &widen_row, &power_row));
    assert_eq!(
        does_it_wait(&read_row, &widen_row, &power_row, None).expect("decides"),
        Waits::Go(GoBasis::NeverAskByRow(vec![vault_row.id]))
    );

    // GR-8 (AgentReach::Proposes) still forces AlwaysAsk and suppresses model reads even with widening off.
    let mut proposes_power = power_row;
    proposes_power.agent = AgentReach::Proposes;
    assert!(!reads_a_model(&read_row, &widen_row, &proposes_power));
    assert!(matches!(
        does_it_wait(&read_row, &widen_row, &proposes_power, Some(&sure)).expect("decides"),
        Waits::Ask { plan, .. } if plan.to == core_checkin::AskTo::Ladder && plan.mode == Mode::AlwaysAsk
    ));
}

#[test]
fn t10_a_risky_key_is_changed_under_the_owners_grant_only_when_it_names_the_key_for_every_holder_on_the_way()
 {
    let key = GuardedEffect::KeysOrRecoveryChange
        .switch_key()
        .expect("the guard has a switch");
    let mut p = People::new(&["ann", "bob", "cy"], &[]);
    let (ann, bob, cy) = (p.holder("ann"), p.holder("bob"), p.holder("cy"));
    let named = p.give(
        bob,
        &[
            n("notes.write"),
            core_grant::judge::setting_key_power(&key).expect("the key is named by a power"),
        ],
        Reach::Vault,
    );
    p.give(cy, &[n("notes.write")], Reach::Vault);
    let v = vault();
    let read = v.read(&p);
    let change = |caller: &'static str, for_whom: Option<Holder>| {
        let req = CallReq {
            for_whom,
            ..request(&p, caller, "notes.write", ActInput::default())
        };
        let j = judged(&read, &req).expect("every holder on the way holds the verb's power");
        may_change_key(&read, &j.actor, &j.power, &key)
    };
    let under_the_grant = Ok(core_setting::MayChange::UnderOwnerGrant(named.0));
    assert_eq!(
        change("bob", None),
        under_the_grant,
        "the Owner's Grant names the key for bob"
    );
    assert_eq!(
        word_of(change("bob", Some(cy))),
        core_setting::words::RISKY_NEEDS_OWNER,
        "no Grant names it for cy, whom the act is for"
    );
    assert_eq!(
        word_of(change("cy", Some(bob))),
        core_setting::words::RISKY_NEEDS_OWNER,
        "nor for cy as the caller"
    );
    assert_eq!(
        change("bob", Some(ann)),
        under_the_grant,
        "an Owner on the way takes nothing away"
    );
    // An Owner by role proved by a key BELOW owner grade acts as any other person: named beside a holder whose
    // Grant names the key, the Owner is still judged, and no Grant names the key for the Owner.
    let weak_owner = |for_whom: Option<Holder>| {
        let req = CallReq {
            for_whom,
            ..request(&p, "ann", "notes.write", ActInput::default())
        };
        let j = judged(&read, &req).expect("the Owner holds the verb's power");
        let ProvedActor::Person(proved) = j.actor.clone() else {
            panic!("a person calls")
        };
        may_change_key(
            &read,
            &ProvedActor::Person(Proved {
                owner_grade: false,
                ..proved
            }),
            &j.power,
            &key,
        )
    };
    assert_eq!(
        word_of(weak_owner(Some(bob))),
        core_setting::words::RISKY_NEEDS_OWNER,
        "not on the Grant of the holder the act is for"
    );
    assert_eq!(
        word_of(weak_owner(None)),
        core_setting::words::RISKY_NEEDS_OWNER,
        "nor alone"
    );
}

// A pending hold puts the payer first even when Check-in already requires a ladder.
#[test]
fn the_payer_of_a_pending_hold_is_asked_first_and_alone_when_the_act_itself_would_go() {
    let v = vault();
    let mut p = People::new(&["ann", "bob"], &[]);
    let bob = p.holder("bob");
    p.give(bob, &[n("notes.send")], Reach::Vault);
    let read = v.read(&p);
    let payer = PersonId(id("the payer of the line"));
    let (power, facts) = wait_case(&read, &p, "ann", "notes.write");
    assert!(matches!(
        does_it_wait_paying(&read, &facts, &power, None, None),
        Ok(Waits::Go(_))
    ));
    let Ok(Waits::Ask { plan, ladder }) =
        does_it_wait_paying(&read, &facts, &power, None, Some(payer))
    else {
        panic!("the act waits for the payer")
    };
    assert_eq!(plan.to, core_checkin::AskTo::Payer(payer));
    assert_eq!(
        ladder
            .rungs
            .iter()
            .map(|r| r.people.clone())
            .collect::<Vec<_>>(),
        vec![vec![payer]],
        "one rung, the payer"
    );
    let (power, facts) = wait_case(&read, &p, "bob", "notes.send");
    let waits = does_it_wait_paying(&read, &facts, &power, None, Some(payer));
    let Ok(Waits::Ask { plan, ladder }) = waits else {
        panic!("bob's send asks")
    };
    assert_eq!(plan.to, core_checkin::AskTo::Ladder);
    assert_eq!(
        ladder.rungs.first().map(|r| r.people.clone()),
        Some(vec![payer]),
        "the payer's own answer is the first rung"
    );
    assert!(
        ladder.rungs.len() > 1,
        "the ladder of the act follows: {:?}",
        ladder.rungs
    );
}

// T13 projects the caller’s proved sight into the act context.
#[test]
fn t13_the_context_of_an_act_carries_its_callers_scope_from_proved_facts() {
    let v = vault();
    let mut p = People::new(&["ann", "bob"], &[]);
    let bob = p.holder("bob");
    p.give(bob, &[powers::READ, n("notes.list")], Reach::At(world("a")));
    let read = v.read(&p);
    let frame = ActInput::default();
    let of_owner = judged(&read, &request(&p, "ann", "notes.list", frame.clone()))
        .expect("the Owner may list")
        .context();
    let of_bob = judged(&read, &request(&p, "bob", "notes.list", frame))
        .expect("bob may list")
        .context();
    assert_eq!(of_owner.place, of_bob.place, "the same place of the act");
    assert_eq!(
        of_owner
            .scope
            .sights
            .iter()
            .map(|s| (s.place, s.floor))
            .collect::<Vec<_>>(),
        vec![(world("a"), level::SEALED)]
    );
    assert_eq!(of_bob.scope.reader, bob.id);
    assert_eq!(
        of_bob
            .scope
            .sights
            .iter()
            .map(|s| (s.place, s.floor))
            .collect::<Vec<_>>(),
        vec![(world("a"), level::RESTRICTED)]
    );
}

#[test]
fn the_owner_sees_every_world_and_a_core_body_the_whole_shown_view() {
    let v = vault();
    let p = People::new(&["ann"], &[]);
    let read = v.read(&p);
    let j = judged(
        &read,
        &request(&p, "ann", "notes.list", ActInput::default()),
    )
    .expect("the Owner may list");
    assert!(matches!(j.readers[0], Reader::Everything { .. }));
    let view = j.view(&read);
    assert_eq!(view.scan(&core_rows::memory::TABLE_RECORD, b"").len(), 2);
    assert!(
        view.get(&v.message).is_none(),
        "the Owner's pack body still reads no other pack's table"
    );
    let core = NarrowedView::new(&read, BodyOf::Core, j.readers[0].clone(), Vec::new());
    assert!(
        core.get(&v.message).is_some(),
        "a core body reads every pack's table"
    );
    assert!(
        core.get(&core_setting::default_row_key(&KEY_ROLE_TABLE))
            .is_some(),
        "and the core's own tables"
    );
}

// F07 narrows one grant independently of other grants.
#[test]
fn f07_a_grant_narrowed_for_read_below_its_reach_never_shows_the_narrowed_place() {
    use core_scope::ScopeValueRules;
    let v = vault();
    let mut p = People::new(&["ann", "bob"], &[]);
    let bob = p.holder("bob");
    let grant = p.give(bob, &[powers::READ], Reach::At(world("a")));
    p.give(bob, &[powers::READ], Reach::At(world("b")));
    let narrowed = Place {
        project: Axis::One(id("the narrowed project")),
        ..world("a")
    };
    let shows = |p: &People, place: &Place| {
        let read = v.read(p);
        scope_of(&read, &bob, read.folded.role_value())
            .value_over(&[place.world].into_iter().collect())
            .admits(place, Moment(10), level::PRIVATE)
    };
    assert!(
        shows(&p, &world("a")) && shows(&p, &narrowed) && shows(&p, &world("b")),
        "before the narrowing the Grant shows its whole reach"
    );
    p.narrow(grant, narrowed, powers::READ);
    assert!(
        !shows(&p, &narrowed),
        "the narrowed place is not shown through the narrowed Grant"
    );
    assert!(
        shows(&p, &world("b")),
        "a Grant that is not narrowed still gives its sight"
    );
}

#[test]
fn ga_10_a_copy_that_has_not_joined_may_read_and_write_inside_and_may_not_send() {
    let v = vault();
    let p = People::new(&["ann"], &[]);
    let mut read = v.read(&p);
    read.copy.joined = false;
    let call =
        |read: &ReadState, verb| judged(read, &request(&p, "ann", verb, ActInput::default()));
    for verb in ["notes.list", "notes.write"] {
        call(&read, verb).unwrap();
    }
    assert_eq!(
        word_of(call(&read, "notes.send")),
        crate::words::COPY_NOT_JOINED
    );
    let mut hand_over = read
        .tables
        .verbs
        .get(&Name::new("notes.write"))
        .expect("the bench declares the verb")
        .decl
        .clone();
    hand_over.losses = vec![core_decls::setting::Loss::SecretLeaving];
    assert_eq!(
        copy_may_act(&read, &hand_over)
            .expect_err("a kept value does not leave an unjoined copy")
            .word,
        crate::words::COPY_NOT_JOINED
    );
    let joined = v.read(&p);
    assert!(
        copy_may_act(&joined, &hand_over).is_ok(),
        "once joined, the hand-over is judged"
    );
    call(&joined, "notes.send").unwrap();
}

#[test]
fn an_audience_narrows_the_view_and_binds_what_was_served() {
    let v = vault();
    let mut p = People::new(&["ann", "carol"], &[]);
    let carol = p.holder("carol");
    p.give(carol, &[powers::READ], Reach::At(world("b")));
    let read = v.read(&p);
    let frame = ActInput {
        audience: vec![Named::Person(carol.id)],
        ..ActInput::default()
    };
    let j = judged(&read, &request(&p, "ann", "notes.show", frame)).expect("the Owner may show");
    assert_eq!(j.audience.readers.len(), 1);
    let view = j.view(&read);
    let rows = view.scan(&core_rows::memory::TABLE_RECORD, b"");
    assert_eq!(
        rows.len(),
        1,
        "the Owner sees both memos; the view shows only what carol may see"
    );
    let bound = j
        .audience
        .bind(&view.shown(), Moment(100))
        .expect("what was served may be shown to carol");
    assert_eq!(bound.readers, vec![carol.id]);
    let wider = shown("memo a", world("a"), level::PRIVATE);
    assert_eq!(
        word_of(j.audience.bind(&[wider], Moment(100))),
        core_scope::words::AUDIENCE_WIDER
    );
}

// SC26 rejects missing provenance even for an Owner.
#[test]
fn an_answer_with_a_source_that_cannot_be_found_is_unproved_and_bound_for_nobody() {
    let mut v = vault();
    let absent = RowKey::by_id(core_rows::memory::TABLE_RECORD, id("absent"));
    let (unheld, batch) = v.db.memo(world("b"), "derived", 10, vec![absent]);
    v.db.apply(batch, "missing source");
    let p = People::new(&["ann"], &[]);
    let read = v.read(&p);
    let ann = p.holder("ann");
    let frame = ActInput {
        audience: vec![Named::Person(ann.id)],
        ..ActInput::default()
    };
    let j = judged(&read, &request(&p, "ann", "notes.show", frame))
        .expect("the Owner may show to herself");
    let core_view = || {
        NarrowedView::new(
            &read,
            BodyOf::Core,
            scope_of(&read, &ann, read.folded.role_value()),
            Vec::new(),
        )
    };
    let unproved = core_view();
    assert!(
        unproved.get(&unheld).is_some(),
        "a core body is given the row written from a record that is not here"
    );
    assert_eq!(unproved.sources(), Sources::Unproved);
    assert_eq!(
        word_of(j.audience.bind_sources(&unproved.sources(), Moment(100))),
        words::SOURCE_UNPROVED
    );
    let proved = core_view();
    assert!(proved.get(&v.memo_a).is_some());
    assert!(matches!(proved.sources(), Sources::Proved(rows) if rows.len() == 1));
    j.audience
        .bind_sources(&proved.sources(), Moment(100))
        .expect("the Owner is shown the row whose sources are proved");
}

fn machine_call(p: &People) -> (CallReq, MachinePart, MachineId) {
    let mut ks = Keystore::in_memory();
    let h = ks.generate();
    let key = ks.public(&h).expect("the machine's key");
    let mut machines = MachinePart::default();
    let mid = MachineId::of_key(&key);
    machines.admit(MachineRecord {
        id: mid,
        key,
        class: MachineClass::Yours,
        residence: Residence(0),
        standing: MachineStanding::In,
    });
    let mut req = request(p, "ann", "notes.write", ActInput::default());
    req.presented = Presented::Key {
        key,
        signature: ks
            .sign(
                &h,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge().message(),
            )
            .expect("signs"),
    };
    (req, machines, mid)
}

#[test]
fn a_machine_and_a_job_are_proved_and_a_job_runs_under_its_packs_own_grant() {
    let v = vault();
    let mut p = People::new(&["ann"], &[]);
    let (req, mut machines, mid) = machine_call(&p);
    let read = v.with_machines(&p, machines.clone());
    assert_eq!(
        prove_actor(&read, &req, &Origin::Host, &challenge()),
        Ok(ProvedActor::Machine(mid))
    );
    machines.remove(&mid);
    let gone = v.with_machines(&p, machines);
    assert_eq!(
        word_of(prove_actor(&gone, &req, &Origin::Host, &challenge())),
        words::MACHINE_NOT_STANDING
    );

    let job = Origin::Job {
        pack: n("notes"),
        job: n("notes.sweep"),
        work: id("work"),
    };
    assert_eq!(
        prove_actor(&read, &req, &job, &challenge()),
        Ok(ProvedActor::Pack(n("notes")))
    );
    let stranger = Origin::Job {
        pack: n("calendar"),
        job: n("calendar.sweep"),
        work: id("work"),
    };
    assert_eq!(
        word_of(prove_actor(&read, &req, &stranger, &challenge())),
        words::PACK_NOT_INSTALLED
    );
    assert_eq!(
        word_of(call_from(&read, &req, &job)),
        core_grant::words::MISSING_POWER
    );
    p.give(
        pack_holder(&n("notes")),
        &[n("notes.write")],
        Reach::At(world("a")),
    );
    let granted = v.read(&p);
    let j = call_from(&granted, &req, &job).expect("the pack's own Grant gives it");
    assert_eq!(j.actor.holder(), pack_holder(&n("notes")));
}

#[test]
fn a_guard_granted_to_one_holder_on_the_way_does_not_cover_another_holder() {
    let guard = GuardedEffect::KeysOrRecoveryChange;
    let key = guard.switch_key().expect("the guard has a switch");
    let reached: BTreeSet<Name> = [guard.name()].into_iter().collect();
    let mut p = People::new(&["ann", "bob", "cy"], &[]);
    let (bob, cy) = (p.holder("bob"), p.holder("cy"));
    p.give(
        bob,
        &[
            n("notes.write"),
            core_grant::judge::setting_key_power(&key).expect("the key is named by a power"),
        ],
        Reach::Vault,
    );
    p.give(cy, &[n("notes.write")], Reach::Vault);
    let v = vault();
    let read = v.read(&p);
    let waits = |caller: &str, for_whom: Option<Holder>| {
        let mut req = request(&p, caller, "notes.write", ActInput::default());
        req.for_whom = for_whom;
        let j = judged(&read, &req).expect("every holder on the way holds the power");
        let facts = wait_facts_reaching(
            &read, j.call, &j.verb, &req.input, &j.actor, &j.power, &reached, None,
        );
        does_it_wait(&read, &facts, &j.power, None).expect("Check-in decides")
    };
    assert_eq!(
        waits("bob", None),
        Waits::Go(GoBasis::GuardGranted(vec![guard])),
        "the named holder alone goes"
    );
    assert!(
        matches!(waits("bob", Some(cy)), Waits::Ask { .. }),
        "cy on the way has no naming Grant: an ask"
    );
    assert!(
        matches!(waits("cy", Some(bob)), Waits::Ask { .. }),
        "cy as caller has no naming Grant: an ask"
    );
}

#[test]
fn a_machine_whose_signature_over_the_challenge_does_not_verify_is_not_proved() {
    let v = vault();
    let p = People::new(&["ann"], &[]);
    let (req, machines, mid) = machine_call(&p);
    let read = v.with_machines(&p, machines);
    let mut offered = challenge();
    let prove = |challenge: &Challenge| prove_actor(&read, &req, &Origin::Host, challenge);
    assert_eq!(prove(&offered), Ok(ProvedActor::Machine(mid)));
    offered.nonce[0] ^= 1;
    assert_eq!(word_of(prove(&offered)), core_people::words::BAD_PROOF);
}

#[test]
fn a_write_judged_under_an_ordinary_grant_does_not_commit_when_only_a_proposal_grant_stays() {
    use core_grant::EndChoice;
    let v = vault();
    let mut p = People::new(&["ann"], &["scout"]);
    let scout = p.holder("scout");
    p.issue(
        "ann",
        scout,
        &[n("notes.write")],
        Reach::At(world("a")),
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
        None,
    );
    let ordinary = p.give(scout, &[n("notes.write")], Reach::At(world("a")));
    let read = v.read(&p);
    let req = request(&p, "scout", "notes.write", ActInput::default());
    let j = judged(&read, &req).expect("scout holds the power");
    assert!(
        !j.power.is_proposal_grant(),
        "judged under the ordinary Grant"
    );
    assert!(
        judge_again(&read, &j).is_ok(),
        "it commits while the ordinary Grant stands"
    );
    p.take_back("ann", ordinary);
    let after = v.read(&p);
    let live = judged(&after, &req).expect("the proposal Grant still gives the power");
    assert!(
        live.power.is_proposal_grant(),
        "live judgement now stands on the proposal Grant alone"
    );
    let refused = judge_again(&after, &j).expect_err("a downgraded write must not commit");
    assert_eq!(refused.word, crate::words::POWER_ENDED);
}

#[test]
fn the_words_of_this_module_are_declared_names() {
    let w = words::words();
    let set: BTreeSet<&Name> = w.iter().collect();
    assert_eq!(set.len(), w.len(), "no word twice");
    assert!(w.iter().all(|x| x.is_under(&n("gate"))));
}

#[test]
fn run_proposal_forces_proposal_wait_and_excludes_lineage_without_touching_reads() {
    let v = vault();
    let mut p = People::new(&["ann", "parent-agent"], &["scribe"]);
    let scribe = p.holder("scribe");
    p.give(
        scribe,
        &[powers::READ, n("notes.write"), n("notes.list")],
        Reach::At(world("a")),
    );
    let parent = p.person("parent-agent");
    p.make_owner(parent);
    let read = v.read(&p);
    let (write, mut facts) = wait_case(&read, &p, "scribe", "notes.write");
    assert!(matches!(
        does_it_wait(&read, &facts, &write, None),
        Ok(Waits::Go(_))
    ));
    facts.run_proposal = true;
    for excluded in [false, true] {
        if excluded {
            facts.never_answers.insert(parent.0);
        }
        assert!(!reads_a_model(&read, &facts, &write));
        let Waits::Ask { plan, ladder } = does_it_wait(&read, &facts, &write, None).unwrap() else {
            panic!("run_proposal must force Ask");
        };
        assert_eq!(plan.mode, Mode::AlwaysAsk);
        assert_eq!(plan.silence, core_checkin::Silence::Hold);
        let asked: BTreeSet<_> = ladder
            .rungs
            .iter()
            .flat_map(|r| r.people.iter().copied())
            .collect();
        assert!(asked.contains(&p.person("ann")));
        assert_eq!(asked.contains(&parent), !excluded);
        assert!(!asked.contains(&p.person("scribe")));
    }
    let (list, mut facts) = wait_case(&read, &p, "scribe", "notes.list");
    facts.run_proposal = true;
    assert!(matches!(
        does_it_wait(&read, &facts, &list, None),
        Ok(Waits::Go(GoBasis::Read))
    ));
}

#[test]
fn a_write_only_grant_gives_no_sight_and_no_every_world_read() {
    let v = vault();
    let mut p = People::new(&["ann", "bob", "cy"], &[]);
    let bob = p.holder("bob");
    p.give(bob, &[n("notes.write")], Reach::Vault);
    p.give(bob, &[n("notes.write")], Reach::At(world("a")));
    p.give(p.holder("cy"), &[powers::READ], Reach::Vault);
    let read = v.read(&p);
    let scope = scope_of(&read, &bob, read.folded.role_value());
    assert!(
        matches!(scope,Reader::Value(ref value) if value.sights.is_empty()),
        "{scope:?}"
    );
    assert!(
        matches!(
            scope_of(&read, &p.holder("cy"), read.folded.role_value()),
            Reader::EveryWorld { .. }
        ),
        "a read Grant at the vault still reads every world"
    );
}

// GR-8 requires a rooted vault.
fn rooted_by_the_owner(p: &People) -> core_vault::VaultPart {
    let owner_key = p.ks.public(&p.keys["ann"].1).expect("the Owner's key");
    let first = SignedAct::sign(
        ActBody {
            vault: None,
            kind: core_vault::part::KIND_FIRST_ACT,
            payload: postcard::to_allocvec(&core_vault::part::FirstAct {
                nonce: [7; 32],
                rooted_by: core_vault::part::RootedBy::OwnerKey,
            })
            .expect("the first act encodes"),
            signer: owner_key,
            seq: 1,
            parents: Vec::new(),
            at: Moment(1),
            actor: None,
        },
        &p.ks,
        &p.keys["ann"].1,
    )
    .expect("the first act signs");
    let mut vault_part = core_vault::VaultPart::made();
    let ancestry = core_vault::Ancestry::of(std::iter::empty::<&SignedAct>());
    core_vault::part::fold_act(
        &mut vault_part,
        &first,
        &core_vault::part::Handed {
            ancestry: &ancestry,
            kit_anchor: None,
        },
    )
    .expect("the vault is rooted");
    vault_part
}

fn agent_reach_named_only(p: &People) -> core_setting::SettingPart {
    use core_rows::act::FoldRule;
    use core_setting::{
        ActProofs, Actor, Doubt, SettingActPayload, SettingFold, SettingHanded, SlotWrite,
    };
    let key = core_machine::KEY_AGENT_REACH_DEFAULT;
    let word = Value::Text(core_machine::AgentReachDefault::NamedOnly.setting().into());
    let write = SlotWrite::set(key, core_setting::SettingPlace::Vault, &word, Vec::new());
    let (owner, h) = p.keys["ann"];
    let act = SignedAct::sign(
        ActBody {
            vault: None,
            kind: core_setting::ACT_SET,
            payload: SettingActPayload {
                writes: vec![write],
            }
            .encode(),
            signer: p.ks.public(&h).expect("the Owner's key"),
            seq: 2,
            parents: Vec::new(),
            at: Moment(2),
            actor: None,
        },
        &p.ks,
        &h,
    )
    .expect("the Owner's set signs");
    let keys = core_machine::settings::key_table();
    let by_owner = ActProofs {
        decider: Some(Actor::Person(owner.0)),
        power_live: true,
        doubt: Doubt::None,
        kin: Default::default(),
    };
    let handed = SettingHanded {
        keys: &keys,
        proofs: &by_owner,
        signer_is_owner: true,
        owner_grants: &[],
        ancestors: &Default::default(),
        rows: &Default::default(),
        rootings_batch: false,
    };
    let mut setting = core_setting::SettingPart::default();
    let parts = act.parts().expect("the act's parts");
    SettingFold
        .fold_act(&mut setting, &parts, &handed)
        .expect("the Owner's set folds");
    assert_eq!(
        core_machine::agent_reach_default(&setting),
        core_machine::AgentReachDefault::NamedOnly
    );
    setting
}

fn two_machines_in() -> MachinePart {
    let mut ks = Keystore::in_memory();
    let mut machines = MachinePart::default();
    for name in ["this machine", "the laptop"] {
        let h = ks.generate();
        machines.admit(MachineRecord {
            id: MachineId(id(name)),
            key: ks.public(&h).expect("a machine's key"),
            class: MachineClass::Yours,
            residence: Residence(0),
            standing: MachineStanding::In,
        });
    }
    machines
}

#[test]
fn an_agent_on_a_machine_not_named_for_it_waits_for_a_holder_tap() {
    let mut p = People::new(&["ann"], &["scribe"]);
    p.give(
        p.holder("scribe"),
        &[n("notes.write")],
        Reach::At(world("a")),
    );
    let req = request(&p, "scribe", "notes.write", ActInput::default());
    let v = vault();
    let rooted = rooted_by_the_owner(&p);
    let named_only = agent_reach_named_only(&p);
    // No machine names scribe. Only the default policy on a joined machine allows the write.
    for joined in [false, true] {
        for use_default in [true, false] {
            let machines = if joined {
                two_machines_in()
            } else {
                MachinePart::default()
            };
            let mut read = v.with_machines(&p, machines);
            let folded = Arc::make_mut(&mut read.folded);
            folded.vault = rooted.clone().into();
            if !use_default {
                folded.setting = named_only.clone().into();
            }
            let j = judged(&read, &req).unwrap();
            if joined && use_default {
                assert_eq!(j.power.agent, AgentReach::Acts);
                assert!(matches!(j.wait, Waits::Go(_)));
            } else {
                assert_eq!(j.power.agent, AgentReach::Proposes);
                assert!(matches!(j.wait, Waits::Ask { .. }));
            }
        }
    }
}
