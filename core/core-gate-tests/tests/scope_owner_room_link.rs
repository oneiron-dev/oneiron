//! Linking an extra room changes its project association, never who can see either side.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, powers};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::part_a::project::{CardProposal, PROPOSE, START, StartInput, Started};
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_gate_bodies::core_body::part_a::scope::{self, LINK_ROOM_PROJECT, LinkRoomProject};
use core_grant::{GrantKind, Reach, fold::Give};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::{Access, ActInput, PlaceFrom, READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use core_people::{PersonId, PersonKind, Presented};
use core_project::moves::NewCard;
use core_project::{CardId, ProjectId, SignedRevision, Slice};
use core_rows::act::{ActParts, FoldRule, ParentRef, VaultRef};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_rows::store::{RowKey, View, Want};
use core_scope::acts::{ACT_ROOM_LINKED, Mover, RosterActs, Rosters, rewrite_rows};
use core_scope::room::{RoomRoster, linked_project};
use core_scope::{Actor, ActorKind, Roster, TABLE_ROOM_PROJECT, VaultStanding, roles, words};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::path::Path;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.scope.room_link"), &[label.as_bytes()])
}

fn place(name: &str) -> Place {
    Place {
        relationship: Axis::One(id(name)),
        ..vault_place()
    }
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn done(answer: CallAnswer) -> Vec<u8> {
    let CallAnswer::Done { output, .. } = answer else {
        panic!("expected done: {answer:?}");
    };
    output
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).unwrap()
}

struct Member {
    person: PersonId,
    device: Keystore,
    key: KeyHandle,
}

struct Vault {
    gate: Gate,
    ms: u64,
}

impl Vault {
    fn open(path: &Path, ms: u64) -> Self {
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(path.join("vault")),
            keystore: Keystore::open(&path.join("keys")).unwrap(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(ms),
        })
        .unwrap();
        assert!(gate.folded.rooted);
        Self { gate, ms }
    }

    fn call(
        &mut self,
        member: Option<&Member>,
        verb: Name,
        args: &impl Serialize,
        place: Place,
    ) -> CallAnswer {
        let from = self.gate.tables.verbs.get(&verb).unwrap().decl.place;
        let input = ActInput {
            place: (from == PlaceFrom::Input).then_some(place),
            args: postcard::to_allocvec(args).unwrap(),
            ..ActInput::default()
        };
        self.send(member, verb, input, place)
    }

    fn send(
        &mut self,
        member: Option<&Member>,
        verb: Name,
        input: ActInput,
        place: Place,
    ) -> CallAnswer {
        self.ms += 10;
        let now = at(self.ms);
        let call = CallId::of(&[verb.as_str().as_bytes(), &self.ms.to_le_bytes()]);
        let presented = match member {
            None => self.gate.present_signing_key(call, now).unwrap(),
            Some(m) => {
                let message = self.gate.challenge_for(call, now).message();
                let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
                let signature = m.device.sign(&m.key, purpose, &message).unwrap();
                let key = m.device.public(&m.key).unwrap();
                Presented::Key { key, signature }
            }
        };
        let req = CallReq {
            call,
            verb,
            input: input.encode(),
            presented,
            for_whom: None,
            place,
        };
        self.gate.call(req, now)
    }

    fn owner<T: DeserializeOwned>(&mut self, verb: Name, args: &impl Serialize, place: Place) -> T {
        decode(&done(self.call(None, verb, args, place)))
    }

    fn admit(&mut self, label: &str) -> Member {
        let invite = InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let handed: HandedValue = self.owner(Name::new("people.invite"), &invite, vault_place());
        let invited: Invited = decode(&handed.answer);
        let mut device = Keystore::in_memory();
        let key = device.generate();
        self.ms += 10;
        let joined = accept_on_own_proof(
            &mut self.gate,
            &device,
            &key,
            invited.invitation,
            handed.value.as_slice().try_into().unwrap(),
            &format!("{label} joins"),
            vault_place(),
            at(self.ms),
        );
        done(joined.unwrap());
        let person = invited.person;
        let give = Give {
            holder: Holder::person(person),
            role: Some(core_decls::grant::roles::MEMBER),
            powers: [powers::READ, powers::WORK].into_iter().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        done(self.call(None, Name::new("grant.give"), &give, vault_place()));
        Member {
            person,
            device,
            key,
        }
    }

    fn project(&mut self, name: &str, lead: PersonId) -> ProjectId {
        let owner = self.gate.folded.people.first_person().unwrap();
        let root = core_project::read::root_project(&self.gate.store.snapshot()).unwrap();
        let proposal = CardProposal {
            shown_to: owner,
            card: NewCard {
                name: name.into(),
                goal: None,
                lead: Some(lead),
                board: vec![owner],
                members: vec![lead],
                parents: vec![root],
                world: vault_place().world,
                slice: Slice::default(),
            },
        };
        let card: CardId = self.owner(PROPOSE, &proposal, vault_place());
        let row = core_project::moves::card(&self.gate.store.snapshot(), card).unwrap();
        let birth = core_project::moves::birth_of(&row);
        let key = self.gate.signing_key.unwrap();
        let signed = SignedRevision::sign(birth, owner, &self.gate.keystore, &key).unwrap();
        let input = StartInput {
            card,
            signed: Some(signed),
        };
        let started: Started = self.owner(START, &input, vault_place());
        started.project
    }

    fn visible(&mut self, who: &Member, of: Id) -> Option<ScopeRoster> {
        let query = ScopeRosterQuery {
            of,
            within: Window::ALWAYS,
            labels: false,
        };
        decode(&done(self.call(
            Some(who),
            READ_ROSTER,
            &query,
            vault_place(),
        )))
    }
}

fn signed_links(view: &dyn View) -> Vec<LinkRoomProject> {
    core_vault::log::acts(view)
        .into_iter()
        .filter(|a| a.body.kind == ACT_ROOM_LINKED)
        .map(|a| {
            assert!(a.verify());
            core_rows::form::decode(&a.body.payload).unwrap()
        })
        .collect()
}

fn projects(view: &dyn View, ids: [ProjectId; 2]) -> [(core_project::InForce, Roster); 2] {
    ids.map(|p| {
        let state = core_project::read_in_force(view, p).unwrap();
        let home = core_project::roster(view, p).unwrap();
        assert_eq!(home.of, state.home_room);
        assert_eq!(linked_project(view, home.of), None);
        (state, home)
    })
}

/// Compare the actual roster answers and all stored room and thread bytes across each write.
fn link(v: &mut Vault, pair: LinkRoomProject, lead: &Member, member: &Member, thread: Id) {
    let room = pair.room;
    let before = v.gate.store.snapshot();
    let grants = v.gate.folded.grant.clone();
    let seen = v.visible(member, room).unwrap();
    assert!(
        seen.members
            .iter()
            .any(|m| m.who == member.person.0 && m.in_now)
    );
    assert_eq!(v.visible(lead, room), None);
    assert_eq!(v.visible(member, thread), None);
    let list = |v: &mut Vault| {
        done(v.call(
            Some(member),
            scope::READ_ROOMS,
            &scope::Nothing,
            vault_place(),
        ))
    };
    let listed = list(v);
    let output: LinkRoomProject = v.owner(LINK_ROOM_PROJECT, &pair, place("extra"));
    assert_eq!(output, pair);
    let after = v.gate.store.snapshot();
    assert_eq!(linked_project(&after, room), Some(pair.project));
    let key = RowKey::by_id(TABLE_ROOM_PROJECT, room);
    assert_eq!(after.get(&key).unwrap().place, place("extra"));
    assert_eq!(after.scan(&TABLE_ROOM_PROJECT, b"").len(), 1);
    for table in [
        core_scope::TABLE_ROOM,
        core_scope::TABLE_THREAD,
        core_project::TABLE_IN_FORCE,
    ] {
        assert_eq!(before.scan(&table, b""), after.scan(&table, b""));
    }
    assert_eq!(v.gate.folded.grant, grants);
    assert_eq!(v.visible(lead, room), None);
    assert_eq!(v.visible(member, room), Some(seen));
    assert_eq!(v.visible(member, thread), None);
    assert_eq!(list(v), listed);
    assert!(rewrite_rows(&after, &v.gate.folded.scope).is_empty());
}

fn refusals(
    v: &mut Vault,
    lead: &Member,
    member: &Member,
    home: Id,
    pair: LinkRoomProject,
    old: Id,
) {
    let here = place("extra");
    let absent = LinkRoomProject {
        room: id("unknown"),
        ..pair
    };
    let missing = LinkRoomProject {
        project: id("missing"),
        ..pair
    };
    let check = |v: &Vault, answer, word| {
        let CallAnswer::Refused { refusal, .. } = answer else {
            panic!("expected {word}: {answer:?}");
        };
        assert_eq!(refusal.word, Name::new(word), "{refusal}");
        let view = v.gate.store.snapshot();
        assert_eq!(linked_project(&view, pair.room), Some(old));
        assert_eq!(view.scan(&TABLE_ROOM_PROJECT, b"").len(), 1);
        assert_eq!(signed_links(&view).len(), 1);
    };
    for (who, input, at, word) in [
        (Some(lead), pair, here, "gate.opening_required"),
        (Some(lead), absent, here, "gate.opening_required"),
        (Some(member), pair, here, "gate.opening_required"),
        (None, absent, here, "gate.no_such_roster"),
        (
            None,
            LinkRoomProject { room: home, ..pair },
            here,
            "gate.no_such_roster",
        ),
        (None, pair, place("other"), "gate.outside_the_place"),
        (None, missing, here, "project.unknown_project"),
    ] {
        let answer = v.call(who, LINK_ROOM_PROJECT, &input, at);
        check(v, answer, word);
    }
    let short = v.call(None, LINK_ROOM_PROJECT, &pair.room, here);
    check(v, short, "gate.input_unreadable");
    let no_place = v.send(None, LINK_ROOM_PROJECT, ActInput::default(), here);
    check(v, no_place, "pack.input_frame");
}

#[test]
fn owner_links_and_moves_an_extra_room_without_moving_its_readers() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path(), 1_000);
    let lead = v.admit("Lead");
    let member = v.admit("Member");
    let ids = [
        v.project("garden", lead.person),
        v.project("orchard", lead.person),
    ];
    assert_ne!(ids[0], ids[1]);
    let homes = projects(&v.gate.store.snapshot(), ids);
    for (state, home) in &homes {
        assert_eq!(state.seats.lead, Some(lead.person));
        assert!(home.member(&member.person.0).is_none());
    }
    let here = place("extra");
    let room: Id = v.owner(scope::MAKE_ROOM, &scope::Nothing, here);
    let other: Id = v.owner(scope::MAKE_ROOM, &scope::Nothing, place("other"));
    let thread: Id = v.owner(scope::START_THREAD, &room, place("private"));
    let add = scope::RoomAdd {
        room,
        who: member.person.0,
        history: scope::History::FromNow,
        role: None,
    };
    let roster: Roster = v.owner(scope::ADD_TO_ROOM, &add, here);
    let start = v.gate.store.snapshot();
    assert_eq!(linked_project(&start, room), None);
    assert_eq!(linked_project(&start, other), None);
    let [first, next] = ids.map(|p| LinkRoomProject { room, project: p.0 });
    link(&mut v, first, &lead, &member, thread);
    link(&mut v, first, &lead, &member, thread);
    assert_eq!(signed_links(&v.gate.store.snapshot()), vec![first]);

    // A real membership line through the link. Even the room's new owner cannot move it.
    let role = scope::RoomRole {
        room,
        who: add.who,
        role: roles::OWNER,
    };
    let changed: Roster = v.owner(scope::SET_ROOM_ROLE, &role, here);
    assert_ne!(roster, changed);
    assert_eq!(changed.member(&add.who).unwrap().role, Some(roles::OWNER));
    refusals(&mut v, &lead, &member, homes[0].1.of, next, first.project);
    link(&mut v, next, &lead, &member, thread);
    drop(v);

    let mut again = Vault::open(dir.path(), 10_000);
    let view = again.gate.store.snapshot();
    let links = signed_links(&view);
    assert_eq!(links.len(), 2);
    assert!(links.contains(&first) && links.contains(&next));
    assert_eq!(linked_project(&view, room), Some(next.project));
    assert_eq!(linked_project(&view, other), None);
    let other_key = RowKey::by_id(core_scope::TABLE_ROOM, other);
    assert_eq!(view.get(&other_key), start.get(&other_key));
    assert_eq!(projects(&view, ids), homes);
    assert_eq!(again.gate.folded.scope.rooms[&room].roster(), changed);
    assert_eq!(again.visible(&lead, room), None);
    assert!(again.visible(&member, room).is_some());
    assert!(rewrite_rows(&view, &again.gate.folded.scope).is_empty());
}

#[test]
fn one_walked_pair_for_arguments_and_answer() {
    let verbs = core_gate_bodies::core_body::all();
    let decl = &verbs
        .iter()
        .find(|v| v.decl.name == LINK_ROOM_PROJECT)
        .unwrap()
        .decl;
    assert_eq!(decl.name, Name::new("scope.link_room_project"));
    assert_eq!(decl.input, Name::new("scope.room_project_pair"));
    assert_eq!(decl.output, decl.input);
    assert_eq!(decl.place, PlaceFrom::Input);
    assert_eq!(decl.power, powers::WORK);
    assert_eq!(decl.effects, vec![scope::EFFECT_ROSTER]);
    let Access::Write { class, .. } = &decl.access else {
        panic!("not a write")
    };
    assert_eq!(*class, core_checkin::classes::REVERSIBLE_WORK);
    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    let mut forms = walked.0.into_iter().filter(|(name, _)| *name == decl.input);
    let how = Walked::Form(std::any::type_name::<LinkRoomProject>());
    assert_eq!(forms.next().unwrap().1, how);
    assert_eq!(forms.next(), None);

    let (room, project) = (id("room"), id("project"));
    let pair = LinkRoomProject { room, project };
    let json = serde_json::json!({ "room": room, "project": project });
    assert_eq!(serde_json::to_value(pair).unwrap(), json);
    let bytes = postcard::to_allocvec(&(room, project)).unwrap();
    assert_eq!(postcard::to_allocvec(&pair).unwrap(), bytes);
    assert_eq!(decode::<LinkRoomProject>(&bytes), pair);
}

// The fold alone: choose act ids to force the strongest concurrent link and the latest
// causal move to differ. Only the Gate scenario above supplies actual signed acts.
fn act(id_of_act: Id, (kind, payload): (Name, Vec<u8>), parents: &[Id]) -> ActParts {
    ActParts {
        id: id_of_act,
        vault: Some(VaultRef(id("vault"))),
        kind,
        signer: id("signer"),
        seq: 1,
        parents: parents.iter().copied().map(ParentRef).collect(),
        at: Moment(1),
        payload,
    }
}

fn maker() -> Mover<'static> {
    Mover {
        before: &[],
        who: id("maker"),
        kind: ActorKind::Human,
        standing: VaultStanding::Owner,
        agent_joins_by_itself: false,
        erased: None,
        let_back_in: None,
    }
}

fn making() -> (ActParts, Id) {
    let actor = Actor {
        who: maker().who,
        kind: ActorKind::Human,
    };
    let made = RoomRoster::make_at(
        place("room"),
        roles::RoomRoles::shipped(),
        &actor,
        Moment(1),
    )
    .unwrap();
    (act(id("making"), made.as_act(), &[]), made.roster.room())
}

fn linking(key: Id, room: Id, project: Id, after: Id) -> ActParts {
    let payload = core_rows::form::encode(&LinkRoomProject { room, project }).unwrap();
    act(key, (ACT_ROOM_LINKED, payload), &[after])
}

#[test]
fn a_refused_link_changes_nothing_even_when_the_room_exists_locally() {
    let (made, room) = making();
    let mut part = Rosters::default();
    RosterActs.fold_act(&mut part, &made, &maker()).unwrap();
    let before = part.clone();
    let valid = linking(id("link"), room, id("project"), made.id);
    let mut refused = |a: &ActParts, mover: Mover, word| {
        let err = RosterActs.fold_act(&mut part, a, &mover).unwrap_err();
        assert_eq!(err.word, word);
        assert_eq!(part, before);
    };
    for standing in [VaultStanding::Other, VaultStanding::Admin] {
        refused(
            &valid,
            Mover {
                standing,
                ..maker()
            },
            words::NOT_THE_OWNER,
        );
    }
    let agent = Mover {
        kind: ActorKind::Agent,
        ..maker()
    };
    refused(&valid, agent, words::NOT_THE_OWNER);
    let bad = ActParts {
        payload: vec![1],
        ..valid.clone()
    };
    refused(&bad, maker(), words::ROW_UNREADABLE);
    let absent = linking(id("absent"), id("another"), id("project"), made.id);
    refused(&absent, maker(), words::LOG_INCOMPLETE);
    let unrelated = ActParts {
        parents: vec![],
        ..valid
    };
    refused(&unrelated, maker(), words::LOG_INCOMPLETE);
}

fn projection(part: &Rosters, room: Id) -> Option<Id> {
    let (store, _) = core_store::Store::open_in_memory();
    let batch = rewrite_rows(&store.snapshot(), part);
    let key = RowKey::by_id(TABLE_ROOM_PROJECT, room);
    let mut links = batch.wants.iter().filter_map(|w| match w {
        Want::Put(draft) if draft.key == key => Some(decode(&draft.body)),
        _ => None,
    });
    let project = links.next();
    assert_eq!(links.next(), None);
    project
}

#[test]
fn later_moves_win_and_only_concurrent_maxima_compete_by_act_id() {
    let (made, room) = making();
    let mut keys = [id("one"), id("two"), id("three")];
    keys.sort();
    let [low, middle, high] = keys;
    let a = linking(high, room, id("p"), made.id);
    let b = linking(middle, room, id("q"), made.id);
    let c = linking(low, room, id("r"), a.id);
    let fold = |order: &[&ActParts]| {
        let mut part = Rosters::default();
        RosterActs.fold_act(&mut part, &made, &maker()).unwrap();
        for act in order {
            RosterActs.fold_act(&mut part, act, &maker()).unwrap();
        }
        assert_eq!(part.carried.len(), 1);
        part
    };
    assert_eq!(projection(&fold(&[]), room), None);
    assert_eq!(projection(&fold(&[&a, &c, &a]), room), Some(id("r")));
    assert_eq!(projection(&fold(&[&b, &a]), room), Some(id("p")));
    let together = fold(&[&a, &b, &c]);
    assert_eq!(together, fold(&[&b, &a, &c]));
    assert_eq!(together, fold(&[&a, &c, &b]));
    assert_eq!(projection(&together, room), Some(id("q")));
    let mut merged = together;
    let after_both = linking(id("merge"), room, id("s"), c.id);
    let mover = Mover {
        before: &[b.id],
        ..maker()
    };
    RosterActs
        .fold_act(&mut merged, &after_both, &mover)
        .unwrap();
    assert_eq!(projection(&merged, room), Some(id("s")));
}
