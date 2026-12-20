//! End-to-end tests for `m3-relay-seat-reads-only-his-mail`:
//! `talk.relay.bind` and `talk.relay.read` under one expiring, role-less Delegate Grant.

use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember,
};
use core_gate::core_body::part_a::setting::SET as SETTING_SET;
use core_gate::core_body::part_b::checkin as checkin_verbs;
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::core_body::part_b::vault as vault_verbs;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{EndChoice, Give, GrantKind, Holder, Reach, roles};
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value};
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_pack_api::rows::store::{DocumentForm, KindDecl, ReaderRule, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version, read_input,
};
use core_secret::KeyHandle;
use pack_talk::forms::{
    Addressed, AskAgain, AskAgainArgs, AskHow, CarryArgs, End, PartArgs, PlaceAsksArgs, PostArgs,
    Posted, ReadRoomArgs, ReadTurnArgs, RelayBindArgs, RelayBound, RelayMailItem, RelayMailKind,
    RelayMailPage, RelayReadArgs, TurnPlacing, TurnRead, WakeArgs, WakeLine,
};
use pack_talk::{body, declaration, effects, keys, kinds, powers, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done, refused, refused_with_receipt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const TEST: Purpose = Purpose::new("talk.m3_relay_seat_reads_only_his_mail");
const RELAY_DENIED: &str = "relay.denied";
const RELAY_SAY: Name = Name::new("talk.relay.say");
const RELAY_PRESS: Name = Name::new("talk.relay.press");
const RELAY_STOP: Name = Name::new("notes.relay_stop");

const NOTES_PACK: Name = Name::new("notes");
const NOTES_NOTE: Name = Name::new("notes.note");
const NOTES_PRIVATE: Name = Name::new("notes.private_note");
const NOTES_CREATE: Name = Name::new("notes.create");
const NOTES_EFFECT: Name = Name::new("notes.rows");

const TASKS_PACK: Name = Name::new("tasks");
const TASKS_LIST: Name = Name::new("tasks.list");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CreateNoteArgs {
    title: String,
    text: String,
    tags: Vec<String>,
    writer_only: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct CreatedNote {
    note: Id,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct TakeBackArgs {
    grant: Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum ModeChangeWire {
    Put(ModeRowWire),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ModeRowWire {
    id: Id,
    about: SubjectWire,
    at: Reach,
    whom: WhomWire,
    mode: ModeWire,
    author: AuthorWire,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum SubjectWire {
    Class(Name),
    Effect(Name),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum WhomWire {
    Everyone,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum ModeWire {
    NeverAsk,
    AskWhenUnsure,
    AlwaysAsk,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum AuthorWire {
    PolicyHolder(Id),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum ReplyWire {
    ApproveOnce,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum ProofKindWire {
    ConfirmByHand,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct AnswerArgsWire {
    ask: Id,
    reply: ReplyWire,
    proof: ProofKindWire,
    effect: Id,
}

fn notes_decl() -> Declaration {
    let mut d = Declaration::new(NOTES_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut note = KindDecl::new(
        NOTES_NOTE,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    note.indexed.words = true;
    let private_note = KindDecl::new(
        NOTES_PRIVATE,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .read_by(ReaderRule::Holders);
    d.kinds = vec![note, private_note];
    d.effects = vec![EffectDecl {
        name: NOTES_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        NOTES_CREATE,
        Name::new("notes.form.create"),
        Name::new("notes.form.created"),
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[NOTES_EFFECT],
    )];
    d.words.role_presets = vec![RolePreset {
        role: roles::MEMBER,
        powers: vec![NOTES_CREATE],
    }];
    d
}

struct NotesFixtureBody {
    decl: Declaration,
}

impl CompiledBody for NotesFixtureBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .decl
            .verbs
            .iter()
            .find(|v| v.name == *name)
            .ok_or_else(|| Refusal::new(Name::new("notes.no_verb"), "unknown"))?;
        let frame = read_input(verb, &cx.place, input)?;
        let args: CreateNoteArgs = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(Name::new("notes.bad_input"), "bad args"))?;
        let kind_name = if args.writer_only {
            NOTES_PRIVATE
        } else {
            NOTES_NOTE
        };
        let kind = self
            .decl
            .kinds
            .iter()
            .find(|k| k.name == kind_name)
            .expect("kind");
        let mut fields = BTreeMap::new();
        fields.insert("kind".into(), "observation".into());
        fields.insert("tags".into(), args.tags.join("\n"));
        let new = NewEntity {
            origin: [b"act/".as_slice(), &cx.act.to_stored()].concat(),
            place: cx.place,
            label: args.title,
            fields,
            level: level::PRIVATE,
            document: Some(args.text),
            source: Source::Observed,
            written_from: Vec::new(),
        };
        let writer = core
            .memory()
            .writer()
            .unwrap_or(core_pack_api::rows::memory::Writer {
                id: cx.actor.id,
                class: core_pack_api::rows::memory::WriterClass::Outside,
            });
        let wcx = core_pack_api::rows::memory::WriteContext { writer, at: cx.at };
        let (EntityId(note), batch) = core.memory().put_entity(view, kind, &wcx, new)?;
        Ok(Answer {
            output: postcard::to_allocvec(&CreatedNote { note }).expect("encode"),
            batch,
            ..Answer::default()
        })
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

fn tasks_decl() -> Declaration {
    let mut d = Declaration::new(TASKS_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(
        TASKS_LIST,
        Name::new("tasks.form.nothing"),
        Name::new("tasks.form.nothing"),
    )];
    d
}

struct TasksFixtureBody {
    decl: Declaration,
}

impl CompiledBody for TasksFixtureBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer {
            output: postcard::to_allocvec(&()).expect("encode"),
            ..Answer::default()
        })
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

fn place_world(tag: &[u8]) -> Place {
    Place::whole_world(Id::of(TEST, &[tag]))
}

fn place_child(world_tag: &[u8], facet_tag: &[u8]) -> Place {
    Place {
        world: Id::of(TEST, &[world_tag]),
        facet: Axis::One(Id::of(TEST, &[facet_tag])),
        relationship: Axis::Whole,
        project: Axis::Whole,
    }
}

fn frame_at<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).expect("encode"),
        ..ActInput::default()
    }
}

fn frame_plain<T: Serialize>(args: &T) -> ActInput {
    ActInput {
        args: postcard::to_allocvec(args).expect("encode"),
        ..ActInput::default()
    }
}

fn owner_frame_call<T: Serialize>(
    vault: &mut Vault,
    verb: Name,
    args: &T,
    place: Place,
) -> (Vec<u8>, Receipt) {
    done(
        vault.owner_frame(verb.clone(), frame_at(args, place), place),
        &verb,
    )
}

fn make_room(vault: &mut Vault, place: Place) -> Id {
    let (out, _) = owner_frame_call(vault, MAKE_ROOM, &Nothing, place);
    decode(&out)
}

fn add_member(vault: &mut Vault, room: Id, place: Place, who: Id) {
    let add = RoomAdd {
        room,
        who,
        history: History::Full,
        role: None,
    };
    owner_frame_call(vault, ADD_TO_ROOM, &add, place);
}

fn remove_member(vault: &mut Vault, room: Id, place: Place, who: Id) {
    owner_frame_call(vault, REMOVE_FROM_ROOM, &RoomMember { room, who }, place);
}

fn name_agent(vault: &mut Vault, who: Id) {
    let machine = vault.host().gate().machine();
    let named = (who, machine, None::<Id>);
    let answer = vault.owner_answer(NAME_AGENT, &named, core_vault::log::log_place());
    vault.done_or_confirmed(answer, &NAME_AGENT);
}

fn make_agent(vault: &mut Vault, label: &str, member_at: Option<Place>) -> LetIn {
    let agent = vault.let_in_agent(label, member_at);
    name_agent(vault, agent.person.0);
    agent
}

fn make_second_owner(vault: &mut Vault, label: &str) -> LetIn {
    let second = vault.let_in(label, None);
    let log_place = core_vault::log::log_place();
    let make = vault.owner_answer(
        grant_verbs::MAKE_OWNER,
        &Holder::person(second.person),
        log_place,
    );
    vault.done_or_confirmed(make, &grant_verbs::MAKE_OWNER);
    second
}

fn give_grant(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    holder: Holder,
    role: Option<Name>,
    powers_list: &[Name],
    reach: Reach,
    kind: GrantKind,
) -> Id {
    let log_place = core_vault::log::log_place();
    let give = Give::new(
        holder,
        role,
        powers_list.iter().cloned().collect::<BTreeSet<_>>(),
        reach,
        kind,
    );
    let answer = vault.call(who, grant_verbs::GIVE, frame_plain(&give), log_place);
    let receipt = match answer {
        CallAnswer::Done { receipt, .. } => receipt,
        CallAnswer::Held { held, receipt } => {
            vault.answer_the_ask_of(held);
            let receipts = vault.ticks(8);
            receipts
                .into_iter()
                .find(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied)
                .expect("grant.give applied after confirm")
        }
        other => panic!("unexpected grant.give answer: {other:?}"),
    };
    receipt
        .changed
        .iter()
        .find(|k| k.table.as_str() == "grant.grant")
        .and_then(|k| Id::from_stored(&k.key))
        .expect("grant.grant row in receipt.changed")
}

fn take_back_grant(vault: &mut Vault, grant: Id) {
    let log_place = core_vault::log::log_place();
    let ans = vault.owner_answer(grant_verbs::TAKE_BACK, &TakeBackArgs { grant }, log_place);
    vault.done_or_confirmed(ans, &grant_verbs::TAKE_BACK);
}

fn current_head(vault: &mut Vault, room: Id, place: Place) -> Option<Id> {
    let args = ReadRoomArgs {
        room,
        after: None,
        rows: Some(1),
        order: None,
        limit: None,
    };
    let (out, _) = done(
        vault.call(None, verbs::READ_ROOM, frame_plain(&args), place),
        &verbs::READ_ROOM,
    );
    let page: pack_talk::forms::RoomPage = decode(&out);
    page.head
}

fn post_turn(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    place: Place,
    mut placing: TurnPlacing,
    text: &str,
    end: End,
    lvl: Option<u8>,
) -> Posted {
    if placing.head.is_none() && placing.thread.is_none() {
        placing.head = current_head(vault, placing.room, place);
    }
    let args = PostArgs {
        placing,
        parts: vec![PartArgs {
            text: text.into(),
            quote: None,
        }],
        end,
        level: lvl,
    };
    let (out, _) = done(
        vault.call(who, verbs::TURN_POST, frame_at(&args, place), place),
        &verbs::TURN_POST,
    );
    decode(&out)
}

fn create_note(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    place: Place,
    title: &str,
    text: &str,
    tags: &[&str],
    writer_only: bool,
) -> Id {
    let args = CreateNoteArgs {
        title: title.into(),
        text: text.into(),
        tags: tags.iter().map(|s| (*s).to_string()).collect(),
        writer_only,
    };
    let (out, _) = done(
        vault.call(who, NOTES_CREATE, frame_plain(&args), place),
        &NOTES_CREATE,
    );
    decode::<CreatedNote>(&out).note
}

fn bind_relay(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    place: Place,
    grant: Id,
    room: Id,
    lead: Id,
    route: &str,
) -> CallAnswer {
    let args = RelayBindArgs {
        grant,
        room,
        lead,
        route: route.into(),
    };
    vault.call(who, verbs::RELAY_BIND, frame_at(&args, place), place)
}

fn read_relay(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    place: Place,
    binding: Id,
    room: Id,
    after: Option<String>,
    page: Option<String>,
    rows: Option<u32>,
) -> CallAnswer {
    let args = RelayReadArgs {
        binding,
        room,
        after,
        page,
        rows,
    };
    vault.call(who, verbs::RELAY_READ, frame_plain(&args), place)
}

fn assert_relay_denied_shape(answer: CallAnswer, expected_shape: &(Name, String)) {
    let (refusal, receipt) = refused_with_receipt(answer);
    assert_eq!(refusal.word.as_str(), RELAY_DENIED);
    assert!(!refusal.why.is_empty());
    assert_eq!(
        (&refusal.word, &refusal.why),
        (&expected_shape.0, &expected_shape.1),
        "refusal shape must match unknown-target shape"
    );
    if let Some(r) = receipt {
        assert!(
            r.changed.is_empty(),
            "refusal must not change rows: {:?}",
            r.changed
        );
    }
}

fn assert_read_mutated_no_talk_or_memory(receipt: &Receipt) {
    assert!(
        receipt.changed.iter().all(|k| {
            !k.table.as_str().starts_with("talk.") && !k.table.as_str().starts_with("memory.")
        }),
        "read must change no talk.* or memory.* rows: {:?}",
        receipt.changed
    );
}

struct Fixture {
    vault: Vault,
    owner: Id,
    place: Place,
    other_place: Place,
    room: Id,
    other_room: Id,
    lead: LetIn,
    relay: LetIn,
    peer: LetIn,
}

impl Fixture {
    fn open() -> Self {
        let nd = notes_decl();
        let td = declaration();
        let tasks = tasks_decl();
        let mut vault = Vault::open(
            Build::default()
                .with_pack(td.clone(), body())
                .with_pack(nd.clone(), NotesFixtureBody { decl: nd.clone() })
                .with_pack(
                    tasks.clone(),
                    TasksFixtureBody {
                        decl: tasks.clone(),
                    },
                ),
        );
        vault.install(&td);
        vault.install(&nd);
        vault.install(&tasks);
        vault.never_ask_for_reversible_work();

        let owner = vault.owner_person().0;
        let place = place_world(b"relay-world-a");
        let other_place = place_world(b"relay-world-b");
        let room = make_room(&mut vault, place);
        let other_room = make_room(&mut vault, other_place);

        let lead = make_agent(&mut vault, "lead-a", Some(place));
        add_member(&mut vault, room, place, lead.person.0);
        vault.give(
            Holder::person(lead.person),
            Some(roles::MEMBER),
            &[],
            Reach::At(other_place),
        );
        add_member(&mut vault, other_room, other_place, lead.person.0);

        let relay = vault.let_in_agent("relay-a", None);
        add_member(&mut vault, room, place, relay.person.0);

        let peer = vault.let_in("peer-a", Some(place));
        add_member(&mut vault, room, place, peer.person.0);

        Self {
            vault,
            owner,
            place,
            other_place,
            room,
            other_room,
            lead,
            relay,
            peer,
        }
    }

    fn give_relay_read(&mut self, holder: Holder, place: Place, ttl_ms: u64) -> Id {
        let ends = Moment(self.vault.now() + ttl_ms);
        give_grant(
            &mut self.vault,
            None,
            holder,
            None,
            &[powers::RELAY_READ],
            Reach::At(place),
            GrantKind::Delegate { ends },
        )
    }

    fn bind(&mut self, grant: Id, route: &str) -> Id {
        let (out, _) = done(
            bind_relay(
                &mut self.vault,
                None,
                self.place,
                grant,
                self.room,
                self.lead.person.0,
                route,
            ),
            &verbs::RELAY_BIND,
        );
        decode::<RelayBound>(&out).binding
    }
}

#[test]
fn delegate_alone_or_wrong_binding_reads_nothing() {
    let mut f = Fixture::open();

    // Verify `talk.relay.read` power is itself and no role preset holds it.
    let decl = declaration();
    let read_verb = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::RELAY_READ)
        .expect("talk.relay.read declared");
    assert_eq!(read_verb.power, verbs::RELAY_READ);
    assert!(decl.words.role_presets.iter().all(|p| {
        !p.powers.contains(&powers::RELAY_BIND) && !p.powers.contains(&powers::RELAY_READ)
    }));

    // Extra field in JSON bind input is rejected by serde deny_unknown_fields.
    let extra_json = serde_json::json!({
        "grant": Id::of(TEST, &[b"g"]).to_hex(),
        "room": f.room.to_hex(),
        "lead": f.lead.person.0.to_hex(),
        "route": "route-extra",
        "extra": true
    });
    assert!(serde_json::from_value::<RelayBindArgs>(extra_json).is_err());

    // Give a valid expiring role-less Delegate Grant without binding yet.
    let grant = f.give_relay_read(Holder::person(f.relay.person), f.place, 600_000);

    // Delegate Grant alone (unbound) reads nothing; record canonical unknown-target refusal shape.
    let unknown_id = Id::of(TEST, &[b"unknown-binding"]);
    let (unknown_refusal, unknown_receipt) = refused_with_receipt(read_relay(
        &mut f.vault,
        Some(f.relay.key),
        f.place,
        unknown_id,
        f.room,
        None,
        None,
        Some(10),
    ));
    assert_eq!(unknown_refusal.word.as_str(), RELAY_DENIED);
    assert!(!unknown_refusal.why.is_empty());
    assert!(unknown_receipt.is_none_or(|r| r.changed.is_empty()));
    let canonical = (unknown_refusal.word.clone(), unknown_refusal.why.clone());

    // Non-Owner bind refused (earlier Gate power refusal).
    let non_owner = refused(bind_relay(
        &mut f.vault,
        Some(f.peer.key),
        f.place,
        grant,
        f.room,
        f.lead.person.0,
        "route-non-owner",
    ));
    assert_eq!(non_owner.word.as_str(), "grant.missing_power");

    // Second proved Owner who did NOT issue `grant` MUST be refused.
    let owner2 = make_second_owner(&mut f.vault, "second-owner");
    add_member(&mut f.vault, f.room, f.place, owner2.person.0);
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            Some(owner2.key),
            f.place,
            grant,
            f.room,
            f.lead.person.0,
            "route-wrong-giver",
        ),
        &canonical,
    );

    // Ancestor/broader-place Grant MUST NOT bind a narrower child place (`reach == At(place)`).
    let child_place = place_child(b"relay-world-a", b"sub-project");
    let child_room = make_room(&mut f.vault, child_place);
    add_member(&mut f.vault, child_room, child_place, f.lead.person.0);
    add_member(&mut f.vault, child_room, child_place, f.relay.person.0);
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            child_place,
            grant,
            child_room,
            f.lead.person.0,
            "route-ancestor-grant",
        ),
        &canonical,
    );

    // Wrong place and wrong room on bind.
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            f.other_place,
            grant,
            f.other_room,
            f.lead.person.0,
            "route-wrong-place",
        ),
        &canonical,
    );
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            f.place,
            grant,
            f.other_room,
            f.lead.person.0,
            "route-wrong-room",
        ),
        &canonical,
    );

    // Wrong holder kinds / non-distinct / role-bearing / non-expiring / extra-power Grants.
    let ends = Moment(f.vault.now() + 600_000);
    let human_grant = give_grant(
        &mut f.vault,
        None,
        Holder::person(f.peer.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(f.place),
        GrantKind::Delegate { ends },
    );
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            f.place,
            human_grant,
            f.room,
            f.lead.person.0,
            "route-human-holder",
        ),
        &canonical,
    );
    let lead_same_grant = give_grant(
        &mut f.vault,
        None,
        Holder::person(f.lead.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(f.place),
        GrantKind::Delegate { ends },
    );
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            f.place,
            lead_same_grant,
            f.room,
            f.lead.person.0,
            "route-holder-is-lead",
        ),
        &canonical,
    );
    let ordinary_grant = give_grant(
        &mut f.vault,
        None,
        Holder::person(f.relay.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(f.place),
        GrantKind::Ordinary,
    );
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            f.place,
            ordinary_grant,
            f.room,
            f.lead.person.0,
            "route-ordinary",
        ),
        &canonical,
    );
    let never_expiring = give_grant(
        &mut f.vault,
        None,
        Holder::person(f.relay.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(f.place),
        GrantKind::DelegateEnding {
            end: EndChoice::Never,
        },
    );
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            f.place,
            never_expiring,
            f.room,
            f.lead.person.0,
            "route-never-expiring",
        ),
        &canonical,
    );
    let role_grant = give_grant(
        &mut f.vault,
        None,
        Holder::person(f.relay.person),
        Some(roles::DELEGATE),
        &[powers::RELAY_READ],
        Reach::At(f.place),
        GrantKind::Delegate { ends },
    );
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            f.place,
            role_grant,
            f.room,
            f.lead.person.0,
            "route-role-bearing",
        ),
        &canonical,
    );
    let widened_grant = give_grant(
        &mut f.vault,
        None,
        Holder::person(f.relay.person),
        None,
        &[powers::RELAY_READ, powers::READ],
        Reach::At(f.place),
        GrantKind::Delegate { ends },
    );
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            f.place,
            widened_grant,
            f.room,
            f.lead.person.0,
            "route-extra-power",
        ),
        &canonical,
    );
    // Clean up extra test grants so relay only holds clean grants for denial tests below.
    for g in [ordinary_grant, never_expiring, role_grant, widened_grant] {
        take_back_grant(&mut f.vault, g);
    }

    // Bind succeeds once, producing a distinct binding id.
    let binding1 = f.bind(grant, "route-primary");

    // Duplicate Grant or duplicate live route refused with uniform shape.
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            f.place,
            grant,
            f.room,
            f.lead.person.0,
            "route-other-name",
        ),
        &canonical,
    );
    let grant2 = f.give_relay_read(Holder::person(f.relay.person), f.place, 600_000);
    assert_relay_denied_shape(
        bind_relay(
            &mut f.vault,
            None,
            f.place,
            grant2,
            f.room,
            f.lead.person.0,
            "route-primary",
        ),
        &canonical,
    );

    // Fresh Grant + fresh route produces a distinct binding id; marks/pages are binding-scoped.
    let binding2 = f.bind(grant2, "route-secondary");
    assert_ne!(binding1, binding2);

    let (page1_bytes, page1_rcpt) = done(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding1,
            f.room,
            None,
            None,
            Some(10),
        ),
        &verbs::RELAY_READ,
    );
    assert_read_mutated_no_talk_or_memory(&page1_rcpt);
    let page1: RelayMailPage = decode(&page1_bytes);
    let mark1 = page1.mark.expect("mark on empty final page");
    assert_relay_denied_shape(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding2,
            f.room,
            Some(mark1.clone()),
            None,
            Some(10),
        ),
        &canonical,
    );

    // Produce real `next` continuation and `mark` tokens on both live bindings and verify a live
    // second binding refuses the first binding's `next` token as `page` (and vice versa).
    for ask_text in ["live binding ask one", "live binding ask two"] {
        post_turn(
            &mut f.vault,
            Some(f.lead.key),
            f.place,
            TurnPlacing {
                room: f.room,
                thread: None,
                head: None,
                answers: None,
                addressed: vec![Addressed::Person(f.owner)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            ask_text,
            End::Complete,
            None,
        );
    }
    let b1_p1: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding1,
                f.room,
                None,
                None,
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    let b1_next = b1_p1.next.expect("binding1 page continuation");
    let b1_p2: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding1,
                f.room,
                None,
                Some(b1_next.clone()),
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    let b1_mark = b1_p2.mark.expect("binding1 final mark");

    let b2_p1: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding2,
                f.room,
                None,
                None,
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    let b2_next = b2_p1.next.expect("binding2 page continuation");
    let b2_p2: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding2,
                f.room,
                None,
                Some(b2_next.clone()),
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    let b2_mark = b2_p2.mark.expect("binding2 final mark");

    // Live binding2 passes binding1's `next` token as `page`, and live binding1 passes binding2's
    // `next` token as `page` -> both must refuse with canonical `relay.denied`.
    assert_relay_denied_shape(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding2,
            f.room,
            None,
            Some(b1_next.clone()),
            Some(1),
        ),
        &canonical,
    );
    assert_relay_denied_shape(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding2,
            f.room,
            Some(b1_mark),
            None,
            Some(1),
        ),
        &canonical,
    );
    assert_relay_denied_shape(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding1,
            f.room,
            None,
            Some(b2_next.clone()),
            Some(1),
        ),
        &canonical,
    );

    // Owner calling `talk.relay.read` directly, wrong room, or wrong place is refused identically.
    assert_relay_denied_shape(
        read_relay(
            &mut f.vault,
            None,
            f.place,
            binding1,
            f.room,
            None,
            None,
            Some(10),
        ),
        &canonical,
    );
    assert_relay_denied_shape(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding1,
            f.other_room,
            None,
            None,
            Some(10),
        ),
        &canonical,
    );

    // No union of Grants: a binding on a `talk.relay.say`-only Grant cannot read even when the
    // same relay seat also holds `grant` (`talk.relay.read`).
    let say_ends = Moment(f.vault.now() + 600_000);
    let say_grant = give_grant(
        &mut f.vault,
        None,
        Holder::person(f.relay.person),
        None,
        &[RELAY_SAY, RELAY_PRESS, RELAY_STOP],
        Reach::At(f.place),
        GrantKind::Delegate { ends: say_ends },
    );
    let say_binding = f.bind(say_grant, "route-say-only");
    assert_relay_denied_shape(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            say_binding,
            f.room,
            None,
            None,
            Some(10),
        ),
        &canonical,
    );
    take_back_grant(&mut f.vault, say_grant);
    take_back_grant(&mut f.vault, grant2);

    // After binding2's Grant is withdrawn, live binding1 still refuses binding2's old `mark` and
    // `next`/`page` tokens while continuing to read cleanly on its own.
    assert_relay_denied_shape(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding1,
            f.room,
            Some(b2_mark.clone()),
            None,
            Some(1),
        ),
        &canonical,
    );
    assert_relay_denied_shape(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding1,
            f.room,
            None,
            Some(b2_next.clone()),
            Some(1),
        ),
        &canonical,
    );
    assert_relay_denied_shape(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding1,
            f.room,
            Some(b2_mark),
            Some(b2_next),
            Some(1),
        ),
        &canonical,
    );
    let _b1_still_live: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding1,
                f.room,
                None,
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );

    // Ordinary reads, post, job_end, wake, place_asks, carry_answer, note, tasks, Check-in denied.
    let denied_calls: Vec<(Name, ActInput, Place)> = vec![
        (
            verbs::READ_ROOM,
            frame_plain(&ReadRoomArgs {
                room: f.room,
                after: None,
                rows: Some(10),
                order: None,
                limit: None,
            }),
            f.place,
        ),
        (verbs::READ_ASKS, frame_plain(&()), f.place),
        (
            verbs::READ_PLACE_ASKS,
            frame_plain(&PlaceAsksArgs { room: Some(f.room) }),
            f.place,
        ),
        (
            verbs::TURN_POST,
            frame_at(
                &PostArgs {
                    placing: TurnPlacing {
                        room: f.room,
                        thread: None,
                        head: None,
                        answers: None,
                        addressed: vec![Addressed::Person(f.owner)],
                        once_for: None,
                        continues: None,
                        regenerates: None,
                        started_session: None,
                    },
                    parts: vec![PartArgs {
                        text: "unauthorized".into(),
                        quote: None,
                    }],
                    end: End::Complete,
                    level: None,
                },
                f.place,
            ),
            f.place,
        ),
        (
            verbs::TURN_JOB_END,
            frame_at(
                &PostArgs {
                    placing: TurnPlacing {
                        room: f.room,
                        thread: None,
                        head: None,
                        answers: None,
                        addressed: Vec::new(),
                        once_for: None,
                        continues: None,
                        regenerates: None,
                        started_session: None,
                    },
                    parts: vec![PartArgs {
                        text: "job done".into(),
                        quote: None,
                    }],
                    end: End::Complete,
                    level: None,
                },
                f.place,
            ),
            f.place,
        ),
        (
            verbs::WAKE_READ,
            frame_plain(&WakeArgs {
                room: f.room,
                lead: f.lead.person.0,
                page: Some(16),
                expect_entry: None,
            }),
            f.place,
        ),
        (
            verbs::WAKE_TAKE,
            frame_plain(&WakeArgs {
                room: f.room,
                lead: f.lead.person.0,
                page: Some(16),
                expect_entry: None,
            }),
            f.place,
        ),
        (
            verbs::TURN_CARRY_ANSWER,
            frame_plain(&CarryArgs {
                room: f.room,
                ask: Id::of(TEST, &[b"fake-ask"]),
                text: "no".into(),
            }),
            f.place,
        ),
        (
            NOTES_CREATE,
            frame_plain(&CreateNoteArgs {
                title: "no".into(),
                text: "no".into(),
                tags: Vec::new(),
                writer_only: false,
            }),
            f.place,
        ),
        (TASKS_LIST, frame_plain(&()), f.place),
        (
            checkin_verbs::OPEN_ASKS,
            frame_plain(&()),
            core_vault::log::log_place(),
        ),
    ];
    for (verb, frame, at) in denied_calls {
        let r = refused(f.vault.call(Some(f.relay.key), verb.clone(), frame, at));
        assert_eq!(
            r.word.as_str(),
            "grant.missing_power",
            "relay must be denied {verb}: {r:?}"
        );
    }
}

#[test]
fn relay_read_shows_only_lead_words_to_bind_giver() {
    let mut f = Fixture::open();

    // Owner posts a root message to answer.
    let owner_msg = post_turn(
        &mut f.vault,
        None,
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "please report status",
        End::Complete,
        None,
    );

    // Pre-binding open ask from lead to giver -> MUST appear on first read after bind.
    let pre_ask = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: Some(owner_msg.turn),
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "pre-bind open ask: approve budget?",
        End::Complete,
        None,
    );

    // Pre-binding linked reply from lead to giver -> MUST NOT appear on first read after bind.
    let _pre_reply = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: Some(pre_ask.turn),
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "pre-bind reply must stay in backlog",
        End::Complete,
        None,
    );

    // Bind now.
    let grant = f.give_relay_read(Holder::person(f.relay.person), f.place, 600_000);
    let binding = f.bind(grant, "route-filter");

    // 1. Eligible post-binding linked reply.
    let reply1 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "post-bind reply one",
        End::Complete,
        None,
    );

    // 2. Eligible post-binding linked reply whose text starts with "answer to ask " -> preserved!
    let reply2 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "answer to ask literal words preserved",
        End::Complete,
        None,
    );

    // Noise: unlinked turn starting with "answer to ask " -> omitted.
    let _unlinked_ask_hdr = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "answer to ask 0000: ignored unlinked header",
        End::Complete,
        None,
    );

    // Noise: unlinked turn starting with "answer to request " -> omitted.
    let _unlinked_req_hdr = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "answer to request 0000: ignored unlinked header",
        End::Complete,
        None,
    );

    // Noise: talk.turn.carry_answer result for a request note -> omitted.
    let req_note = create_note(
        &mut f.vault,
        None,
        f.place,
        "request: run check",
        "check ledger",
        &["request", "request-job"],
        false,
    );
    f.vault.give(
        Holder::person(f.lead.person),
        None,
        &[powers::CARRY_ANSWER, powers::JOB_END],
        Reach::At(f.place),
    );
    let _carried_req = done(
        f.vault.call(
            Some(f.lead.key),
            verbs::TURN_CARRY_ANSWER,
            frame_plain(&CarryArgs {
                room: f.room,
                ask: req_note,
                text: "done via carry".into(),
            }),
            f.place,
        ),
        &verbs::TURN_CARRY_ANSWER,
    );

    // Noise: talk.turn.job_end addressed to owner -> omitted.
    let _job_end = done(
        f.vault.call(
            Some(f.lead.key),
            verbs::TURN_JOB_END,
            frame_at(
                &PostArgs {
                    placing: TurnPlacing {
                        room: f.room,
                        thread: None,
                        head: None,
                        answers: None,
                        addressed: vec![Addressed::Person(f.owner)],
                        once_for: None,
                        continues: None,
                        regenerates: None,
                        started_session: None,
                    },
                    parts: vec![PartArgs {
                        text: "job finished".into(),
                        quote: None,
                    }],
                    end: End::Complete,
                    level: None,
                },
                f.place,
            ),
            f.place,
        ),
        &verbs::TURN_JOB_END,
    );

    // Noise: talk.turn.ask_again -> omitted.
    let _ask_again = done(
        f.vault.call(
            Some(f.lead.key),
            verbs::TURN_ASK_AGAIN,
            frame_at(
                &AskAgainArgs {
                    room: f.room,
                    ask: AskAgain {
                        turn: owner_msg.turn,
                        how: AskHow::MakeAgain,
                    },
                },
                f.place,
            ),
            f.place,
        ),
        &verbs::TURN_ASK_AGAIN,
    );

    // Noise: Incomplete turn -> omitted.
    let _incomplete = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "half finished ask",
        End::Incomplete,
        None,
    );

    // Noise: Restricted (level 3) ask and reply -> omitted.
    let _restricted_ask = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "secret restricted ask",
        End::Complete,
        Some(level::RESTRICTED),
    );
    let _restricted_reply = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "secret restricted reply",
        End::Complete,
        Some(level::RESTRICTED),
    );

    // Noise: side thread -> omitted.
    let _side_thread = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: Some(owner_msg.turn),
            head: Some(owner_msg.turn),
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "side thread ask",
        End::Complete,
        None,
    );

    // Noise: unaddressed, foreign audience, mixed audience, other author, foreign room, note.
    let _unaddressed = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "broadcast note",
        End::Complete,
        None,
    );
    let _to_peer = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.peer.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "for peer only",
        End::Complete,
        None,
    );
    let _mixed = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![
                Addressed::Person(f.owner),
                Addressed::Person(f.peer.person.0),
            ],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "mixed audience ask",
        End::Complete,
        None,
    );
    let _other_author = post_turn(
        &mut f.vault,
        Some(f.peer.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "from peer to owner",
        End::Complete,
        None,
    );
    let _foreign_room = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.other_place,
        TurnPlacing {
            room: f.other_room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "foreign room ask",
        End::Complete,
        None,
    );
    let _plain_note = create_note(
        &mut f.vault,
        None,
        f.place,
        "owner note",
        "not a turn",
        &["memo"],
        false,
    );

    let (bytes, receipt) = done(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding,
            f.room,
            None,
            None,
            Some(20),
        ),
        &verbs::RELAY_READ,
    );
    assert_read_mutated_no_talk_or_memory(&receipt);
    let page: RelayMailPage = decode(&bytes);
    assert!(page.next.is_none());
    assert!(page.mark.is_some());
    assert!(page.line.is_none());
    assert_eq!(
        page.items,
        vec![
            RelayMailItem {
                kind: RelayMailKind::Ask,
                turn: pre_ask.turn,
                text: "pre-bind open ask: approve budget?".into(),
            },
            RelayMailItem {
                kind: RelayMailKind::Text,
                turn: reply1.turn,
                text: "post-bind reply one".into(),
            },
            RelayMailItem {
                kind: RelayMailKind::Text,
                turn: reply2.turn,
                text: "answer to ask literal words preserved".into(),
            },
        ]
    );
}

#[test]
fn relay_read_pages_without_repeat_or_loss() {
    let mut f = Fixture::open();
    let owner_msg = post_turn(
        &mut f.vault,
        None,
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "status?",
        End::Complete,
        None,
    );
    let grant = f.give_relay_read(Holder::person(f.relay.person), f.place, 600_000);
    let binding = f.bind(grant, "route-paging");

    // Interleave noise turns between eligible items to verify filtering precedes page slicing.
    let ask1 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "open ask one",
        End::Complete,
        None,
    );
    let _noise = post_turn(
        &mut f.vault,
        Some(f.peer.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "noise from peer",
        End::Complete,
        None,
    );
    let reply1 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "reply one",
        End::Complete,
        None,
    );
    let reply2 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "reply two",
        End::Complete,
        None,
    );

    // Page 1 (rows = 1): open ask only, continuation present, mark absent.
    let p1: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                None,
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(p1.items.len(), 1);
    assert_eq!(p1.items[0].kind, RelayMailKind::Ask);
    assert_eq!(p1.items[0].turn, ask1.turn);
    assert!(p1.mark.is_none(), "mark only at the end");
    let tok1 = p1.next.expect("page 1 continuation");
    assert!(!tok1.contains(&ask1.turn.to_hex()), "opaque continuation");

    // Post reply3 AFTER snapshot started: bounded high-water must hold it for the next poll.
    let reply3 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "reply three after snapshot",
        End::Complete,
        None,
    );

    // Page 2: reply1.
    let p2: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                Some(tok1.clone()),
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(p2.items.len(), 1);
    assert_eq!(p2.items[0].turn, reply1.turn);
    assert_eq!(p2.items[0].text, "reply one");
    assert!(p2.mark.is_none());
    let tok2 = p2.next.expect("page 2 continuation");

    // Page 3: reply2 + final mark (reply3 stays for next poll).
    let p3: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                Some(tok2),
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(p3.items.len(), 1);
    assert_eq!(p3.items[0].turn, reply2.turn);
    assert_eq!(p3.items[0].text, "reply two");
    assert!(p3.next.is_none());
    let mark = p3.mark.expect("final mark");
    assert!(!mark.contains(&reply2.turn.to_hex()), "opaque mark");

    // Swapped tokens (page passed as after, mark passed as page) are refused.
    assert_eq!(
        refused(read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding,
            f.room,
            Some(tok1),
            None,
            Some(1),
        ))
        .word
        .as_str(),
        RELAY_DENIED
    );
    assert_eq!(
        refused(read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding,
            f.room,
            None,
            Some(mark.clone()),
            Some(1),
        ))
        .word
        .as_str(),
        RELAY_DENIED
    );

    // Next poll from saved mark delivers open ask1 + reply3 without repeating reply1 or reply2.
    let next_poll: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                Some(mark),
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(
        next_poll.items,
        vec![
            RelayMailItem {
                kind: RelayMailKind::Ask,
                turn: ask1.turn,
                text: "open ask one".into(),
            },
            RelayMailItem {
                kind: RelayMailKind::Text,
                turn: reply3.turn,
                text: "reply three after snapshot".into(),
            },
        ]
    );
}

#[test]
fn relay_read_rechecks_open_asks_from_saved_mark() {
    let mut f = Fixture::open();
    let owner_msg = post_turn(
        &mut f.vault,
        None,
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "root prompt",
        End::Complete,
        None,
    );
    let grant = f.give_relay_read(Holder::person(f.relay.person), f.place, 600_000);
    let binding = f.bind(grant, "route-recheck");

    let ask1 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "first open ask",
        End::Complete,
        None,
    );
    let ask2 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "second open ask",
        End::Complete,
        None,
    );
    let reply1 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "initial reply",
        End::Complete,
        None,
    );

    // Mid-pagination closure recheck: page 1 returns ask1; Owner closes ask2; page 2 skips ask2.
    let p1: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                None,
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(p1.items[0].turn, ask1.turn);
    let tok1 = p1.next.expect("page 1 next");

    let _close_ask2 = post_turn(
        &mut f.vault,
        None,
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(ask2.messages[0]),
            addressed: vec![Addressed::Person(f.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "owner answered ask2 directly",
        End::Complete,
        None,
    );

    let p2: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                Some(tok1),
                Some(2),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(
        p2.items,
        vec![RelayMailItem {
            kind: RelayMailKind::Text,
            turn: reply1.turn,
            text: "initial reply".into(),
        }]
    );
    let mark1 = p2.mark.expect("final mark");

    // Poll from saved mark: only still-open ask1 repeats, not old reply1.
    let repeat_poll: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                Some(mark1.clone()),
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(
        repeat_poll.items,
        vec![RelayMailItem {
            kind: RelayMailKind::Ask,
            turn: ask1.turn,
            text: "first open ask".into(),
        }]
    );
    let mark2 = repeat_poll.mark.expect("mark2");

    // Answer ask1 directly, then post a later reply -> only the later reply appears.
    let _close_ask1 = post_turn(
        &mut f.vault,
        None,
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(ask1.messages[0]),
            addressed: vec![Addressed::Person(f.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "approved directly",
        End::Complete,
        None,
    );
    let later_reply = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "later reply after direct answer",
        End::Complete,
        None,
    );

    let after_answer: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                Some(mark2),
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(
        after_answer.items,
        vec![RelayMailItem {
            kind: RelayMailKind::Text,
            turn: later_reply.turn,
            text: "later reply after direct answer".into(),
        }]
    );

    // An Owner answer posted in a side thread also closes an open ask on the next poll.
    let mark3 = after_answer.mark.expect("mark after reply");
    let thread_ask = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "ask closed in thread",
        End::Complete,
        None,
    );
    let saw_thread_ask: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                Some(mark3.clone()),
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(
        saw_thread_ask.items,
        vec![RelayMailItem {
            kind: RelayMailKind::Ask,
            turn: thread_ask.turn,
            text: "ask closed in thread".into(),
        }]
    );
    let _owner_thread_answer = post_turn(
        &mut f.vault,
        None,
        f.place,
        TurnPlacing {
            room: f.room,
            thread: Some(thread_ask.turn),
            head: Some(thread_ask.turn),
            answers: Some(thread_ask.messages[0]),
            addressed: vec![Addressed::Person(f.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "answered inside side thread",
        End::Complete,
        None,
    );
    let after_thread_answer: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                saw_thread_ask.mark,
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert!(
        after_thread_answer.items.is_empty(),
        "Owner thread answer must close the open ask: {:?}",
        after_thread_answer.items
    );

    // RelayBindArgs JSON strictly rejects unknown extra fields.
    let extra_field_json = serde_json::json!({
        "grant": grant,
        "room": f.room,
        "lead": f.lead.person.0,
        "route": "route-extra",
        "unexpected": true
    });
    assert!(
        serde_json::from_value::<RelayBindArgs>(extra_field_json).is_err(),
        "RelayBindArgs must reject unknown fields"
    );
}

#[test]
fn relay_read_answers_paused_with_no_items() {
    let mut f = Fixture::open();
    let owner_msg = post_turn(
        &mut f.vault,
        None,
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "prompt",
        End::Complete,
        None,
    );
    let grant = f.give_relay_read(Holder::person(f.relay.person), f.place, 600_000);
    let binding = f.bind(grant, "route-pause");

    // Capture a baseline mark before mail arrives.
    let initial: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    let saved_mark = initial.mark.expect("baseline mark");

    // Post waiting mail (one open ask and one reply).
    let waiting_ask = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "waiting ask while paused",
        End::Complete,
        None,
    );
    let waiting_reply = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "waiting reply while paused",
        End::Complete,
        None,
    );

    // Owner pauses the place (`wake-pause` note). Verify `talk.wake.read` also says `"paused"`.
    let _pause_note = create_note(
        &mut f.vault,
        None,
        f.place,
        "paused",
        "pause line",
        &["wake-pause"],
        false,
    );
    let wake_paused: WakeLine = decode(
        &done(
            f.vault.owner_answer(
                verbs::WAKE_READ,
                &WakeArgs {
                    room: f.room,
                    lead: f.lead.person.0,
                    page: Some(16),
                    expect_entry: None,
                },
                f.place,
            ),
            &verbs::WAKE_READ,
        )
        .0,
    );
    assert_eq!(wake_paused.line, "paused");

    // Paused read without `after`: `line: "paused"`, `items: []`, `next: null`, `mark: null`.
    let paused_no_after: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(paused_no_after.line.as_deref(), Some("paused"));
    assert!(paused_no_after.items.is_empty());
    assert!(paused_no_after.next.is_none());
    assert!(paused_no_after.mark.is_none());

    // Paused read with `after = saved_mark`: returns `mark == Some(saved_mark)` without advancing!
    let paused_with_after: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                Some(saved_mark.clone()),
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(paused_with_after.line.as_deref(), Some("paused"));
    assert!(paused_with_after.items.is_empty());
    assert!(paused_with_after.next.is_none());
    assert_eq!(paused_with_after.mark.as_deref(), Some(saved_mark.as_str()));

    // Resume the place; waiting mail arrives cleanly from the unchanged mark.
    let _resume_note = create_note(
        &mut f.vault,
        None,
        f.place,
        "resumed",
        "resume line",
        &["wake-pause"],
        false,
    );
    let wake_resumed: WakeLine = decode(
        &done(
            f.vault.owner_answer(
                verbs::WAKE_READ,
                &WakeArgs {
                    room: f.room,
                    lead: f.lead.person.0,
                    page: Some(16),
                    expect_entry: None,
                },
                f.place,
            ),
            &verbs::WAKE_READ,
        )
        .0,
    );
    assert_ne!(wake_resumed.line, "paused");

    let resumed: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                Some(saved_mark),
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert!(resumed.line.is_none());
    assert_eq!(
        resumed.items,
        vec![
            RelayMailItem {
                kind: RelayMailKind::Ask,
                turn: waiting_ask.turn,
                text: "waiting ask while paused".into(),
            },
            RelayMailItem {
                kind: RelayMailKind::Text,
                turn: waiting_reply.turn,
                text: "waiting reply while paused".into(),
            },
        ]
    );

    // Enrolled `talk.wake.clock` place without a current resume note also reports paused.
    let mut clock_fields = BTreeMap::new();
    clock_fields.insert("gap_s".into(), Value::Int(60));
    clock_fields.insert("per_hour".into(), Value::Int(10));
    clock_fields.insert("deadline_s".into(), Value::Int(300));
    let mut clock_worlds = BTreeMap::new();
    clock_worlds.insert(f.place.world.to_hex(), Value::Map(clock_fields));
    let slot = SlotValue {
        key: keys::WAKE_CLOCK,
        place: SettingPlace::Vault,
        value: Value::Map(clock_worlds),
    };
    let set_ans = f
        .vault
        .owner_answer(SETTING_SET, &slot, core_vault::log::log_place());
    f.vault.done_or_confirmed(set_ans, &SETTING_SET);
    let _pause_again = create_note(
        &mut f.vault,
        None,
        f.place,
        "paused",
        "pause enrolled",
        &["wake-pause"],
        false,
    );
    let enrolled_paused: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(enrolled_paused.line.as_deref(), Some("paused"));
    assert!(enrolled_paused.items.is_empty());

    // Pre-join History::FromNow relay on an enrolled place whose Owner resume predated the join,
    // plus Owner writer-only (`notes.private_note`) pause parity with `talk.wake.read`.
    let mut f2 = Fixture::open();
    let mut clock_fields2 = BTreeMap::new();
    clock_fields2.insert("gap_s".into(), Value::Int(60));
    clock_fields2.insert("per_hour".into(), Value::Int(10));
    clock_fields2.insert("deadline_s".into(), Value::Int(300));
    let mut clock_worlds2 = BTreeMap::new();
    clock_worlds2.insert(f2.place.world.to_hex(), Value::Map(clock_fields2));
    let slot2 = SlotValue {
        key: keys::WAKE_CLOCK,
        place: SettingPlace::Vault,
        value: Value::Map(clock_worlds2),
    };
    let set_ans2 = f2
        .vault
        .owner_answer(SETTING_SET, &slot2, core_vault::log::log_place());
    f2.vault.done_or_confirmed(set_ans2, &SETTING_SET);
    let _enrolled_resume = create_note(
        &mut f2.vault,
        None,
        f2.place,
        "resumed",
        "resume enrolled before newcomer",
        &["wake-pause"],
        false,
    );
    f2.vault.tick_after(1_000);
    let late_relay = make_agent(&mut f2.vault, "late-relay", None);
    owner_frame_call(
        &mut f2.vault,
        ADD_TO_ROOM,
        &RoomAdd {
            room: f2.room,
            who: late_relay.person.0,
            history: History::FromNow,
            role: None,
        },
        f2.place,
    );
    let late_grant = f2.give_relay_read(Holder::person(late_relay.person), f2.place, 600_000);
    let late_binding = f2.bind(late_grant, "route-late-enrolled");
    let late_ask = post_turn(
        &mut f2.vault,
        Some(f2.lead.key),
        f2.place,
        TurnPlacing {
            room: f2.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f2.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "ask after late join on enrolled resumed place",
        End::Complete,
        None,
    );
    let wake_enrolled_resumed: WakeLine = decode(
        &done(
            f2.vault.owner_answer(
                verbs::WAKE_READ,
                &WakeArgs {
                    room: f2.room,
                    lead: f2.lead.person.0,
                    page: Some(16),
                    expect_entry: None,
                },
                f2.place,
            ),
            &verbs::WAKE_READ,
        )
        .0,
    );
    assert_ne!(wake_enrolled_resumed.line, "paused");
    // `History::FromNow` joined after the pre-join `"resumed"` note cannot see it in `act_view()`,
    // so Talk's wake-pause check fails closed as `"paused"` with no items.
    let late_pre_join_paused: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f2.vault,
                Some(late_relay.key),
                f2.place,
                late_binding,
                f2.room,
                None,
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(late_pre_join_paused.line.as_deref(), Some("paused"));
    assert!(late_pre_join_paused.items.is_empty());
    assert!(late_pre_join_paused.next.is_none());
    assert!(late_pre_join_paused.mark.is_none());

    // Once Owner writes a visible post-join `"resumed"` `"wake-pause"` note inside `late_relay`'s
    // view window, Talk unpauses and delivers the waiting mail.
    let _post_join_resume = create_note(
        &mut f2.vault,
        None,
        f2.place,
        "resumed",
        "resume enrolled after newcomer joined",
        &["wake-pause"],
        false,
    );
    let late_resumed_page: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f2.vault,
                Some(late_relay.key),
                f2.place,
                late_binding,
                f2.room,
                None,
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert!(late_resumed_page.line.is_none());
    assert_eq!(
        late_resumed_page.items,
        vec![RelayMailItem {
            kind: RelayMailKind::Ask,
            turn: late_ask.turn,
            text: "ask after late join on enrolled resumed place".into(),
        }]
    );

    // Owner writer-only (`notes.private_note`) pause note also pauses `talk.relay.read` exactly
    // when `talk.wake.read` answers `"paused"`.
    f2.vault.tick_after(1_000);
    let _private_pause = create_note(
        &mut f2.vault,
        None,
        f2.place,
        "paused",
        "owner private pause",
        &["wake-pause"],
        true,
    );
    let wake_private_paused: WakeLine = decode(
        &done(
            f2.vault.owner_answer(
                verbs::WAKE_READ,
                &WakeArgs {
                    room: f2.room,
                    lead: f2.lead.person.0,
                    page: Some(16),
                    expect_entry: None,
                },
                f2.place,
            ),
            &verbs::WAKE_READ,
        )
        .0,
    );
    assert_eq!(wake_private_paused.line, "paused");
    let late_private_paused: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f2.vault,
                Some(late_relay.key),
                f2.place,
                late_binding,
                f2.room,
                late_resumed_page.mark.clone(),
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(late_private_paused.line.as_deref(), Some("paused"));
    assert!(late_private_paused.items.is_empty());
    assert!(late_private_paused.next.is_none());
    assert_eq!(late_private_paused.mark, late_resumed_page.mark);
}

#[test]
fn relay_read_fails_at_once_when_grant_taken_back() {
    let mut f = Fixture::open();
    let owner_msg = post_turn(
        &mut f.vault,
        None,
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "check authority",
        End::Complete,
        None,
    );
    let grant = f.give_relay_read(Holder::person(f.relay.person), f.place, 600_000);
    let binding = f.bind(grant, "route-revoke");

    let _ask = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "open ask before revoke",
        End::Complete,
        None,
    );
    let _reply = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "reply before revoke",
        End::Complete,
        None,
    );

    // Perform paged reads to obtain both a continuation token and a final mark + receipt under `grant`.
    let (p1_bytes, p1_rcpt) = done(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding,
            f.room,
            None,
            None,
            Some(1),
        ),
        &verbs::RELAY_READ,
    );
    assert_eq!(p1_rcpt.under, vec![grant]);
    let p1: RelayMailPage = decode(&p1_bytes);
    let page_tok = p1.next.expect("page token");

    let (p2_bytes, p2_rcpt) = done(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding,
            f.room,
            None,
            Some(page_tok.clone()),
            Some(1),
        ),
        &verbs::RELAY_READ,
    );
    assert_eq!(p2_rcpt.under, vec![grant]);
    let p2: RelayMailPage = decode(&p2_bytes);
    let saved_mark = p2.mark.expect("saved mark");

    // 1. Live roster removal of `lead` immediately refuses fresh, page, and after=mark reads.
    remove_member(&mut f.vault, f.room, f.place, f.lead.person.0);
    for (after, page) in [
        (None, None),
        (None, Some(page_tok.clone())),
        (Some(saved_mark.clone()), None),
    ] {
        assert_eq!(
            refused(read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                after,
                page,
                Some(10),
            ))
            .word
            .as_str(),
            RELAY_DENIED
        );
    }
    add_member(&mut f.vault, f.room, f.place, f.lead.person.0);

    // 2. Live roster removal of `relay` immediately refuses fresh, page, and after=mark reads.
    remove_member(&mut f.vault, f.room, f.place, f.relay.person.0);
    for (after, page) in [
        (None, None),
        (None, Some(page_tok.clone())),
        (Some(saved_mark.clone()), None),
    ] {
        assert_eq!(
            refused(read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                after,
                page,
                Some(10),
            ))
            .word
            .as_str(),
            RELAY_DENIED
        );
    }
    add_member(&mut f.vault, f.room, f.place, f.relay.person.0);

    // 3. `grant.take_back` ends the binding immediately and across restart.
    take_back_grant(&mut f.vault, grant);
    for (after, page) in [
        (None, None),
        (None, Some(page_tok.clone())),
        (Some(saved_mark.clone()), None),
    ] {
        let word = refused(read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding,
            f.room,
            after,
            page,
            Some(10),
        ))
        .word;
        assert!(
            word.as_str() == "grant.missing_power" || word.as_str() == RELAY_DENIED,
            "unexpected word after take_back: {word}"
        );
    }

    // Reopen vault: still refused, grant.show marks Ended, vault.receipts retains reads under `grant`.
    f.vault.reopen();
    let word_reopen = refused(read_relay(
        &mut f.vault,
        Some(f.relay.key),
        f.place,
        binding,
        f.room,
        None,
        None,
        Some(10),
    ))
    .word;
    assert!(word_reopen.as_str() == "grant.missing_power" || word_reopen.as_str() == RELAY_DENIED);

    let shown: grant_verbs::Shown =
        f.vault
            .owner(grant_verbs::SHOW, &(), core_vault::log::log_place());
    let ended_entry = shown
        .grants
        .iter()
        .find(|(g, _)| g.id.0 == grant)
        .expect("taken-back grant still shown");
    assert_eq!(format!("{:?}", ended_entry.1), "Ended");

    let receipts_page: vault_verbs::ReceiptsPage = f.vault.owner(
        vault_verbs::RECEIPTS,
        &vault_verbs::ReceiptsByGrantAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
            under: Some(grant),
        },
        core_vault::log::log_place(),
    );
    let read_ids: BTreeSet<Id> = receipts_page
        .receipts
        .iter()
        .filter(|r| r.verb == verbs::RELAY_READ && r.end == ReceiptEnd::Applied)
        .map(|r| r.receipt.0)
        .collect();
    assert!(read_ids.contains(&p1_rcpt.id.0));
    assert!(read_ids.contains(&p2_rcpt.id.0));

    // A fresh Grant for the same seat NEVER revives the withdrawn binding!
    let fresh_grant = f.give_relay_read(Holder::person(f.relay.person), f.place, 5_000);
    assert_eq!(
        refused(read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            binding,
            f.room,
            None,
            None,
            Some(10),
        ))
        .word
        .as_str(),
        RELAY_DENIED
    );

    // 4. Delegate TTL expiry (by vault authority time, surviving reopen).
    let ttl_binding = f.bind(fresh_grant, "route-ttl");
    assert_ne!(ttl_binding, binding);

    // Live second binding (`ttl_binding`) must refuse withdrawn `binding`'s old `mark` and
    // `next`/`page` tokens.
    for (after, page) in [
        (Some(saved_mark.clone()), None),
        (None, Some(page_tok.clone())),
        (Some(saved_mark.clone()), Some(page_tok.clone())),
    ] {
        assert_eq!(
            refused(read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                ttl_binding,
                f.room,
                after,
                page,
                Some(10),
            ))
            .word
            .as_str(),
            RELAY_DENIED
        );
    }
    let _ttl_reply = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "post-ttl-bind reply",
        End::Complete,
        None,
    );
    let (ttl_ok_bytes, _) = done(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            ttl_binding,
            f.room,
            None,
            None,
            Some(1),
        ),
        &verbs::RELAY_READ,
    );
    let ttl_p1: RelayMailPage = decode(&ttl_ok_bytes);
    let ttl_page = ttl_p1.next.expect("ttl page token");
    let (ttl_p2_bytes, _) = done(
        read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            ttl_binding,
            f.room,
            None,
            Some(ttl_page.clone()),
            Some(10),
        ),
        &verbs::RELAY_READ,
    );
    let ttl_p2: RelayMailPage = decode(&ttl_p2_bytes);
    let ttl_mark = ttl_p2.mark.expect("ttl mark token");

    // Advance vault authority clock past the 5_000ms Delegate TTL.
    f.vault.tick_after(10_000);
    for (after, page) in [
        (None, None),
        (None, Some(ttl_page.clone())),
        (Some(ttl_mark.clone()), None),
    ] {
        let word = refused(read_relay(
            &mut f.vault,
            Some(f.relay.key),
            f.place,
            ttl_binding,
            f.room,
            after,
            page,
            Some(10),
        ))
        .word;
        assert!(
            word.as_str() == "grant.missing_power" || word.as_str() == RELAY_DENIED,
            "expired delegate must be refused: {word}"
        );
    }
    f.vault.reopen();
    let word_after_reopen = refused(read_relay(
        &mut f.vault,
        Some(f.relay.key),
        f.place,
        ttl_binding,
        f.room,
        None,
        None,
        Some(10),
    ))
    .word;
    assert!(
        word_after_reopen.as_str() == "grant.missing_power"
            || word_after_reopen.as_str() == RELAY_DENIED
    );
}

#[test]
fn relay_bind_rechecks_grant_when_resumed_after_checkin_hold() {
    let mut f = Fixture::open();
    let grant = f.give_relay_read(Holder::person(f.relay.person), f.place, 600_000);
    // A second Owner sits on Check-in's Owners rung because an asker never answers his own ladder ask.
    let approver = make_second_owner(&mut f.vault, "approver-owner");

    // Force `talk.rows` writes to hold for Check-in approval.
    let log_place = core_vault::log::log_place();
    let mode_row = ModeRowWire {
        id: Id::of(Purpose::new("checkin.mode_row"), &[b"hold-talk-rows"]),
        about: SubjectWire::Effect(effects::ROWS),
        at: Reach::Vault,
        whom: WhomWire::Everyone,
        mode: ModeWire::AlwaysAsk,
        author: AuthorWire::PolicyHolder(f.owner),
    };
    let wrote = f.vault.owner_answer(
        checkin_verbs::WRITE_MODE_ROW,
        &ModeChangeWire::Put(mode_row),
        log_place,
    );
    f.vault
        .done_or_confirmed(wrote, &checkin_verbs::WRITE_MODE_ROW);

    // Call `talk.relay.bind`: it MUST be held by Check-in.
    let CallAnswer::Held { held, receipt } = bind_relay(
        &mut f.vault,
        None,
        f.place,
        grant,
        f.room,
        f.lead.person.0,
        "route-held",
    ) else {
        panic!("talk.relay.bind should be held when talk.rows is AlwaysAsk");
    };
    assert_eq!(receipt.verb, verbs::RELAY_BIND);

    let (asks_bytes, _) = done(
        f.vault.call(
            Some(approver.key),
            checkin_verbs::OPEN_ASKS,
            frame_plain(&()),
            log_place,
        ),
        &checkin_verbs::OPEN_ASKS,
    );
    let asks_before: Vec<checkin_verbs::OpenAskSeen> = decode(&asks_bytes);
    let held_ask = asks_before
        .iter()
        .find(|a| a.verb.as_ref() == Some(&verbs::RELAY_BIND))
        .cloned()
        .unwrap_or_else(|| {
            panic!("approver must see held talk.relay.bind ask for {held:?}: {asks_before:?}")
        });

    // Withdraw the Grant BEFORE approving the held bind.
    take_back_grant(&mut f.vault, grant);

    // Approve the held bind and run ticks: re-execution MUST refuse without writing any binding.
    let confirm = AnswerArgsWire {
        ask: held_ask.ask.0,
        reply: ReplyWire::ApproveOnce,
        proof: ProofKindWire::ConfirmByHand,
        effect: held_ask.effect,
    };
    done(
        f.vault.call(
            Some(approver.key),
            checkin_verbs::ANSWER,
            frame_plain(&confirm),
            log_place,
        ),
        &checkin_verbs::ANSWER,
    );
    let (receipts, refusals) = f.vault.ticks_and_refusals(8);
    assert!(
        refusals.iter().any(|r| r.word.as_str() == RELAY_DENIED),
        "resumed held bind after grant withdrawal must refuse relay.denied: {refusals:?}"
    );
    let refused_receipt = receipts
        .iter()
        .find(|r| r.call == receipt.call && r.end == ReceiptEnd::Refused)
        .expect("refusal receipt for resumed held bind");
    assert!(
        refused_receipt.changed.iter().all(|k| {
            k.table.as_str().starts_with("gate.") || k.table.as_str().starts_with("checkin.")
        }),
        "refused held bind must touch only gate.* or checkin.* tables: {:?}",
        refused_receipt.changed
    );
    let bindings_written: Vec<_> = f
        .vault
        .stored_rows()
        .into_iter()
        .filter(|(k, r)| k.table == kinds::RELAY_BINDING && !r.body.is_empty())
        .collect();
    f.vault.reopen();
    assert!(
        bindings_written.is_empty(),
        "no binding row may be written after refused held bind"
    );
}

struct OldPinTalk {
    pin: Pin,
    inner: pack_talk::TalkBody,
}

impl CompiledBody for OldPinTalk {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        self.inner.call(name, cx, view, input, core)
    }
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.inner.hook(hook, cx, view, point)
    }
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.inner.reads_input(verb, input)
    }
}

#[test]
fn relay_upgrade_accepts_and_reads_old_unindexed_room() {
    // Construct a pre-relay declaration strictly older than VERSION so upgrade works both
    // locally and after landing stamps VERSION.
    let mut old_decl = declaration();
    old_decl.kinds.retain(|k| k.name != kinds::RELAY_BINDING);
    old_decl
        .verbs
        .retain(|v| v.name != verbs::RELAY_BIND && v.name != verbs::RELAY_READ);
    old_decl.version = Version::new(0, 13, 0);

    let nd = notes_decl();
    let new_decl = declaration();
    let old_body = OldPinTalk {
        pin: old_decl.pin(),
        inner: body(),
    };
    let mut vault = Vault::open(
        Build::default()
            .with_pack(old_decl.clone(), old_body)
            .with_pack(nd.clone(), NotesFixtureBody { decl: nd.clone() }),
    );
    vault.install(&old_decl);
    vault.install(&nd);
    vault.never_ask_for_reversible_work();

    let owner = vault.owner_person().0;
    let place = place_world(b"relay-upgrade-world");
    let room = make_room(&mut vault, place);
    let lead = make_agent(&mut vault, "lead-old", Some(place));
    add_member(&mut vault, room, place, lead.person.0);
    let relay = vault.let_in_agent("relay-old", None);
    add_member(&mut vault, room, place, relay.person.0);

    // Post pre-upgrade turns WITHOUT room index rows (`writes_room_index(false)`).
    pack_talk::writes_room_index(false);
    let owner_msg = post_turn(
        &mut vault,
        None,
        place,
        TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "pre-upgrade prompt",
        End::Complete,
        None,
    );
    let old_ask = post_turn(
        &mut vault,
        Some(lead.key),
        place,
        TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "old unindexed open ask",
        End::Complete,
        None,
    );
    let _old_reply = post_turn(
        &mut vault,
        Some(lead.key),
        place,
        TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "old pre-bind reply excluded",
        End::Complete,
        None,
    );

    // Swap in the upgraded linked build (like restarting with a newer binary) and reopen.
    vault.build = Build::default()
        .with_pack(new_decl.clone(), body())
        .with_pack(nd.clone(), NotesFixtureBody { decl: nd.clone() });
    vault.reopen();
    let raw_new = ActInput {
        args: new_decl.encode(),
        ..ActInput::default()
    };
    let upgraded = vault.owner_frame(
        Name::new("pack.accept_upgrade"),
        raw_new,
        core_vault::log::log_place(),
    );
    vault.done_or_confirmed(upgraded, &Name::new("pack.accept_upgrade"));
    vault.reopen();

    // Bind and post a new unindexed reply; verify readback works on the upgraded copy.
    let ends = Moment(vault.now() + 600_000);
    let grant = give_grant(
        &mut vault,
        None,
        Holder::person(relay.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(place),
        GrantKind::Delegate { ends },
    );
    let binding = decode::<RelayBound>(
        &done(
            bind_relay(
                &mut vault,
                None,
                place,
                grant,
                room,
                lead.person.0,
                "route-upgraded",
            ),
            &verbs::RELAY_BIND,
        )
        .0,
    )
    .binding;
    let new_reply = post_turn(
        &mut vault,
        Some(lead.key),
        place,
        TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "post-upgrade unindexed reply",
        End::Complete,
        None,
    );
    pack_talk::writes_room_index(true);

    let page: RelayMailPage = decode(
        &done(
            read_relay(
                &mut vault,
                Some(relay.key),
                place,
                binding,
                room,
                None,
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(
        page.items,
        vec![
            RelayMailItem {
                kind: RelayMailKind::Ask,
                turn: old_ask.turn,
                text: "old unindexed open ask".into(),
            },
            RelayMailItem {
                kind: RelayMailKind::Text,
                turn: new_reply.turn,
                text: "post-upgrade unindexed reply".into(),
            },
        ]
    );
}

#[test]
fn relay_bind_refuses_invalid_scope_before_checkin_hold() {
    let td = declaration();
    let mut vault = Vault::open(Build::default().with_pack(td.clone(), body()));
    vault.install(&td);
    // Deliberately keep default Check-in (no `never_ask_for_reversible_work`), then also
    // verify explicit `AlwaysAsk` on `checkin.class.reversible_work` and `talk.rows`.

    let owner = vault.owner_person().0;
    let owner2 = make_second_owner(&mut vault, "second-owner-checkin");
    let place = place_world(b"relay-checkin-world");
    let other_place = place_world(b"relay-checkin-other");
    let child_place = place_child(b"relay-checkin-world", b"child-project");

    let room = make_room(&mut vault, place);
    let other_room = make_room(&mut vault, other_place);
    let child_room = make_room(&mut vault, child_place);

    let lead = make_agent(&mut vault, "lead-checkin", Some(place));
    let relay = vault.let_in_agent("relay-checkin", None);
    let peer = vault.let_in("peer-checkin", Some(place));
    let outsider_lead = make_agent(&mut vault, "outsider-lead-checkin", Some(place));

    for r_and_p in [(room, place), (child_room, child_place)] {
        add_member(&mut vault, r_and_p.0, r_and_p.1, owner2.person.0);
        add_member(&mut vault, r_and_p.0, r_and_p.1, lead.person.0);
        add_member(&mut vault, r_and_p.0, r_and_p.1, relay.person.0);
        add_member(&mut vault, r_and_p.0, r_and_p.1, peer.person.0);
    }
    add_member(&mut vault, other_room, other_place, lead.person.0);
    add_member(&mut vault, other_room, other_place, relay.person.0);

    let ends = Moment(vault.now() + 600_000);
    let valid_grant = give_grant(
        &mut vault,
        None,
        Holder::person(relay.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(place),
        GrantKind::Delegate { ends },
    );
    let ordinary_grant = give_grant(
        &mut vault,
        None,
        Holder::person(relay.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(place),
        GrantKind::Ordinary,
    );
    let role_grant = give_grant(
        &mut vault,
        None,
        Holder::person(relay.person),
        Some(roles::MEMBER),
        &[powers::RELAY_READ],
        Reach::At(place),
        GrantKind::Delegate { ends },
    );
    let peer_bind_grant = give_grant(
        &mut vault,
        None,
        Holder::person(peer.person),
        None,
        &[powers::RELAY_BIND],
        Reach::At(place),
        GrantKind::Ordinary,
    );
    let _ = peer_bind_grant;
    let withdrawn_grant = give_grant(
        &mut vault,
        None,
        Holder::person(relay.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(place),
        GrantKind::Delegate { ends },
    );
    take_back_grant(&mut vault, withdrawn_grant);

    // Canonical unknown-target refusal shape.
    let unknown_refusal = refused(bind_relay(
        &mut vault,
        None,
        place,
        Id::of(TEST, &[b"unknown-grant-checkin"]),
        room,
        lead.person.0,
        "route-unknown-grant",
    ));
    assert_eq!(unknown_refusal.word.as_str(), RELAY_DENIED);
    assert!(!unknown_refusal.why.is_empty());
    let canonical = (unknown_refusal.word.clone(), unknown_refusal.why.clone());

    // Establish one live route under default Check-in mode (before any `AlwaysAsk` mode row)
    // so both `phase == 0` (default Check-in) and `phase == 1` (`AlwaysAsk`) exercise live
    // duplicate-route and already-bound-grant rejection before any Check-in hold.
    let default_live_grant = give_grant(
        &mut vault,
        None,
        Holder::person(relay.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(place),
        GrantKind::Delegate { ends },
    );
    let default_second_grant = give_grant(
        &mut vault,
        None,
        Holder::person(relay.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(place),
        GrantKind::Delegate { ends },
    );
    let live_bind_ans = bind_relay(
        &mut vault,
        None,
        place,
        default_live_grant,
        room,
        lead.person.0,
        "route-default-live",
    );
    vault.done_or_confirmed(live_bind_ans, &verbs::RELAY_BIND);

    let log_place = core_vault::log::log_place();
    for phase in 0..2 {
        if phase == 1 {
            // Explicitly force `AlwaysAsk` on both `checkin.class.reversible_work` and `talk.rows`.
            for (tag, about) in [
                (
                    b"always-ask-rev".as_slice(),
                    SubjectWire::Class(REVERSIBLE_WORK),
                ),
                (
                    b"always-ask-rows".as_slice(),
                    SubjectWire::Effect(effects::ROWS),
                ),
            ] {
                let row = ModeRowWire {
                    id: Id::of(Purpose::new("checkin.mode_row"), &[tag]),
                    about,
                    at: Reach::Vault,
                    whom: WhomWire::Everyone,
                    mode: ModeWire::AlwaysAsk,
                    author: AuthorWire::PolicyHolder(owner),
                };
                let wrote = vault.owner_answer(
                    checkin_verbs::WRITE_MODE_ROW,
                    &ModeChangeWire::Put(row),
                    log_place,
                );
                vault.done_or_confirmed(wrote, &checkin_verbs::WRITE_MODE_ROW);
            }
        }

        // Non-Owner without power -> grant.missing_power (never Held).
        let no_power = refused(bind_relay(
            &mut vault,
            Some(lead.key),
            place,
            valid_grant,
            room,
            lead.person.0,
            "route-lead-bind",
        ));
        assert_eq!(no_power.word.as_str(), "grant.missing_power");

        // Non-Owner who holds a Grant naming `talk.relay.bind` -> relay.denied (never Held).
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                Some(peer.key),
                place,
                valid_grant,
                room,
                lead.person.0,
                "route-peer-with-bind-power",
            ),
            &canonical,
        );

        // Second Owner who did NOT give `valid_grant` -> relay.denied (never Held).
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                Some(owner2.key),
                place,
                valid_grant,
                room,
                lead.person.0,
                "route-second-owner",
            ),
            &canonical,
        );

        // Ordinary (non-Delegate) Grant -> relay.denied (never Held).
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                place,
                ordinary_grant,
                room,
                lead.person.0,
                "route-ordinary-grant",
            ),
            &canonical,
        );

        // Role Grant -> relay.denied (never Held).
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                place,
                role_grant,
                room,
                lead.person.0,
                "route-role-grant",
            ),
            &canonical,
        );

        // Ancestor/broader-place Grant binding a narrower child place -> relay.denied (never Held).
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                child_place,
                valid_grant,
                child_room,
                lead.person.0,
                "route-ancestor-place",
            ),
            &canonical,
        );

        // Wrong room / wrong place -> relay.denied (never Held).
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                place,
                valid_grant,
                other_room,
                lead.person.0,
                "route-wrong-room",
            ),
            &canonical,
        );
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                other_place,
                valid_grant,
                other_room,
                lead.person.0,
                "route-wrong-place",
            ),
            &canonical,
        );

        // Non-distinct lead/relay/giver and non-member lead -> relay.denied (never Held).
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                place,
                valid_grant,
                room,
                relay.person.0,
                "route-lead-eq-relay",
            ),
            &canonical,
        );
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                place,
                valid_grant,
                room,
                owner,
                "route-lead-eq-giver",
            ),
            &canonical,
        );
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                place,
                valid_grant,
                room,
                outsider_lead.person.0,
                "route-outsider-lead",
            ),
            &canonical,
        );

        // Withdrawn Grant -> relay.denied (never Held).
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                place,
                withdrawn_grant,
                room,
                lead.person.0,
                "route-withdrawn",
            ),
            &canonical,
        );

        // Live duplicate route with a second grant and already-bound live grant -> immediate
        // `relay.denied` (never `Held`) in both default Check-in mode and `AlwaysAsk` mode.
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                place,
                default_second_grant,
                room,
                lead.person.0,
                "route-default-live",
            ),
            &canonical,
        );
        assert_relay_denied_shape(
            bind_relay(
                &mut vault,
                None,
                place,
                default_live_grant,
                room,
                lead.person.0,
                "route-default-other",
            ),
            &canonical,
        );
        let pending_bind_asks = vault
            .open_asks()
            .into_iter()
            .filter(|a| a.verb.as_ref() == Some(&verbs::RELAY_BIND))
            .count();
        assert_eq!(
            pending_bind_asks, 0,
            "duplicate live route/grant must refuse before Check-in hold in phase {phase}"
        );
    }

    // Keep `talk.rows` at `AlwaysAsk` while lifting the blanket `REVERSIBLE_WORK` hold so
    // `checkin.answer` itself completes, then confirm a genuinely VALID `talk.relay.bind` STILL
    // holds under `AlwaysAsk`, approve it, and verify duplicate route and already-bound live Grant
    // refuse BEFORE Check-in!
    let rev_never = ModeRowWire {
        id: Id::of(Purpose::new("checkin.mode_row"), &[b"always-ask-rev"]),
        about: SubjectWire::Class(REVERSIBLE_WORK),
        at: Reach::Vault,
        whom: WhomWire::Everyone,
        mode: ModeWire::NeverAsk,
        author: AuthorWire::PolicyHolder(owner),
    };
    let wrote_never = vault.owner_answer(
        checkin_verbs::WRITE_MODE_ROW,
        &ModeChangeWire::Put(rev_never),
        log_place,
    );
    vault.done_or_confirmed(wrote_never, &checkin_verbs::WRITE_MODE_ROW);

    let CallAnswer::Held { held, .. } = bind_relay(
        &mut vault,
        None,
        place,
        valid_grant,
        room,
        lead.person.0,
        "route-valid-live",
    ) else {
        panic!("valid talk.relay.bind must still hold under AlwaysAsk");
    };
    let (asks_bytes, _) = done(
        vault.call(
            Some(owner2.key),
            checkin_verbs::OPEN_ASKS,
            frame_plain(&()),
            log_place,
        ),
        &checkin_verbs::OPEN_ASKS,
    );
    let asks: Vec<checkin_verbs::OpenAskSeen> = decode(&asks_bytes);
    let ask = asks
        .iter()
        .find(|a| a.verb.as_ref() == Some(&verbs::RELAY_BIND))
        .cloned()
        .unwrap_or_else(|| panic!("expected open ask for held bind {held:?}: {asks:?}"));
    done(
        vault.call(
            Some(owner2.key),
            checkin_verbs::ANSWER,
            frame_plain(&AnswerArgsWire {
                ask: ask.ask.0,
                reply: ReplyWire::ApproveOnce,
                proof: ProofKindWire::ConfirmByHand,
                effect: ask.effect,
            }),
            log_place,
        ),
        &checkin_verbs::ANSWER,
    );
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(
        refusals.is_empty(),
        "valid held bind should commit cleanly: {refusals:?}"
    );

    // With `AlwaysAsk` still active, duplicate route (on a fresh Grant) and already-bound Grant
    // MUST both refuse with `relay.denied`, NEVER `Held`.
    let second_grant = give_grant(
        &mut vault,
        None,
        Holder::person(relay.person),
        None,
        &[powers::RELAY_READ],
        Reach::At(place),
        GrantKind::Delegate { ends },
    );
    assert_relay_denied_shape(
        bind_relay(
            &mut vault,
            None,
            place,
            second_grant,
            room,
            lead.person.0,
            "route-valid-live",
        ),
        &canonical,
    );
    assert_relay_denied_shape(
        bind_relay(
            &mut vault,
            None,
            place,
            valid_grant,
            room,
            lead.person.0,
            "route-other-name",
        ),
        &canonical,
    );
}
#[test]
fn relay_read_cursors_ignore_excluded_turns_and_ties() {
    // Part A: Starting from an empty room, adding only excluded `Complete` turns across all
    // classes (including `RESTRICTED` and two excluded turns tied at the exact same `row.at`)
    // must leave the serialized `mark` completely unchanged.
    let mut f_empty = Fixture::open();
    let empty_root = post_turn(
        &mut f_empty.vault,
        None,
        f_empty.place,
        TurnPlacing {
            room: f_empty.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f_empty.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "root prompt for empty cursor invariance",
        End::Complete,
        None,
    );
    let empty_grant =
        f_empty.give_relay_read(Holder::person(f_empty.relay.person), f_empty.place, 600_000);
    let empty_binding = f_empty.bind(empty_grant, "route-empty-cursor-invariance");

    let empty_before: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f_empty.vault,
                Some(f_empty.relay.key),
                f_empty.place,
                empty_binding,
                f_empty.room,
                None,
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert!(empty_before.items.is_empty());
    assert!(empty_before.next.is_none());
    let empty_mark_before = empty_before.mark.expect("baseline empty mark");

    let _unaddressed = post_turn(
        &mut f_empty.vault,
        Some(f_empty.lead.key),
        f_empty.place,
        TurnPlacing {
            room: f_empty.room,
            thread: None,
            head: None,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "excluded broadcast",
        End::Complete,
        None,
    );
    let _foreign_audience = post_turn(
        &mut f_empty.vault,
        Some(f_empty.lead.key),
        f_empty.place,
        TurnPlacing {
            room: f_empty.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f_empty.peer.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "excluded peer-only",
        End::Complete,
        None,
    );
    let _mixed = post_turn(
        &mut f_empty.vault,
        Some(f_empty.lead.key),
        f_empty.place,
        TurnPlacing {
            room: f_empty.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![
                Addressed::Person(f_empty.owner),
                Addressed::Person(f_empty.peer.person.0),
            ],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "excluded mixed",
        End::Complete,
        None,
    );
    let _other_author = post_turn(
        &mut f_empty.vault,
        Some(f_empty.peer.key),
        f_empty.place,
        TurnPlacing {
            room: f_empty.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f_empty.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "excluded other author",
        End::Complete,
        None,
    );
    let _unlinked_hdr = post_turn(
        &mut f_empty.vault,
        Some(f_empty.lead.key),
        f_empty.place,
        TurnPlacing {
            room: f_empty.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f_empty.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "answer to ask 0000: excluded header",
        End::Complete,
        None,
    );
    let _restricted = post_turn(
        &mut f_empty.vault,
        Some(f_empty.lead.key),
        f_empty.place,
        TurnPlacing {
            room: f_empty.room,
            thread: None,
            head: Some(empty_root.turn),
            answers: None,
            addressed: vec![Addressed::Person(f_empty.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "excluded restricted",
        End::Complete,
        Some(level::RESTRICTED),
    );

    // Pin recording clock so two excluded Complete turns share the exact same `row.at`.
    let head_for_tie = current_head(&mut f_empty.vault, f_empty.room, f_empty.place);
    let tied_ts = f_empty.vault.now() + 500;
    f_empty.vault.machine.at(tied_ts);
    let tied_excl_a = post_turn(
        &mut f_empty.vault,
        Some(f_empty.lead.key),
        f_empty.place,
        TurnPlacing {
            room: f_empty.room,
            thread: None,
            head: head_for_tie,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "excluded tied one",
        End::Complete,
        None,
    );
    f_empty.vault.machine.at(tied_ts);
    let tied_excl_b = post_turn(
        &mut f_empty.vault,
        Some(f_empty.peer.key),
        f_empty.place,
        TurnPlacing {
            room: f_empty.room,
            thread: None,
            head: Some(tied_excl_a.turn),
            answers: None,
            addressed: vec![Addressed::Person(f_empty.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "excluded tied two",
        End::Complete,
        None,
    );
    let seen_a: TurnRead = decode(
        &done(
            f_empty.vault.owner_answer(
                verbs::READ_TURN,
                &ReadTurnArgs {
                    room: f_empty.room,
                    turn: tied_excl_a.turn,
                },
                f_empty.place,
            ),
            &verbs::READ_TURN,
        )
        .0,
    );
    let seen_b: TurnRead = decode(
        &done(
            f_empty.vault.owner_answer(
                verbs::READ_TURN,
                &ReadTurnArgs {
                    room: f_empty.room,
                    turn: tied_excl_b.turn,
                },
                f_empty.place,
            ),
            &verbs::READ_TURN,
        )
        .0,
    );
    assert_eq!(
        seen_a.turn.expect("tied_excl_a").row.at,
        seen_b.turn.expect("tied_excl_b").row.at,
        "excluded turns must share the exact same recording timestamp"
    );

    let empty_after: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f_empty.vault,
                Some(f_empty.relay.key),
                f_empty.place,
                empty_binding,
                f_empty.room,
                None,
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert!(empty_after.items.is_empty());
    assert!(empty_after.next.is_none());
    assert_eq!(
        empty_after.mark.as_deref(),
        Some(empty_mark_before.as_str()),
        "excluded turns (including tied timestamps) must not alter empty-poll mark"
    );
    let empty_from_mark: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f_empty.vault,
                Some(f_empty.relay.key),
                f_empty.place,
                empty_binding,
                f_empty.room,
                Some(empty_mark_before.clone()),
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert!(empty_from_mark.items.is_empty());
    assert!(empty_from_mark.next.is_none());
    assert_eq!(
        empty_from_mark.mark.as_deref(),
        Some(empty_mark_before.as_str())
    );

    // Part B: On a room with eligible items, adding excluded turns (including `RESTRICTED` and
    // multiple excluded turns tied at a later timestamp) must not alter serialized `next` or `mark`.
    let mut f = Fixture::open();
    let owner_msg = post_turn(
        &mut f.vault,
        None,
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "root prompt for paged cursor invariance",
        End::Complete,
        None,
    );
    let grant = f.give_relay_read(Holder::person(f.relay.person), f.place, 600_000);
    let binding = f.bind(grant, "route-paged-cursor-invariance");

    let ask1 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "eligible ask for cursor test",
        End::Complete,
        None,
    );
    let reply1 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "eligible reply for cursor test",
        End::Complete,
        None,
    );
    let p1_before: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                None,
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(p1_before.items.len(), 1);
    assert_eq!(p1_before.items[0].turn, ask1.turn);
    let next_before = p1_before.next.expect("page 1 next before excluded turns");
    let p2_before: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                Some(next_before.clone()),
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(p2_before.items.len(), 1);
    assert_eq!(p2_before.items[0].turn, reply1.turn);
    let final_mark_before = p2_before.mark.expect("final mark before excluded turns");

    // Add excluded turns AFTER eligible items, including RESTRICTED and two tied at the same `row.at`.
    let _late_unaddressed = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "late excluded unaddressed",
        End::Complete,
        None,
    );
    let _late_restricted = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "late excluded restricted",
        End::Complete,
        Some(level::RESTRICTED),
    );
    let head_after = current_head(&mut f.vault, f.room, f.place);
    let tied_ts2 = f.vault.now() + 500;
    f.vault.machine.at(tied_ts2);
    let tied_after_a = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: head_after,
            answers: None,
            addressed: vec![Addressed::Person(f.peer.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "late excluded tied one",
        End::Complete,
        None,
    );
    f.vault.machine.at(tied_ts2);
    let tied_after_b = post_turn(
        &mut f.vault,
        Some(f.peer.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: Some(tied_after_a.turn),
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "late excluded tied two",
        End::Complete,
        None,
    );
    let seen_after_a: TurnRead = decode(
        &done(
            f.vault.owner_answer(
                verbs::READ_TURN,
                &ReadTurnArgs {
                    room: f.room,
                    turn: tied_after_a.turn,
                },
                f.place,
            ),
            &verbs::READ_TURN,
        )
        .0,
    );
    let seen_after_b: TurnRead = decode(
        &done(
            f.vault.owner_answer(
                verbs::READ_TURN,
                &ReadTurnArgs {
                    room: f.room,
                    turn: tied_after_b.turn,
                },
                f.place,
            ),
            &verbs::READ_TURN,
        )
        .0,
    );
    assert_eq!(
        seen_after_a.turn.expect("tied_after_a").row.at,
        seen_after_b.turn.expect("tied_after_b").row.at,
        "post-eligible excluded turns must share the exact same recording timestamp"
    );

    // Re-running page 1 and page 2 must yield the exact same serialized `next` and `mark` cursors.
    let p1_after: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                None,
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(p1_after.items, p1_before.items);
    assert_eq!(
        p1_after.next.as_deref(),
        Some(next_before.as_str()),
        "excluded turns must not alter serialized next cursor"
    );
    let p2_after: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                None,
                Some(next_before),
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(p2_after.items, p2_before.items);
    assert_eq!(
        p2_after.mark.as_deref(),
        Some(final_mark_before.as_str()),
        "excluded turns must not alter serialized final mark"
    );
    let recheck: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                Some(final_mark_before.clone()),
                None,
                Some(10),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert_eq!(
        recheck.items,
        vec![RelayMailItem {
            kind: RelayMailKind::Ask,
            turn: ask1.turn,
            text: "eligible ask for cursor test".into(),
        }]
    );
    assert_eq!(recheck.mark.as_deref(), Some(final_mark_before.as_str()));
}

#[test]
fn relay_read_rows_one_paging_skips_all_excluded_classes() {
    let mut f = Fixture::open();
    let owner_msg = post_turn(
        &mut f.vault,
        None,
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.lead.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "root prompt for rows=1 exclusion coverage",
        End::Complete,
        None,
    );
    f.vault.give(
        Holder::person(f.lead.person),
        None,
        &[powers::CARRY_ANSWER, powers::JOB_END],
        Reach::At(f.place),
    );
    let grant = f.give_relay_read(Holder::person(f.relay.person), f.place, 600_000);
    let binding = f.bind(grant, "route-rows-one-all-excluded");

    let post_excluded_batch = |f: &mut Fixture, tag: &str| {
        // Mixed-audience
        post_turn(
            &mut f.vault,
            Some(f.lead.key),
            f.place,
            TurnPlacing {
                room: f.room,
                thread: None,
                head: None,
                answers: None,
                addressed: vec![
                    Addressed::Person(f.owner),
                    Addressed::Person(f.peer.person.0),
                ],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            &format!("mixed-{tag}"),
            End::Complete,
            None,
        );
        // Foreign-audience
        post_turn(
            &mut f.vault,
            Some(f.lead.key),
            f.place,
            TurnPlacing {
                room: f.room,
                thread: None,
                head: None,
                answers: None,
                addressed: vec![Addressed::Person(f.peer.person.0)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            &format!("foreign-audience-{tag}"),
            End::Complete,
            None,
        );
        // Unaddressed
        post_turn(
            &mut f.vault,
            Some(f.lead.key),
            f.place,
            TurnPlacing {
                room: f.room,
                thread: None,
                head: None,
                answers: None,
                addressed: Vec::new(),
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            &format!("unaddressed-{tag}"),
            End::Complete,
            None,
        );
        // Foreign-room
        post_turn(
            &mut f.vault,
            Some(f.lead.key),
            f.other_place,
            TurnPlacing {
                room: f.other_room,
                thread: None,
                head: None,
                answers: None,
                addressed: vec![Addressed::Person(f.owner)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            &format!("foreign-room-{tag}"),
            End::Complete,
            None,
        );
        // Other-author
        post_turn(
            &mut f.vault,
            Some(f.peer.key),
            f.place,
            TurnPlacing {
                room: f.room,
                thread: None,
                head: None,
                answers: None,
                addressed: vec![Addressed::Person(f.owner)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            &format!("other-author-{tag}"),
            End::Complete,
            None,
        );
        // Excluded request turns: carry_answer on a request note, unlinked request/ask answer
        // headers, job_end, ask_again, side-thread, and incomplete.
        let req_note = create_note(
            &mut f.vault,
            None,
            f.place,
            &format!("request: check-{tag}"),
            "run check",
            &["request", "request-job"],
            false,
        );
        let _carried = done(
            f.vault.call(
                Some(f.lead.key),
                verbs::TURN_CARRY_ANSWER,
                frame_plain(&CarryArgs {
                    room: f.room,
                    ask: req_note,
                    text: format!("carried-request-{tag}"),
                }),
                f.place,
            ),
            &verbs::TURN_CARRY_ANSWER,
        );
        post_turn(
            &mut f.vault,
            Some(f.lead.key),
            f.place,
            TurnPlacing {
                room: f.room,
                thread: None,
                head: None,
                answers: None,
                addressed: vec![Addressed::Person(f.owner)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            &format!("answer to request 0000: excluded-{tag}"),
            End::Complete,
            None,
        );
        post_turn(
            &mut f.vault,
            Some(f.lead.key),
            f.place,
            TurnPlacing {
                room: f.room,
                thread: None,
                head: None,
                answers: None,
                addressed: vec![Addressed::Person(f.owner)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            &format!("answer to ask 0000: excluded-{tag}"),
            End::Complete,
            None,
        );
        let _job_end = done(
            f.vault.call(
                Some(f.lead.key),
                verbs::TURN_JOB_END,
                frame_at(
                    &PostArgs {
                        placing: TurnPlacing {
                            room: f.room,
                            thread: None,
                            head: None,
                            answers: None,
                            addressed: vec![Addressed::Person(f.owner)],
                            once_for: None,
                            continues: None,
                            regenerates: None,
                            started_session: None,
                        },
                        parts: vec![PartArgs {
                            text: format!("job-end-{tag}"),
                            quote: None,
                        }],
                        end: End::Complete,
                        level: None,
                    },
                    f.place,
                ),
                f.place,
            ),
            &verbs::TURN_JOB_END,
        );
        let _ask_again = done(
            f.vault.call(
                Some(f.lead.key),
                verbs::TURN_ASK_AGAIN,
                frame_at(
                    &AskAgainArgs {
                        room: f.room,
                        ask: AskAgain {
                            turn: owner_msg.turn,
                            how: AskHow::MakeAgain,
                        },
                    },
                    f.place,
                ),
                f.place,
            ),
            &verbs::TURN_ASK_AGAIN,
        );
        post_turn(
            &mut f.vault,
            Some(f.lead.key),
            f.place,
            TurnPlacing {
                room: f.room,
                thread: Some(owner_msg.turn),
                head: Some(owner_msg.turn),
                answers: None,
                addressed: vec![Addressed::Person(f.owner)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            &format!("side-thread-{tag}"),
            End::Complete,
            None,
        );
        post_turn(
            &mut f.vault,
            Some(f.lead.key),
            f.place,
            TurnPlacing {
                room: f.room,
                thread: None,
                head: None,
                answers: None,
                addressed: vec![Addressed::Person(f.owner)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            &format!("incomplete-{tag}"),
            End::Incomplete,
            None,
        );
    };

    // Interleave excluded classes before, between, and after the eligible turns, leaving
    // chronological gaps so RESTRICTED turns can also sit between and after eligible turns without
    // raising the sensitivity floor of the earlier normal turns.
    let base_ts = f.vault.now() + 1_000;
    f.vault.machine.at(base_ts);
    post_excluded_batch(&mut f, "before");
    f.vault.machine.at(base_ts + 1_000);
    let ask1 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "eligible ask one",
        End::Complete,
        None,
    );
    f.vault.machine.at(base_ts + 2_000);
    post_excluded_batch(&mut f, "between-1");
    f.vault.machine.at(base_ts + 4_000);
    let reply1 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "eligible reply one",
        End::Complete,
        None,
    );
    f.vault.machine.at(base_ts + 5_000);
    post_excluded_batch(&mut f, "between-2");
    f.vault.machine.at(base_ts + 7_000);
    let reply2 = post_turn(
        &mut f.vault,
        Some(f.lead.key),
        f.place,
        TurnPlacing {
            room: f.room,
            thread: None,
            head: None,
            answers: Some(owner_msg.messages[0]),
            addressed: vec![Addressed::Person(f.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        "eligible reply two",
        End::Complete,
        None,
    );
    f.vault.machine.at(base_ts + 8_000);
    post_excluded_batch(&mut f, "after-last");

    // Place RESTRICTED excluded turns chronologically between eligible items AND after reply2.
    for (ts_offset, label, ans) in [
        (3_000u64, "restricted-between-1", None),
        (
            6_000u64,
            "restricted-between-2",
            Some(owner_msg.messages[0]),
        ),
        (
            9_000u64,
            "restricted-after-last",
            Some(owner_msg.messages[0]),
        ),
    ] {
        f.vault.machine.at(base_ts + ts_offset);
        post_turn(
            &mut f.vault,
            Some(f.lead.key),
            f.place,
            TurnPlacing {
                room: f.room,
                thread: None,
                head: None,
                answers: ans,
                addressed: vec![Addressed::Person(f.owner)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            label,
            End::Complete,
            Some(level::RESTRICTED),
        );
    }
    f.vault.machine.at(base_ts + 10_000);

    let mut collected = Vec::new();
    let mut page_tok = None;
    let mut page_count = 0usize;
    let final_mark = loop {
        let page: RelayMailPage = decode(
            &done(
                read_relay(
                    &mut f.vault,
                    Some(f.relay.key),
                    f.place,
                    binding,
                    f.room,
                    None,
                    page_tok,
                    Some(1),
                ),
                &verbs::RELAY_READ,
            )
            .0,
        );
        page_count += 1;
        assert!(page.line.is_none());
        assert_eq!(
            page.items.len(),
            1,
            "excluded turns must never consume a page slot (page {page_count})"
        );
        collected.extend(page.items);
        if let Some(next) = page.next {
            assert!(page.mark.is_none(), "non-final page must not return mark");
            assert!(
                page_count < 3,
                "trailing excluded turns must not create a spurious next continuation"
            );
            page_tok = Some(next);
        } else {
            break page.mark.expect("final page must return mark");
        }
    };

    assert_eq!(page_count, 3);
    assert_eq!(
        collected,
        vec![
            RelayMailItem {
                kind: RelayMailKind::Ask,
                turn: ask1.turn,
                text: "eligible ask one".into(),
            },
            RelayMailItem {
                kind: RelayMailKind::Text,
                turn: reply1.turn,
                text: "eligible reply one".into(),
            },
            RelayMailItem {
                kind: RelayMailKind::Text,
                turn: reply2.turn,
                text: "eligible reply two".into(),
            },
        ]
    );

    // Follow-up rows=1 poll from `final_mark` returns only open `ask1` with no spurious `next`.
    let follow_up: RelayMailPage = decode(
        &done(
            read_relay(
                &mut f.vault,
                Some(f.relay.key),
                f.place,
                binding,
                f.room,
                Some(final_mark.clone()),
                None,
                Some(1),
            ),
            &verbs::RELAY_READ,
        )
        .0,
    );
    assert!(follow_up.next.is_none());
    assert_eq!(follow_up.mark.as_deref(), Some(final_mark.as_str()));
    assert_eq!(
        follow_up.items,
        vec![RelayMailItem {
            kind: RelayMailKind::Ask,
            turn: ask1.turn,
            text: "eligible ask one".into(),
        }]
    );
}
