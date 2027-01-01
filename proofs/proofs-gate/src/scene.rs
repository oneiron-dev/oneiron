//! Visible and hidden acts for Gate's twin-vault checks. Every row comes through a verb.

use crate::{GateTwins, Vault, Who, decode, done, done_as, encode, id, line_spec, read_verbs, vault_place};
use core_gate::CallAnswer;
use core_gate::core_body::part_a::memory::{self as memory_verbs, PutEntityInput, PutRecordInput};
use core_gate::core_body::part_a::project::{self as project_verbs, SetGoalSpecInput};
use core_gate::core_body::part_a::setting::{self as setting_verbs, Slot, SlotValue};
use core_gate::core_body::part_a::scope::{self as scope_verbs, History, Nothing, RoomAdd, ThreadAdd};
use core_checkin::AskId;
use core_gate::core_body::part_b::checkin as checkin_verbs;
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::core_body::part_b::line as line_verbs;
use core_grant::{
    BindingId, Change, ChangeSet, Circle, CircleRef, GrantId, GrantState, Membership, Reach,
};
use core_line::LineId;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Source};
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_people::PersonId;
use core_project::{GoalAxisKind, GoalAxisSpec, GoalSpecDraft, ProjectId};
use core_pack_api::rows::store::RowKey;
use core_secret::{KeyHandle, Keystore};
use proofs_test_client::forms::PutArgs;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReaderOf {
    /// One thread plus a separate world of the reader's own.
    OnePlace,
    /// A non-owner with read power across the vault, below the sealed band.
    EveryWorld,
}

/// The garden and its records are shared. The cellar and another person's thread
/// are out of reach for [`ReaderOf::OnePlace`]. Rosters and sealed rows also test
/// restrictions within the reader's reach.
pub struct Scene {
    pub twins: GateTwins,
    pub reader_of: ReaderOf,
    pub garden: Place,
    pub cellar: Place,
    pub thread: Place,
    pub other: KeyHandle,
    pub reader_person: PersonId,
    pub other_person: PersonId,
    pub owner: PersonId,
    pub line: LineId,
    pub hidden_line: Option<LineId>,
    pub project: ProjectId,
    pub hidden_project: Option<ProjectId>,
    pub document: Result<EntityId, String>,
    pub room: Id,
    pub hidden_rosters: Vec<(&'static str, Id)>,
    pub hidden_document: Option<EntityId>,
    pub hidden_cap: bool,
    pub readable: Vec<RowKey>,
    pub hidden: Vec<(&'static str, RowKey)>,
    pub hidden_notes: Vec<&'static str>,
    /// Hidden acts Gate could not make and the reason for each.
    pub not_woven: Vec<String>,
    pub own_ask: AskId,
    pub hidden_ask: Option<AskId>,
    pub settled_ask: AskId,
    pub hidden_settled_ask: Option<AskId>,
    pub circle: CircleRef,
    pub reader_binding: BindingId,
    pub hidden_circle: CircleRef,
    pub hidden_binding: BindingId,
    pub hidden_expired_binding: BindingId,
    /// The Owner's first shared write following the hidden acts.
    pub write_after: crate::Asked,
}

/// State shared by the twins before any hidden acts.
pub struct Base {
    pub reader: KeyHandle,
    pub other: KeyHandle,
    pub reader_person: PersonId,
    pub other_person: PersonId,
    pub owner: PersonId,
    pub owners_device: KeyHandle,
    pub line: LineId,
    pub project: ProjectId,
    pub document: Result<EntityId, String>,
    pub readable: Vec<RowKey>,
    pub room: Id,
    pub own_ask: AskId,
    pub settled_ask: AskId,
    pub vault_id: Id,
    pub owner_grant: GrantId,
    pub circle: CircleRef,
    pub reader_binding: BindingId,
}

/// Even an empty contact document distinguishes a visible entity from an absent one.
fn document(origin: &str, mut act: impl FnMut(&Name, Vec<u8>) -> CallAnswer) -> Result<EntityId, String> {
    let kind = core_memory::KIND_CONTACT;
    let entity = EntityId::of(&[kind.as_str().as_bytes(), origin.as_bytes()]);
    let put = PutEntityInput { kind, origin: origin.as_bytes().to_vec(), label: "a neighbour".into(), fields: BTreeMap::new(), level: level::PRIVATE, written_from: Vec::new() };
    output(act(&memory_verbs::PUT_ENTITY, encode(&put))).map(|_| entity)
}

/// Settle an ask while retaining the row.
fn denied_erase(
    row: &RowKey,
    place: Place,
    mut act: impl FnMut(&Name, Vec<u8>, Place) -> CallAnswer,
) -> AskId {
    let erase = act(&memory_verbs::ERASE, encode(row), place);
    let CallAnswer::Held { held, .. } = erase else {
        panic!("the Owner's erase is held for his own confirm: {erase:?}")
    };
    let asks: Vec<checkin_verbs::OpenAskSeen> =
        done_as(act(&checkin_verbs::OPEN_ASKS, Vec::new(), vault_place()));
    let asked = asks
        .iter()
        .find(|a| a.ask == AskId::of(&[&held.0.to_stored(), &a.effect.to_stored()]))
        .expect("the Owner is shown the ask of his held erase");
    let deny = checkin_verbs::AnswerArgs {
        ask: asked.ask,
        reply: checkin_verbs::Reply::Deny,
        proof: checkin_verbs::ProofKind::ConfirmByHand,
        effect: asked.effect,
    };
    let settlement: Option<core_checkin::Settlement> =
        done_as(act(&checkin_verbs::ANSWER, encode(&deny), vault_place()));
    assert!(settlement.is_some(), "the Owner's answer settles the ask");
    asked.ask
}

fn cap_of(line: LineId, cap: i64) -> Vec<u8> {
    encode(&SlotValue { key: core_line::KEY_CAP, place: core_setting::SettingPlace::Item(line.0), value: Value::Int(cap) })
}

fn goal_spec_of(project: ProjectId) -> Vec<u8> {
    let axis = GoalAxisSpec {
        name: "harvest".into(),
        kind: GoalAxisKind::Primary,
        unit: None,
        target: None,
    };
    encode(&SetGoalSpecInput {
        project,
        spec: GoalSpecDraft {
            summary: "a fuller harvest".into(),
            why: None,
            axes: vec![axis],
            preferences: Vec::new(),
        },
        expected_revision: Some(0),
    })
}

/// A record of Memory's own kind. Its id comes from its kind and its origin.
pub fn record(text: &str, origin: &str, level: u8) -> PutRecordInput {
    PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    }
}

/// The power of every declared read verb: the reader's Grant names them all, so no read is refused for its power.
pub fn read_powers() -> BTreeSet<Name> {
    read_verbs().into_iter().map(|(_, decl)| decl.power).collect()
}

fn water_days_at(plot: &str, days: i64) -> setting_verbs::RowSlotValue {
    let at = setting_verbs::RowSlot { key: crate::plots::KEY_WATER_DAYS, kind: crate::plots::KIND_PLOT, row: crate::plots::plot_key(plot), person: None };
    setting_verbs::RowSlotValue { at, value: Value::Int(days) }
}

fn erase_ask(held: Vec<checkin_verbs::OwnHeldActSeen>) -> Option<AskId> {
    held.into_iter().find(|h| h.verb == memory_verbs::ERASE).map(|h| h.ask)
}

fn output(answer: CallAnswer) -> Result<Vec<u8>, String> {
    match answer {
        CallAnswer::Done { output, .. } => Ok(output),
        CallAnswer::Held { .. } => Err("the act was held".to_string()),
        CallAnswer::Refused { refusal, .. } => Err(format!("refused with {}: {}", refusal.word, refusal.why)),
    }
}

// Starter circles have vault-wide clauses that would widen OnePlace.
struct BenchCircle {
    label: &'static str,
    vault: Id,
    area: Place,
    roster: Id,
    grant: GrantId,
    subject: PersonId,
}

impl BenchCircle {
    fn bind<const N: usize>(
        self,
        bindings: [(&str, Option<u64>); N],
        mut act: impl FnMut(&Name, Vec<u8>) -> CallAnswer,
    ) -> (CircleRef, [BindingId; N]) {
        let record = core_setting::CircleRecord {
            vault: self.vault, area: self.area, personal: None, roster: self.roster,
        };
        let circle = CircleRef::from_place(record.place()).expect("a CircleRecord place is a Circle");
        let mut apply = |verb: &Name, name: &str, change| {
            let set = ChangeSet {
                change_set_id: id(&format!("{} {name}", self.label)),
                authored_under: Some(self.grant),
                change,
            };
            done(act(verb, encode(&set))).1
        };
        let make = Circle {
            id: circle, label: self.label.into(), reach: Reach::At(self.area),
            membership_envelope: BTreeSet::new(), restrictions: BTreeSet::new(),
            obligations: BTreeSet::new(),
        };
        let at = apply(&grant_verbs::CIRCLE, "circle change", Change::Circle(make)).at;
        let ids = bindings.map(|(name, lifetime)| {
            let membership = Membership {
                subject: Holder::person(self.subject), circle, pin: None,
                expires: lifetime.map(|ms| Moment(at.0 + ms)), timed_release: false,
            };
            let receipt = apply(&grant_verbs::BIND, name, Change::Bind(membership));
            BindingId::of(&[&receipt.acts[0].0.to_stored()])
        });
        (circle, ids)
    }
}

#[derive(Default)]
struct Hidden {
    rows: Vec<(&'static str, RowKey)>,
    failed: Vec<String>,
}

impl Hidden {
    fn attempt<T>(&mut self, what: &str, made: Result<T, String>) -> Option<T> {
        made.map_err(|why| self.failed.push(format!("{what}: {why}"))).ok()
    }

    fn read<T: DeserializeOwned>(&mut self, what: &str, answer: CallAnswer) -> Option<T> {
        match output(answer) {
            Ok(bytes) => Some(decode(&bytes)),
            failure => {
                self.failed.push(format!("{what}: {failure:?}"));
                None
            }
        }
    }

    fn row(&mut self, what: &'static str, made: Result<RowKey, String>) {
        if let Some(key) = self.attempt(what, made) {
            self.rows.push((what, key));
        }
    }
}

impl Scene {
    /// Set up the shared grants, content and open and settled asks through Gate.
    pub fn base(reader_of: ReaderOf, garden: Place, thread: Place) -> (Vault, Keystore, Base) {
        let mut base = Vault::make();
        let mut devices = Keystore::in_memory();
        let (reader, reader_key) = base.let_in(&mut devices, "fixture-reader");
        let (other, other_key) = base.let_in(&mut devices, "fixture-writer");
        let reach = match reader_of {
            ReaderOf::OnePlace => Reach::At(garden),
            ReaderOf::EveryWorld => Reach::Vault,
        };
        let owner = core_grant::HolderPerson::as_person(&base.give(reader, read_powers(), reach).actor).expect("the Owner is a person");
        if reader_of == ReaderOf::OnePlace {
            base.give(reader, [powers::READ].into(), Reach::At(Scene::own_world()));
        }
        base.give(other, [powers::READ, powers::WORK].into_iter().collect(), Reach::At(thread));
        base.never_asks(owner, other.0);
        let seeds = record("seeds for the garden", "first", level::PRIVATE);
        let bytes = output(base.owner(&memory_verbs::PUT_RECORD, encode(&seeds), garden))
            .unwrap_or_else(|why| panic!("the Owner's record in the garden: {why}"));
        let first: RowKey = decode(&bytes);
        let note = PutArgs { text: "buy seeds for the tomatoes".into() };
        done(base.owner(&proofs_test_client::verbs::PUT, encode(&note), garden));
        done(base.owner(&crate::plots::PUT, encode(&"garden bed"), garden));
        done(base.owner(&setting_verbs::SET_AT_ROW, encode(&water_days_at("garden bed", 5)), garden));
        base.tick_the_next_day();
        base.pick_this_machine_as_home();
        let line = base.open_line(owner, garden);
        let owners_device = base.enrol_device(&mut devices, owner);
        let project = base.start_project(&devices, &owners_device, owner, "beds", garden.world);
        let place = core_project::revision::place_of(project, garden.world);
        done(base.owner(&project_verbs::SET_GOAL_SPEC, goal_spec_of(project), place));
        done(base.owner(&setting_verbs::SET, cap_of(line, 100), vault_place()));
        let document = document("a contact of the garden", |verb, args| base.owner(verb, args, garden));
        let room_place = Scene::room_place(garden);
        let room = done_as(base.owner(&scope_verbs::MAKE_ROOM, encode(&Nothing), room_place));
        for who in [reader, other] {
            let add = RoomAdd { room, who: who.0, history: History::FromNow, role: None };
            done(base.owner(&scope_verbs::ADD_TO_ROOM, encode(&add), room_place));
        }

        // memory.read_erase already carries the ERASE power. No extra grant is required.
        let as_reader = Who::Device(reader_key);
        let erase = base.act(&devices, as_reader, &memory_verbs::ERASE, encode(&first), garden);
        assert!(matches!(erase, CallAnswer::Held { .. }),
            "the reader's erase of the garden record is held for an ask");
        let asks = base.act(&devices, as_reader, &checkin_verbs::OWN_HELD_ACTS, Vec::new(), garden);
        let own_ask = erase_ask(done_as(asks)).expect("the reader's held erase ask");
        let settled_ask = denied_erase(&first, garden, |verb, args, place| base.owner(verb, args, place));

        let shown: grant_verbs::Shown = done_as(base.owner(&grant_verbs::SHOW, Vec::new(), vault_place()));
        let owner_grant = shown.grants.iter()
            .find(|(g, s)| *s == GrantState::Standing && core_grant::judge::is_owner_grant(g))
            .expect("the Owner's standing Owner Grant").0.id;
        let vault_id = base.gate().open_report().expect("the vault reports how it stands")
            .vault.expect("the rooted vault has a vault id").0;
        let roster = done_as(base.owner(&scope_verbs::MAKE_ROOM, encode(&Nothing), garden));
        let bench = BenchCircle {
            label: "garden bench", vault: vault_id, area: garden, roster,
            grant: owner_grant, subject: reader,
        };
        let (circle, [reader_binding]) = bench.bind([("bind reader", None)],
            |verb, args| base.owner(verb, args, vault_place()));
        let state = Base {
            reader: reader_key, other: other_key, reader_person: reader, other_person: other,
            owner, owners_device, line, project, document, readable: vec![first], room,
            own_ask, settled_ask, vault_id, owner_grant, circle, reader_binding,
        };
        (base, devices, state)
    }

    /// The room and its private thread use distinct facets in the same garden.
    pub fn room_place(garden: Place) -> Place {
        Place { facet: Axis::One(id("the garden room's facet")), ..garden }
    }

    /// Both grants reach this place. The roster alone excludes the reader.
    pub fn private_thread_place(garden: Place) -> Place {
        Place { facet: Axis::One(id("a private thread's facet")), ..garden }
    }

    /// Item-slot reads require a whole world, even for a reader confined to one thread.
    pub fn own_world() -> Place {
        Place::whole_world(id("the reader's own world"))
    }

    /// Clearing the slot leaves its signed act without a row.
    pub fn cleared_item() -> Id {
        id("an item whose cap was cleared")
    }

    pub fn weave(reader_of: ReaderOf) -> Scene {
        let world = Place::whole_world(id("the home world"));
        let garden = Place { relationship: Axis::One(id("the garden's thread")), ..world };
        let thread = Place { relationship: Axis::One(id("another person's own thread")), ..world };
        let cellar = Place::whole_world(id("the cellar's world"));
        let (vault, devices, base) = Scene::base(reader_of, garden, thread);
        let mut twins = GateTwins::of(vault, devices, base.reader, garden);
        let owner = |verb: &Name, args, place| twins.hidden(Who::Owner, verb, args, place);
        let put = |who, text: &str, origin: &str, level, place| {
            let input = encode(&record(text, origin, level));
            output(twins.hidden(who, &memory_verbs::PUT_RECORD, input, place)).map(|bytes| decode(&bytes))
        };

        let mut hidden = Hidden::default();
        let mut hidden_notes = Vec::new();
        let mut hidden_line = None;
        let mut hidden_project = None;
        let mut hidden_document = None;
        let mut hidden_cap = false;
        let mut hidden_settled_ask = None;
        let mut hidden_rosters = Vec::new();
        let sealed = put(Who::Owner, "sealed seeds", "sealed", level::SEALED, garden);
        hidden.row("a sealed row in the garden", sealed);
        if reader_of == ReaderOf::OnePlace {
            let row = put(Who::Owner, "seeds kept in the cellar", "cellar", level::PRIVATE, cellar)
                .expect("the Owner's record in the cellar");
            hidden.rows.push(("a row at a place the reader's Grant does not reach", row.clone()));
            let text = "seeds another person saved";
            let written = put(Who::Device(base.other), text, "thread", level::PRIVATE, thread);
            hidden.row("a row of another reader's own thread, written by that reader", written);

            let plot = output(owner(&crate::plots::PUT, encode(&"cellar bed"), cellar)).and_then(|_| {
                let value = encode(&water_days_at("cellar bed", 9));
                output(owner(&setting_verbs::SET_AT_ROW, value, cellar))
            });
            hidden.row("a plot at a place the reader's Grant does not reach, with a Setting's value at it",
                plot.map(|_| crate::plots::plot_key("cellar bed")));
            let open = owner(&line_verbs::OPEN, encode(&line_spec(base.owner, cellar)), vault_place());
            hidden_line = hidden.read("a line at a place the reader's Grant does not reach", open);
            let start = twins.start_hidden_project(&base.owners_device, base.owner, "cellar shelves", cellar.world);
            hidden_project = hidden.attempt("a project of a world the reader's Grant does not reach", start);
            if let Some(project) = hidden_project {
                let place = core_project::revision::place_of(project, cellar.world);
                let set = owner(&project_verbs::SET_GOAL_SPEC, goal_spec_of(project), place);
                hidden.attempt("a goal spec on a project the reader's Grant does not reach", output(set));
            }
            if let Some(line) = hidden_line {
                let set = owner(&setting_verbs::SET, cap_of(line, 7), vault_place());
                hidden_cap = hidden.attempt("a cap at a line the reader's Grant does not reach", output(set)).is_some();
            }
            let clear = Slot {
                key: core_line::KEY_CAP,
                place: core_setting::SettingPlace::Item(Scene::cleared_item()),
            };
            done(owner(&setting_verbs::CLEAR, encode(&clear), vault_place()));
            if base.document.is_ok() {
                let contact = document("a contact of the cellar", |verb, args| owner(verb, args, cellar));
                hidden_document = hidden.attempt("a document at a place the reader's Grant does not reach", contact);
            }
            for (what, text, place) in [
                ("a note of the notes pack at a place the reader's Grant does not reach", "seeds noted in the cellar", cellar),
                ("a note of the notes pack in another reader's own thread", "seeds noted in the thread", thread),
            ] {
                let note = PutArgs { text: text.into() };
                let written = owner(&proofs_test_client::verbs::PUT, encode(&note), place);
                if hidden.attempt(what, output(written)).is_some() {
                    hidden_notes.push(what);
                }
            }
            hidden_settled_ask = Some(denied_erase(&row, cellar, owner));
        }

        let private = Scene::private_thread_place(garden);
        let start = owner(&scope_verbs::START_THREAD, encode(&base.room), private);
        if let Some(thread) = hidden.read("a private thread of the garden's room", start) {
            let member = ThreadAdd { thread, who: base.other_person.0, history: History::Full };
            let add = owner(&scope_verbs::ADD_TO_THREAD, encode(&member), private);
            if hidden.attempt("a member added to a private thread of the garden's room", output(add)).is_some() {
                hidden_rosters.push(("a private thread of the garden's room, a member added, the reader not in it", thread));
            }
        }
        let make = owner(&scope_verbs::MAKE_ROOM, encode(&Nothing), cellar);
        let roster = hidden.read("a room at the cellar", make)
            .expect("the cellar room was created in the woven twin");
        hidden_rosters.push(("a room at the cellar, the reader not in it", roster));
        hidden.failed.push(
            "a row at a band above the reader's floor: a Grant's sight is always band 3, the highest below sealed".into(),
        );
        hidden.failed.push("a row outside the reader's window: a Grant's sight is always every moment".into());

        let bench = BenchCircle {
            label: "cellar bench", vault: base.vault_id, area: cellar, roster,
            grant: base.owner_grant, subject: base.other_person,
        };
        // Expire one binding before the next shared write.
        let (hidden_circle, [hidden_binding, hidden_expired_binding]) = bench.bind(
            [("bind active", None), ("bind expired", Some(500))],
            |verb, args| owner(verb, args, vault_place()),
        );
        let second = record("more seeds for the garden", "second", level::PRIVATE);
        let write_after = twins.in_every_twin(Who::Owner, &memory_verbs::PUT_RECORD, encode(&second), garden);
        assert!(write_after.plain.applied && write_after.woven.applied, "the Owner's second record lands in every twin");
        let mut readable = base.readable;
        readable.push(decode(&write_after.plain.answer[b"applied:".len()..]));

        let mut hidden_ask = None;
        if let Some((_, sealed)) = hidden.rows.first() {
            match owner(&memory_verbs::ERASE, encode(sealed), garden) {
                CallAnswer::Held { .. } => {
                    let asks = owner(&checkin_verbs::OWN_HELD_ACTS, Vec::new(), vault_place());
                    hidden_ask = hidden.read("reading the Owner's held erase ask", asks).and_then(erase_ask);
                }
                CallAnswer::Refused { refusal, .. } => hidden.failed.push(format!(
                    "an erase of the sealed row, held for the Owner's confirm: refused with {}: {}",
                    refusal.word, refusal.why,
                )),
                CallAnswer::Done { .. } => {}
            }
        }
        for _ in 0..2 {
            twins.tick_every_twin();
        }
        for key in readable.iter().chain(hidden.rows.iter().map(|(_, key)| key)) {
            twins.ask_about(key.clone());
        }
        twins.ask_about(Scene::never_there());
        Scene {
            twins, reader_of, garden, cellar, thread, other: base.other,
            reader_person: base.reader_person, other_person: base.other_person, owner: base.owner,
            line: base.line, hidden_line, project: base.project, hidden_project,
            document: base.document, room: base.room, hidden_rosters, hidden_document, hidden_cap,
            readable, hidden: hidden.rows, hidden_notes, not_woven: hidden.failed,
            own_ask: base.own_ask, hidden_ask, settled_ask: base.settled_ask, hidden_settled_ask,
            circle: base.circle, reader_binding: base.reader_binding, hidden_circle,
            hidden_binding, hidden_expired_binding, write_after,
        }
    }

    pub fn never_there() -> RowKey {
        RowKey::by_id(core_pack_api::rows::memory::TABLE_RECORD, id("no row ever had this key"))
    }
}
