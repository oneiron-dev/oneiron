//! The one weave the tests of this crate read: a reader, rows the reader may read, and acts the reader may not
//! read woven into the second vault. Every row is written through a verb.

use crate::{GateTwins, Vault, Who, decode, encode, id, line_spec, read_verbs, vault_place};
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
use std::collections::{BTreeMap, BTreeSet};

/// Whose reads are compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReaderOf {
    /// A person whose Grant reaches one thread of one world, and who has a world of their own
    /// ([`Scene::own_world`]).
    OnePlace,
    /// A person who is no Owner, with the read power over the whole vault: every world, below the sealed band.
    EveryWorld,
}

/// The twins after the weave, and what was woven.
pub struct Scene {
    pub twins: GateTwins,
    pub reader_of: ReaderOf,
    /// The place the reader of one place reaches; the readable rows are here.
    pub garden: Place,
    /// A world the reader of one place does not reach.
    pub cellar: Place,
    /// Another person's own thread in the garden's world, outside the garden.
    pub thread: Place,
    /// Another person, who writes in that thread.
    pub other: KeyHandle,
    /// The persons who sign with the reader's key and with `other`.
    pub reader_person: PersonId,
    pub other_person: PersonId,
    /// The Owner, who pays the bench's lines.
    pub owner: PersonId,
    /// A line of credit at the garden, opened in every twin.
    pub line: LineId,
    /// A line at the cellar, opened in the woven twin only, when the reader's Grant does not reach the cellar.
    pub hidden_line: Option<LineId>,
    /// A project of the garden's world in the root project, started in every twin.
    pub project: ProjectId,
    /// A project of the cellar's world, started in the woven twin only, when the reader's Grant does not reach the cellar.
    pub hidden_project: Option<ProjectId>,
    /// An entity at the garden, written in every twin (`memory.read_document` is asked about it), or why the bench could not write it.
    pub document: Result<EntityId, String>,
    /// A room inside the garden, made in every twin, with the reader and the other person in it (`scope.read_roster`
    /// is asked about it).
    pub room: Id,
    /// The rosters only the woven twin holds, each with what hides it from the reader: a private thread of the room
    /// with a member added, the reader not in it, at a place inside the garden; and a room at the cellar.
    pub hidden_rosters: Vec<(&'static str, Id)>,
    /// An entity at the cellar, and a cap switched on at the hidden line (a value of a family
    /// key at one item): both in the woven twin only, when the reader's Grant does not reach the cellar.
    pub hidden_document: Option<EntityId>,
    pub hidden_cap: bool,
    /// The rows the reader may read.
    pub readable: Vec<RowKey>,
    /// The rows the reader may not read, each with what hides it.
    pub hidden: Vec<(&'static str, RowKey)>,
    /// The notes of the notes pack the reader may not read (a note's key is the pack's own; they are counted by
    /// the pack's digest).
    pub hidden_notes: Vec<&'static str>,
    /// The hidden acts this bench could not make through `call`, each with why.
    pub not_woven: Vec<String>,
    /// A held ask whose asker is the reader, opened in every twin (`checkin.own_ask` is asked about it).
    pub own_ask: AskId,
    /// The Owner's hidden erase ask in the woven twin only (`checkin.own_ask` is asked about it).
    pub hidden_ask: Option<AskId>,
    /// The Owner's settled ask at the garden, opened and denied in every twin (`checkin.settled_ask` is asked about it).
    pub settled_ask: AskId,
    /// The Owner's settled ask at the cellar, opened and denied in the woven twin only, when the reader's Grant does not
    /// reach the cellar (`checkin.settled_ask` is asked about it).
    pub hidden_settled_ask: Option<AskId>,
    /// A zero-power bench circle at the garden and the reader's standing binding to it, in every
    /// twin (`grant.badges` and `grant.preview` are asked about them).
    pub circle: CircleRef,
    pub reader_binding: BindingId,
    /// A hidden circle at the cellar and two bindings of `other_person` to it (one active, one
    /// expired after `write_after` and ticks), in the woven twin only.
    pub hidden_circle: CircleRef,
    pub hidden_binding: BindingId,
    pub hidden_expired_binding: BindingId,
    /// The write every twin made after the hidden acts: what its caller, the Owner, got back from each.
    pub write_after: crate::Asked,
}

/// What the base vault gives the weave: the keys of the two people let in, the Owner, the line, the project and the
/// rows the reader may read.
pub struct Base {
    pub reader: KeyHandle,
    pub other: KeyHandle,
    /// The persons who sign with `reader` and with `other`.
    pub reader_person: PersonId,
    pub other_person: PersonId,
    pub owner: PersonId,
    /// A key on a device of the Owner's own, which signs a project's birth.
    pub owners_device: KeyHandle,
    pub line: LineId,
    pub project: ProjectId,
    pub document: Result<EntityId, String>,
    pub readable: Vec<RowKey>,
    /// The garden's room, with the reader and the other person in it.
    pub room: Id,
    pub own_ask: AskId,
    pub settled_ask: AskId,
    pub vault_id: Id,
    pub owner_grant: GrantId,
    pub circle: CircleRef,
    pub reader_binding: BindingId,
}

/// An entity of Memory's contact kind, made by `act`; its id comes from its kind and its origin. No kind this build
/// declares holds a text document, so `memory.read_document` answers an empty text for an entity the reader is
/// shown and nothing for any other: the question still tells a shown entity from one that is not.
fn document(origin: &str, mut act: impl FnMut(&Name, Vec<u8>) -> CallAnswer) -> Result<EntityId, String> {
    let kind = core_memory::KIND_CONTACT;
    let entity = EntityId::of(&[kind.as_str().as_bytes(), origin.as_bytes()]);
    let put = PutEntityInput { kind, origin: origin.as_bytes().to_vec(), label: "a neighbour".into(), fields: BTreeMap::new(), level: level::PRIVATE, written_from: Vec::new() };
    landed(act(&memory_verbs::PUT_ENTITY, encode(&put))).map(|()| entity)
}

/// The ask of an erase the Owner denies himself, made by `act`: his erase of `row` at `place` is held for his own
/// confirm, and his answer to it is no. So the ask ends settled, and the row stays.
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
        crate::done_as(act(&checkin_verbs::OPEN_ASKS, Vec::new(), vault_place()));
    // An ask's id is made from the held act and the effect it asks about (`core_checkin::ask_id`).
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
        crate::done_as(act(&checkin_verbs::ANSWER, encode(&deny), vault_place()));
    assert!(settlement.is_some(), "the Owner's answer settles the ask");
    asked.ask
}

/// The cap of one line: a value of Line's family key at the line's own item, set at the vault's place.
fn cap_of(line: LineId, cap: i64) -> Vec<u8> {
    encode(&SlotValue { key: core_line::KEY_CAP, place: core_setting::SettingPlace::Item(line.0), value: Value::Int(cap) })
}

/// A goal spec of one primary axis for `project`, which has none yet: what `project.read_goal_spec`
/// answers about.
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

/// The input of `setting.set_at_row` for the plots pack's key at one plot.
fn water_days_at(plot: &str, days: i64) -> setting_verbs::RowSlotValue {
    let at = setting_verbs::RowSlot { key: crate::plots::KEY_WATER_DAYS, kind: crate::plots::KIND_PLOT, row: crate::plots::plot_key(plot), person: None };
    setting_verbs::RowSlotValue { at, value: core_pack_api::decls::setting::Value::Int(days) }
}

fn key_of(answer: CallAnswer) -> Result<RowKey, String> {
    match answer {
        CallAnswer::Done { output, .. } => Ok(decode(&output)),
        CallAnswer::Held { .. } => Err("the act was held".to_string()),
        CallAnswer::Refused { refusal, .. } => Err(format!("refused with {}: {}", refusal.word, refusal.why)),
    }
}

impl Scene {
    /// The vault every twin starts from, made through `call`: two people let in, their Grants, one record and one
    /// note in the garden. Gives the vault, the devices' keys, the reader's key and the other person's.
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
        // The other person's own writes in their thread land without an ask.
        base.never_asks(owner, other.0);
        let first = key_of(base.act(&devices, Who::Owner, &memory_verbs::PUT_RECORD, encode(&record("seeds for the garden", "first", level::PRIVATE)), garden))
            .unwrap_or_else(|why| panic!("the Owner's record in the garden: {why}"));
        crate::done(base.act(&devices, Who::Owner, &proofs_test_client::verbs::PUT, encode(&PutArgs { text: "buy seeds for the tomatoes".into() }), garden));
        // A plot in the garden with a value of the plots pack's key set at it: what `setting.read_at_row` answers about.
        crate::done(base.act(&devices, Who::Owner, &crate::plots::PUT, encode(&"garden bed".to_string()), garden));
        crate::done(base.act(&devices, Who::Owner, &setting_verbs::SET_AT_ROW, encode(&water_days_at("garden bed", 5)), garden));
        // The notes pack's job fired at the first tick after the install and found no note; its next firing, a day
        // later, counts the notes of each day and place.
        base.tick_the_next_day();
        // A line at the garden and a project of the garden's world: what `line.read` and the project reads answer about.
        base.pick_this_machine_as_home();
        let line = base.open_line(owner, garden);
        let owners_device = base.enrol_device(&mut devices, owner);
        let project = base.start_project(&devices, &owners_device, owner, "beds", garden.world);
        // The project's goal spec, in every twin: `project.read_goal_spec` answers about it. It is set at the
        // project's own place: the Gate edits a project only at a place that holds it.
        crate::done(base.act(
            &devices,
            Who::Owner,
            &project_verbs::SET_GOAL_SPEC,
            goal_spec_of(project),
            core_project::revision::place_of(project, garden.world),
        ));
        // A cap at the garden's line and an entity in the garden: what the two item reads of Setting and
        // `memory.read_document` answer about.
        crate::done(base.act(&devices, Who::Owner, &setting_verbs::SET, cap_of(line, 100), vault_place()));
        let document = document("a contact of the garden", |verb, args| base.act(&devices, Who::Owner, verb, args, garden));
        // A room inside the garden with the reader and the other person in it: what `scope.read_roster` answers about.
        let room_place = Scene::room_place(garden);
        let room: Id = crate::done_as(base.act(&devices, Who::Owner, &scope_verbs::MAKE_ROOM, encode(&Nothing), room_place));
        for who in [reader, other] {
            crate::done(base.act(&devices, Who::Owner, &scope_verbs::ADD_TO_ROOM, encode(&RoomAdd { room, who: who.0, history: History::FromNow, role: None }), room_place));
        }
        // One held ask whose asker is the reader, present in every twin (`checkin.own_ask` answers about it).
        // `read_powers()` already includes `powers::ERASE` (from `memory.read_erase`), so `reader`'s standing powers stay unchanged.
        assert!(
            matches!(
                base.act(&devices, Who::Device(reader_key), &memory_verbs::ERASE, encode(&first), garden),
                CallAnswer::Held { .. }
            ),
            "the reader's erase of the garden record is held for an ask"
        );
        let held: Vec<checkin_verbs::OwnHeldActSeen> = crate::done_as(base.act(
            &devices,
            Who::Device(reader_key),
            &checkin_verbs::OWN_HELD_ACTS,
            Vec::new(),
            garden,
        ));
        let own_ask = held
            .into_iter()
            .find(|h| h.verb == memory_verbs::ERASE)
            .expect("the reader's held erase ask")
            .ask;
        // One settled ask at the garden, present in every twin (`checkin.settled_ask` answers about it). The record
        // stays, and the reader's own ask about it still waits.
        let settled_ask = denied_erase(&first, garden, |verb, args, place| {
            base.act(&devices, Who::Owner, verb, args, place)
        });
        // A zero-power bench circle at the garden and the reader's standing binding to it, present
        // in every twin. Never bind to a starter circle, whose Vault clauses widen `OnePlace`.
        let shown: grant_verbs::Shown = crate::done_as(base.act(
            &devices,
            Who::Owner,
            &grant_verbs::SHOW,
            Vec::new(),
            vault_place(),
        ));
        let owner_grant = shown
            .grants
            .iter()
            .find(|(g, s)| *s == GrantState::Standing && core_grant::judge::is_owner_grant(g))
            .expect("the Owner's standing Owner Grant")
            .0
            .id;
        let vault_id = base
            .gate()
            .open_report()
            .expect("the vault reports how it stands")
            .vault
            .expect("the rooted vault has a vault id")
            .0;
        let garden_bench_room: Id = crate::done_as(base.act(
            &devices,
            Who::Owner,
            &scope_verbs::MAKE_ROOM,
            encode(&Nothing),
            garden,
        ));
        let circle = CircleRef::from_place(
            core_setting::CircleRecord {
                vault: vault_id,
                area: garden,
                personal: None,
                roster: garden_bench_room,
            }
            .place(),
        )
        .expect("a CircleRecord place is a Circle");
        let make_circle = ChangeSet {
            change_set_id: id("garden bench circle change"),
            authored_under: Some(owner_grant),
            change: Change::Circle(Circle {
                id: circle,
                label: "garden bench".into(),
                reach: Reach::At(garden),
                membership_envelope: BTreeSet::new(),
                restrictions: BTreeSet::new(),
                obligations: BTreeSet::new(),
            }),
        };
        crate::done(base.act(
            &devices,
            Who::Owner,
            &grant_verbs::CIRCLE,
            encode(&make_circle),
            vault_place(),
        ));
        let bind_reader = ChangeSet {
            change_set_id: id("garden bench bind reader"),
            authored_under: Some(owner_grant),
            change: Change::Bind(Membership {
                subject: Holder::person(reader),
                circle,
                pin: None,
                expires: None,
                timed_release: false,
            }),
        };
        let (_, bind_receipt) = crate::done(base.act(
            &devices,
            Who::Owner,
            &grant_verbs::BIND,
            encode(&bind_reader),
            vault_place(),
        ));
        let reader_binding = BindingId::of(&[&bind_receipt.acts[0].0.to_stored()]);
        (
            base,
            devices,
            Base {
                reader: reader_key,
                other: other_key,
                reader_person: reader,
                other_person: other,
                owner,
                owners_device,
                line,
                project,
                document,
                readable: vec![first],
                room,
                own_ask,
                settled_ask,
                vault_id,
                owner_grant,
                circle,
                reader_binding,
            },
        )
    }

    /// The garden's room: a place inside the garden, on the facet axis, so that a thread of the room can have a place
    /// of its own inside the garden too (Scope's start: a thread shares no row with its room).
    pub fn room_place(garden: Place) -> Place {
        Place { facet: Axis::One(id("the garden room's facet")), ..garden }
    }

    /// A private thread's place inside the garden, apart from the room's: the reader of one place reaches it, and
    /// only the thread's own roster keeps the reader out.
    pub fn private_thread_place(garden: Place) -> Place {
        Place { facet: Axis::One(id("a private thread's facet")), ..garden }
    }

    /// A whole world that every reader reaches and nothing of the bench lies in. A slot of the
    /// vault's own level, an item's too, is read at a whole world or refused for the place, and the
    /// reader of one place reaches no other whole world.
    pub fn own_world() -> Place {
        Place::whole_world(id("the reader's own world"))
    }

    /// An item whose cap the Owner cleared, in the woven twin of the reader of one place only: the
    /// signed act of its slot stands, and no row does.
    pub fn cleared_item() -> Id {
        id("an item whose cap was cleared")
    }

    /// The scene: the base, copied into its twins, then the hidden acts woven into the second.
    pub fn weave(reader_of: ReaderOf) -> Scene {
        let world = id("the home world");
        // Two threads of one world, apart from each other: places on the relationship axis (a place of a project
        // needs the project's own record first; the bench makes none).
        let garden = Place { world, facet: Axis::Whole, relationship: Axis::One(id("the garden's thread")), project: Axis::Whole };
        let thread = Place { world, facet: Axis::Whole, relationship: Axis::One(id("another person's own thread")), project: Axis::Whole };
        let cellar = Place::whole_world(id("the cellar's world"));
        let (
            base,
            devices,
            Base {
                reader,
                other,
                reader_person,
                other_person,
                owner,
                owners_device,
                line,
                project,
                document: page,
                mut readable,
                room,
                own_ask,
                settled_ask,
                vault_id,
                owner_grant,
                circle,
                reader_binding,
            },
        ) = Scene::base(reader_of, garden, thread);
        let twins = GateTwins::of(base, devices, reader, garden);
        let put = |who: Who, text: &str, origin: &str, band: u8, place: Place| key_of(twins.hidden(who, &memory_verbs::PUT_RECORD, encode(&record(text, origin, band)), place));

        let mut hidden = Vec::new();
        let mut hidden_notes = Vec::new();
        let mut not_woven = Vec::new();
        let mut hidden_line = None;
        let mut hidden_project = None;
        let mut hidden_document = None;
        let mut hidden_cap = false;
        let mut hidden_settled_ask = None;
        let mut hidden_rosters = Vec::new();
        let mut woven = |what: &'static str, made: Result<RowKey, String>| match made {
            Ok(key) => hidden.push((what, key)),
            Err(why) => not_woven.push(format!("{what}: {why}")),
        };
        // A sealed row is sealed from everyone but the Owner: hidden from both readers.
        woven("a sealed row in the garden", put(Who::Owner, "sealed seeds", "sealed", level::SEALED, garden));
        if reader_of == ReaderOf::OnePlace {
            let in_the_cellar = put(
                Who::Owner,
                "seeds kept in the cellar",
                "cellar",
                level::PRIVATE,
                cellar,
            );
            woven(
                "a row at a place the reader's Grant does not reach",
                in_the_cellar.clone(),
            );
            // That reader's own write; were it held or refused, the Owner writes the row there.
            let own = put(Who::Device(other), "seeds another person saved", "thread", level::PRIVATE, thread);
            let held = own.is_err();
            woven("a row of another reader's own thread, written by that reader", own);
            if held {
                woven("a row in another reader's own thread, written by the Owner", put(Who::Owner, "seeds another person saved", "thread, by the Owner", level::PRIVATE, thread));
            }
            // A plot at a place the reader's Grant does not reach, with a value set at it.
            let plot = landed(twins.hidden(Who::Owner, &crate::plots::PUT, encode(&"cellar bed".to_string()), cellar));
            let set = plot.and_then(|()| landed(twins.hidden(Who::Owner, &setting_verbs::SET_AT_ROW, encode(&water_days_at("cellar bed", 9)), cellar)));
            woven("a plot at a place the reader's Grant does not reach, with a Setting's value at it", set.map(|()| crate::plots::plot_key("cellar bed")));
            // A line is no row of Memory: `line.read` is asked about its id.
            match twins.hidden(Who::Owner, &line_verbs::OPEN, encode(&line_spec(owner, cellar)), vault_place()) {
                CallAnswer::Done { output, .. } => hidden_line = Some(decode(&output)),
                other => not_woven.push(format!("a line at a place the reader's Grant does not reach: {:?}", landed(other))),
            }
            // A project is no row of Memory either: the project reads are asked about its id.
            match twins.start_hidden_project(&owners_device, owner, "cellar shelves", cellar.world) {
                Ok(project) => {
                    hidden_project = Some(project);
                    // Its goal spec, set at its own place and in the woven twin only: the reader is told of none.
                    let set = twins.hidden(
                        Who::Owner,
                        &project_verbs::SET_GOAL_SPEC,
                        goal_spec_of(project),
                        core_project::revision::place_of(project, cellar.world),
                    );
                    if let Err(why) = landed(set) {
                        not_woven.push(format!(
                            "a goal spec on a project the reader's Grant does not reach: {why}"
                        ));
                    }
                }
                Err(why) => not_woven.push(format!("a project of a world the reader's Grant does not reach: {why}")),
            }
            // A value of a family key at an item the reader's Grant does not reach: the hidden line's cap.
            if let Some(line) = hidden_line {
                match landed(twins.hidden(Who::Owner, &setting_verbs::SET, cap_of(line, 7), vault_place())) {
                    Ok(()) => hidden_cap = true,
                    Err(why) => not_woven.push(format!("a cap at a line the reader's Grant does not reach: {why}")),
                }
            }
            // A cap cleared at another item the reader's Grant does not reach: a signed act of the
            // slot that leaves no row.
            let clear = encode(&Slot {
                key: core_line::KEY_CAP,
                place: core_setting::SettingPlace::Item(Scene::cleared_item()),
            });
            crate::done(twins.hidden(Who::Owner, &setting_verbs::CLEAR, clear, vault_place()));
            // A document is asked for by its entity's id.
            if page.is_ok() {
                match document("a contact of the cellar", |verb, args| twins.hidden(Who::Owner, verb, args, cellar)) {
                    Ok(entity) => hidden_document = Some(entity),
                    Err(why) => not_woven.push(format!("a document at a place the reader's Grant does not reach: {why}")),
                }
            }
            for (what, text, place) in [
                ("a note of the notes pack at a place the reader's Grant does not reach", "seeds noted in the cellar", cellar),
                ("a note of the notes pack in another reader's own thread", "seeds noted in the thread", thread),
            ] {
                match landed(twins.hidden(Who::Owner, &proofs_test_client::verbs::PUT, encode(&PutArgs { text: text.into() }), place)) {
                    Ok(()) => hidden_notes.push(what),
                    Err(why) => not_woven.push(format!("{what}: {why}")),
                }
            }
            // An ask settled at a place the reader's Grant does not reach: the garden's settled ask again, about the
            // cellar's row. The reader of every world may read it there, so it is hidden from this reader alone.
            let row = in_the_cellar.expect("the Owner's record in the cellar");
            hidden_settled_ask = Some(denied_erase(&row, cellar, |verb, args, place| {
                twins.hidden(Who::Owner, verb, args, place)
            }));
        }
        // Rosters the reader is not in, for both readers: a private thread of the garden's room, inside the garden,
        // with the other person added to it; and a room at the cellar (out of the reader of one place's reach too).
        let in_thread = Scene::private_thread_place(garden);
        match twins.hidden(Who::Owner, &scope_verbs::START_THREAD, encode(&room), in_thread) {
            CallAnswer::Done { output, .. } => {
                let thread: Id = decode(&output);
                let add = ThreadAdd { thread, who: other_person.0, history: History::Full };
                match landed(twins.hidden(Who::Owner, &scope_verbs::ADD_TO_THREAD, encode(&add), in_thread)) {
                    Ok(()) => hidden_rosters.push(("a private thread of the garden's room, a member added, the reader not in it", thread)),
                    Err(why) => not_woven.push(format!("a member added to a private thread of the garden's room: {why}")),
                }
            }
            other => not_woven.push(format!("a private thread of the garden's room: {:?}", landed(other))),
        }
        let mut cellar_room = None;
        match twins.hidden(Who::Owner, &scope_verbs::MAKE_ROOM, encode(&Nothing), cellar) {
            CallAnswer::Done { output, .. } => {
                let room_id: Id = decode(&output);
                cellar_room = Some(room_id);
                hidden_rosters.push(("a room at the cellar, the reader not in it", room_id));
            }
            other => not_woven.push(format!("a room at the cellar: {:?}", landed(other))),
        }
        // A Grant's sight is every moment up to band 3 (`core-gate-read`, `judge.rs`, where a Grant's reach becomes
        // a `Sight`): below the sealed band no band and no window hides a row from a holder at its place.
        not_woven.push("a row at a band above the reader's floor: a Grant's sight is always band 3, the highest below sealed".to_string());
        not_woven.push("a row outside the reader's window: a Grant's sight is always every moment".to_string());

        // A hidden circle at the cellar and two hidden bindings of `other_person` to it (one
        // active, one expiring before `write_after` and ticks), in the woven twin only.
        let cellar_room = cellar_room.expect("the cellar room was created in the woven twin");
        let hidden_circle = CircleRef::from_place(
            core_setting::CircleRecord {
                vault: vault_id,
                area: cellar,
                personal: None,
                roster: cellar_room,
            }
            .place(),
        )
        .expect("a CircleRecord place is a Circle");
        let make_hidden_circle = ChangeSet {
            change_set_id: id("cellar bench circle change"),
            authored_under: Some(owner_grant),
            change: Change::Circle(Circle {
                id: hidden_circle,
                label: "cellar bench".into(),
                reach: Reach::At(cellar),
                membership_envelope: BTreeSet::new(),
                restrictions: BTreeSet::new(),
                obligations: BTreeSet::new(),
            }),
        };
        let (_, circle_receipt) = crate::done(twins.hidden(
            Who::Owner,
            &grant_verbs::CIRCLE,
            encode(&make_hidden_circle),
            vault_place(),
        ));
        let circle_at = circle_receipt.at.0;
        let bind_hidden = |change_set: &str, expires: Option<Moment>| {
            let set = ChangeSet {
                change_set_id: id(change_set),
                authored_under: Some(owner_grant),
                change: Change::Bind(Membership {
                    subject: Holder::person(other_person),
                    circle: hidden_circle,
                    pin: None,
                    expires,
                    timed_release: false,
                }),
            };
            let (_, receipt) = crate::done(twins.hidden(
                Who::Owner,
                &grant_verbs::BIND,
                encode(&set),
                vault_place(),
            ));
            BindingId::of(&[&receipt.acts[0].0.to_stored()])
        };
        let hidden_binding = bind_hidden("cellar bench bind active", None);
        let hidden_expired_binding =
            bind_hidden("cellar bench bind expired", Some(Moment(circle_at + 500)));

        // The write every twin makes after the hidden acts: in the woven twin its commit number is higher.
        let write_after = twins.in_every_twin(Who::Owner, &memory_verbs::PUT_RECORD, encode(&record("more seeds for the garden", "second", level::PRIVATE)), garden);
        assert!(write_after.plain.applied && write_after.woven.applied, "the Owner's second record lands in every twin");
        readable.push(decode(&write_after.plain.answer[b"applied:".len()..]));

        // An Owner's erase is held for his own confirm: a held act and an open ask about a row the reader may not read.
        let mut hidden_ask = None;
        if let Some((_, sealed)) = hidden.first().cloned() {
            match twins.hidden(Who::Owner, &memory_verbs::ERASE, encode(&sealed), garden) {
                CallAnswer::Held { .. } => {
                    match twins.hidden(Who::Owner, &checkin_verbs::OWN_HELD_ACTS, Vec::new(), vault_place()) {
                        CallAnswer::Done { output, .. } => {
                            let held: Vec<checkin_verbs::OwnHeldActSeen> = decode(&output);
                            hidden_ask = held.into_iter().find(|h| h.verb == memory_verbs::ERASE).map(|h| h.ask);
                        }
                        other => not_woven.push(format!("reading the Owner's held erase ask: {:?}", landed(other))),
                    }
                }
                CallAnswer::Refused { refusal, .. } => {
                    not_woven.push(format!("an erase of the sealed row, held for the Owner's confirm: refused with {}: {}", refusal.word, refusal.why));
                }
                CallAnswer::Done { .. } => {}
            }
        }
        for _ in 0..2 {
            twins.tick_every_twin();
        }
        let mut scene = Scene {
            twins,
            reader_of,
            garden,
            cellar,
            thread,
            other,
            reader_person,
            other_person,
            owner,
            line,
            hidden_line,
            project,
            hidden_project,
            document: page,
            room,
            hidden_rosters,
            hidden_document,
            hidden_cap,
            readable,
            hidden,
            hidden_notes,
            not_woven,
            own_ask,
            hidden_ask,
            settled_ask,
            hidden_settled_ask,
            circle,
            reader_binding,
            hidden_circle,
            hidden_binding,
            hidden_expired_binding,
            write_after,
        };
        let keys: Vec<RowKey> = scene.readable.iter().chain(scene.hidden.iter().map(|(_, key)| key)).cloned().collect();
        for key in keys {
            scene.twins.ask_about(key);
        }
        scene.twins.ask_about(Scene::never_there());
        scene
    }

    /// A key no row ever had.
    pub fn never_there() -> RowKey {
        RowKey::by_id(core_pack_api::rows::memory::TABLE_RECORD, id("no row ever had this key"))
    }
}

fn landed(answer: CallAnswer) -> Result<(), String> {
    match answer {
        CallAnswer::Done { .. } => Ok(()),
        CallAnswer::Held { .. } => Err("the act was held".to_string()),
        CallAnswer::Refused { refusal, .. } => Err(format!("refused with {}: {}", refusal.word, refusal.why)),
    }
}
