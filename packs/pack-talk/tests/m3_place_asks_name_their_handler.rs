//! End-to-end tests for `m3-place-asks-name-their-handler`:
//! Owner-only Vault setting `talk.carry`, routing projection on `talk.read.place_asks`,
//! verified bound closure on indexed and scan paths, wait reasons in order, and live reroute.

use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember,
};
use core_gate::core_body::part_a::setting::{Change, SET as SETTING_SET};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::types::Receipt;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value};
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_pack_api::rows::store::{DocumentForm, KindDecl, ReaderRule, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version, read_input,
};
use pack_talk::forms::{
    Addressed, CarryArgs, Decision, End, Handler, ItemDecision, PartArgs, PlaceAsks, PlaceAsksArgs,
    PostArgs, Posted, RoutedAsks, TurnPlacing, WaitReason, WakeArgs, WakeLine,
};
use pack_talk::{body, declaration, keys, powers, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done, refused, setting_key_power};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("talk.m3_place_asks_name_their_handler");
const NOTES_PACK: Name = Name::new("notes");
const NOTES_NOTE: Name = Name::new("notes.note");
const NOTES_PRIVATE: Name = Name::new("notes.private_note");
const NOTES_CREATE: Name = Name::new("notes.create");
const NOTES_EFFECT: Name = Name::new("notes.rows");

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

#[derive(Clone, Copy)]
struct RoomSpec {
    room: Id,
    place: Place,
}

struct Fixture {
    vault: Vault,
    heads: BTreeMap<Id, Id>,
    owner: Id,
    home: Place,
    room_a: RoomSpec,
    room_b: RoomSpec,
    room_c: RoomSpec,
    lead_a: LetIn,
    lead_b: LetIn,
    lead_c: LetIn,
    carrier_a: LetIn,
    carrier_c: LetIn,
    fetch_r1: LetIn,
    fetch_r2: LetIn,
    queue_r: LetIn,
    picture_r: LetIn,
    publish_r: LetIn,
    outsider: LetIn,
    no_post: LetIn,
    not_in_room: LetIn,
}

fn world() -> Place {
    Place::whole_world(Id::of(TEST, &[b"world"]))
}

fn sub_place(tag: &[u8]) -> Place {
    Place {
        relationship: Axis::One(Id::of(TEST, &[tag])),
        ..world()
    }
}

fn place_key(place: &Place) -> String {
    let axis = |a: Axis| match a {
        Axis::Whole => "*".to_string(),
        Axis::One(id) => id.to_hex(),
    };
    format!(
        "{}:{}:{}:{}",
        place.world.to_hex(),
        axis(place.facet),
        axis(place.relationship),
        axis(place.project),
    )
}

fn handler_val(via: &str, accepts: &[&str], to: Option<Id>) -> Value {
    let mut m = BTreeMap::new();
    m.insert("via".into(), Value::Text(via.into()));
    m.insert(
        "accepts".into(),
        Value::List(accepts.iter().map(|s| Value::Text((*s).into())).collect()),
    );
    if let Some(person) = to {
        m.insert("to".into(), Value::Text(person.to_hex()));
    }
    Value::Map(m)
}

fn entry_val(room: Id, lead: Id, handlers: BTreeMap<String, Value>) -> Value {
    let mut m = BTreeMap::new();
    m.insert("room".into(), Value::Text(room.to_hex()));
    m.insert("lead".into(), Value::Text(lead.to_hex()));
    m.insert("handlers".into(), Value::Map(handlers));
    Value::Map(m)
}

fn owner_frame_call<T: Serialize>(
    vault: &mut Vault,
    verb: Name,
    args: &T,
    place: Place,
) -> (Vec<u8>, Receipt) {
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).expect("encode"),
        ..ActInput::default()
    };
    done(vault.owner_frame(verb.clone(), frame, place), &verb)
}

fn make_room(vault: &mut Vault, place: Place) -> RoomSpec {
    let (out, _) = owner_frame_call(vault, MAKE_ROOM, &Nothing, place);
    RoomSpec {
        room: decode(&out),
        place,
    }
}

fn add_member(vault: &mut Vault, room: RoomSpec, who: Id) {
    let add = RoomAdd {
        room: room.room,
        who,
        history: History::Full,
        role: None,
    };
    owner_frame_call(vault, ADD_TO_ROOM, &add, room.place);
}

fn remove_member(vault: &mut Vault, room: RoomSpec, who: Id) {
    owner_frame_call(
        vault,
        REMOVE_FROM_ROOM,
        &RoomMember {
            room: room.room,
            who,
        },
        room.place,
    );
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

fn make_carrier(vault: &mut Vault, label: &str, room: RoomSpec) -> LetIn {
    let carrier = make_agent(vault, label, None);
    vault.give(
        Holder::person(carrier.person),
        None,
        &[
            powers::WAKE_READ,
            powers::WAKE_TAKE,
            powers::PLACE_ASKS,
            powers::JOB_END,
            powers::CARRY_ANSWER,
        ],
        core_pack_api::decls::grant::Reach::At(room.place),
    );
    add_member(vault, room, carrier.person.0);
    carrier
}

fn signed_act_id(receipt: &Receipt) -> Id {
    receipt
        .changed
        .iter()
        .find(|k| k.table.as_str() == "vault.act")
        .and_then(|k| Id::from_stored(&k.key))
        .expect("setting.set commits a signed vault.act row")
}

impl Fixture {
    fn open() -> Fixture {
        let nd = notes_decl();
        let td = declaration();
        let mut vault = Vault::open(
            Build::default()
                .with_pack(td.clone(), body())
                .with_pack(nd.clone(), NotesFixtureBody { decl: nd.clone() }),
        );
        vault.install(&td);
        vault.install(&nd);
        vault.never_ask_for_reversible_work();
        let owner = vault.owner_person().0;
        let home = world();
        let room_a = make_room(&mut vault, sub_place(b"company-a"));
        let room_b = make_room(&mut vault, sub_place(b"company-b"));
        let room_c = make_room(&mut vault, sub_place(b"company-c"));

        let lead_a = make_agent(&mut vault, "lead-a", Some(room_a.place));
        add_member(&mut vault, room_a, lead_a.person.0);
        let lead_b = make_agent(&mut vault, "lead-b", Some(room_b.place));
        add_member(&mut vault, room_b, lead_b.person.0);
        let lead_c = make_agent(&mut vault, "lead-c", Some(room_c.place));
        add_member(&mut vault, room_c, lead_c.person.0);

        let carrier_a = make_carrier(&mut vault, "carrier-a", room_a);
        let carrier_c = make_carrier(&mut vault, "carrier-c", room_c);

        let fetch_r1 = vault.let_in("fetch-r1", Some(room_a.place));
        add_member(&mut vault, room_a, fetch_r1.person.0);
        let fetch_r2 = vault.let_in("fetch-r2", Some(room_a.place));
        add_member(&mut vault, room_a, fetch_r2.person.0);
        let queue_r = vault.let_in("queue-r", Some(room_a.place));
        add_member(&mut vault, room_a, queue_r.person.0);
        let picture_r = vault.let_in("picture-r", Some(room_a.place));
        add_member(&mut vault, room_a, picture_r.person.0);
        let publish_r = vault.let_in("publish-r", Some(room_a.place));
        add_member(&mut vault, room_a, publish_r.person.0);

        let outsider = vault.let_in("outsider", Some(room_b.place));
        add_member(&mut vault, room_b, outsider.person.0);

        let no_post = vault.let_in("no-post", None);
        vault.give(
            Holder::person(no_post.person),
            None,
            &[powers::READ],
            core_pack_api::decls::grant::Reach::At(room_a.place),
        );
        add_member(&mut vault, room_a, no_post.person.0);

        let not_in_room = vault.let_in("not-in-room", Some(room_a.place));

        Fixture {
            vault,
            heads: BTreeMap::new(),
            owner,
            home,
            room_a,
            room_b,
            room_c,
            lead_a,
            lead_b,
            lead_c,
            carrier_a,
            carrier_c,
            fetch_r1,
            fetch_r2,
            queue_r,
            picture_r,
            publish_r,
            outsider,
            no_post,
            not_in_room,
        }
    }

    fn full_handlers_a(&self) -> BTreeMap<String, Value> {
        let mut h = BTreeMap::new();
        h.insert("ask".into(), handler_val("relay", &["ask"], None));
        h.insert("job".into(), handler_val("ticket", &["job"], None));
        h.insert(
            "fetch".into(),
            handler_val("person", &["fetch"], Some(self.fetch_r1.person.0)),
        );
        h.insert(
            "queue-order".into(),
            handler_val("person", &["queue-order"], Some(self.queue_r.person.0)),
        );
        h.insert(
            "picture".into(),
            handler_val("person", &["picture"], Some(self.picture_r.person.0)),
        );
        h.insert(
            "publish".into(),
            handler_val("person", &["publish"], Some(self.publish_r.person.0)),
        );
        h
    }

    fn set_carry_owner(&mut self, map: BTreeMap<String, Value>) -> Id {
        let ans = self.vault.set_signed(None, keys::CARRY, Value::Map(map));
        let (out, receipt) = done(ans, &SETTING_SET);
        let change: Change = decode(&out);
        assert!(change.signed, "Owner setting.set must produce a signed act");
        signed_act_id(&receipt)
    }

    fn post_turn(
        &mut self,
        who: Option<LetIn>,
        room: RoomSpec,
        addressed: Vec<Id>,
        answers: Option<Id>,
        text: &str,
        end: End,
    ) -> Posted {
        let head = self.heads.get(&room.room).copied();
        let placing = TurnPlacing {
            room: room.room,
            thread: None,
            head,
            answers,
            addressed: addressed.into_iter().map(Addressed::Person).collect(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        };
        let args = PostArgs {
            placing,
            parts: vec![PartArgs {
                text: text.into(),
                quote: None,
            }],
            end,
            level: None,
        };
        let frame = ActInput {
            place: Some(room.place),
            args: postcard::to_allocvec(&args).expect("encode"),
            ..ActInput::default()
        };
        let (out, _) = done(
            self.vault
                .call(who.map(|p| p.key), verbs::TURN_POST, frame, room.place),
            &verbs::TURN_POST,
        );
        let posted: Posted = decode(&out);
        if let Some(h) = posted.head {
            self.heads.insert(room.room, h);
        }
        posted
    }

    fn post_job_end(
        &mut self,
        who: LetIn,
        room: RoomSpec,
        addressed: Vec<Id>,
        text: &str,
        end: End,
    ) -> Posted {
        let placing = TurnPlacing {
            room: room.room,
            thread: None,
            head: None,
            answers: None,
            addressed: addressed.into_iter().map(Addressed::Person).collect(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        };
        let args = PostArgs {
            placing,
            parts: vec![PartArgs {
                text: text.into(),
                quote: None,
            }],
            end,
            level: None,
        };
        let frame = ActInput {
            place: Some(room.place),
            args: postcard::to_allocvec(&args).expect("encode"),
            ..ActInput::default()
        };
        let (out, _) = done(
            self.vault
                .call(Some(who.key), verbs::TURN_JOB_END, frame, room.place),
            &verbs::TURN_JOB_END,
        );
        let posted: Posted = decode(&out);
        if let Some(h) = posted.head {
            self.heads.insert(room.room, h);
        }
        posted
    }

    fn carry_answer(&mut self, carrier: LetIn, room: RoomSpec, ask: Id, text: &str) -> Posted {
        let args = CarryArgs {
            room: room.room,
            ask,
            text: text.into(),
        };
        let frame = ActInput {
            args: postcard::to_allocvec(&args).expect("encode"),
            ..ActInput::default()
        };
        let (out, _) = done(
            self.vault.call(
                Some(carrier.key),
                verbs::TURN_CARRY_ANSWER,
                frame,
                room.place,
            ),
            &verbs::TURN_CARRY_ANSWER,
        );
        let posted: Posted = decode(&out);
        if let Some(h) = posted.head {
            self.heads.insert(room.room, h);
        }
        posted
    }

    fn create_request(
        &mut self,
        who: LetIn,
        place: Place,
        kind: &str,
        text: &str,
        writer_only: bool,
    ) -> Id {
        let clipped: String = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(120)
            .collect();
        let args = CreateNoteArgs {
            title: format!("request {kind}: {clipped}"),
            text: text.into(),
            tags: vec!["request".into(), format!("request-{kind}")],
            writer_only,
        };
        let (out, _) = done(
            self.vault.call_as(&who.key, NOTES_CREATE, &args, place),
            &NOTES_CREATE,
        );
        decode::<CreatedNote>(&out).note
    }

    fn create_note_raw(
        &mut self,
        who: LetIn,
        place: Place,
        title: &str,
        text: &str,
        tags: Vec<String>,
        writer_only: bool,
    ) -> Id {
        let args = CreateNoteArgs {
            title: title.into(),
            text: text.into(),
            tags,
            writer_only,
        };
        let (out, _) = done(
            self.vault.call_as(&who.key, NOTES_CREATE, &args, place),
            &NOTES_CREATE,
        );
        decode::<CreatedNote>(&out).note
    }

    fn read_place_asks_raw(
        &mut self,
        who: Option<LetIn>,
        place: Place,
        room: Option<Id>,
    ) -> (Vec<u8>, RoutedAsks) {
        let args = PlaceAsksArgs { room };
        let frame = ActInput {
            args: postcard::to_allocvec(&args).expect("encode"),
            ..ActInput::default()
        };
        let (bytes, _) = done(
            self.vault
                .call(who.map(|p| p.key), verbs::READ_PLACE_ASKS, frame, place),
            &verbs::READ_PLACE_ASKS,
        );
        let routed: RoutedAsks = decode(&bytes);
        (bytes, routed)
    }
}

fn run_projects_open_items_once_oldest_first(indexed: bool) {
    pack_talk::writes_room_index(indexed);
    let mut fx = Fixture::open();

    let long_prefix = "L".repeat(160);
    let job1_body = format!("{long_prefix}\nsecond line for job one: alpha-111");
    let job2_body = format!("{long_prefix}\nsecond line for job two: beta-222");

    fx.vault.machine.at(20_000);
    let ask_post = fx.post_turn(
        Some(fx.lead_a),
        fx.room_a,
        vec![fx.owner],
        None,
        "May we publish the weekly ledger?",
        End::Complete,
    );
    fx.vault.machine.at(20_000);
    let job1_id = fx.create_request(fx.lead_a, fx.room_a.place, "job", &job1_body, false);
    fx.vault.machine.at(20_000);
    let job2_id = fx.create_request(fx.lead_a, fx.room_a.place, "job", &job2_body, false);
    fx.vault.machine.at(20_000);
    let fetch_id = fx.create_request(fx.lead_a, fx.room_a.place, "fetch", "fetch page 14", false);
    fx.vault.machine.at(20_000);
    let queue_id = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "queue-order",
        "order batch 9",
        false,
    );
    fx.vault.machine.at(20_000);
    let picture_id =
        fx.create_request(fx.lead_a, fx.room_a.place, "picture", "render cover", false);
    fx.vault.machine.at(20_000);
    let publish_id = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "publish",
        "publish issue 3",
        false,
    );

    fx.vault.machine.at(19_000);
    let early_id = fx.create_request(fx.lead_a, fx.room_a.place, "fetch", "early fetch", false);
    fx.vault.machine.at(21_000);
    let late_id = fx.create_request(fx.lead_a, fx.room_a.place, "picture", "late picture", false);

    // Vault::call advances the test clock +10 ms per call, so all 7 tied items share
    // Moment(20_010).
    let mut expected = vec![
        (Moment(19_010), early_id, "fetch"),
        (Moment(20_010), ask_post.turn, "ask"),
        (Moment(20_010), job1_id, "job"),
        (Moment(20_010), job2_id, "job"),
        (Moment(20_010), fetch_id, "fetch"),
        (Moment(20_010), queue_id, "queue-order"),
        (Moment(20_010), picture_id, "picture"),
        (Moment(20_010), publish_id, "publish"),
        (Moment(21_010), late_id, "picture"),
    ];
    expected.sort_by_key(|(at, id, _)| (*at, *id));

    let (raw_unconf, unconf) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert!(unconf.decisions.is_empty());
    let old_bytes = postcard::to_allocvec(&PlaceAsks {
        items: unconf.items.clone(),
    })
    .expect("old");
    assert_eq!(
        raw_unconf, old_bytes,
        "unconfigured bytes must match PlaceAsks"
    );
    let unconf_json = serde_json::to_string(&unconf).expect("json");
    assert!(!unconf_json.contains("\"decisions\""), "{unconf_json}");

    let got_ids: Vec<(Moment, Id, &str)> = unconf
        .items
        .iter()
        .map(|i| (i.at, i.id, i.kind.as_str()))
        .collect();
    assert_eq!(
        got_ids, expected,
        "every open item once in (time, id) order"
    );

    let seen_job1 = unconf.items.iter().find(|i| i.id == job1_id).expect("job1");
    let seen_job2 = unconf.items.iter().find(|i| i.id == job2_id).expect("job2");
    assert_eq!(seen_job1.text, job1_body);
    assert_eq!(seen_job2.text, job2_body);
    assert_ne!(seen_job1.text, seen_job2.text);
    let seen_ask = unconf
        .items
        .iter()
        .find(|i| i.id == ask_post.turn)
        .expect("ask");
    assert_eq!(seen_ask.messages, ask_post.messages);
    assert_eq!(seen_ask.asker, fx.lead_a.person.0);

    let mut cfg = BTreeMap::new();
    cfg.insert(
        place_key(&fx.room_a.place),
        entry_val(fx.room_a.room, fx.lead_a.person.0, fx.full_handlers_a()),
    );
    let rev = fx.set_carry_owner(cfg);

    fx.vault.machine.at(22_000);
    for i in 0..20 {
        fx.post_turn(
            Some(fx.lead_a),
            fx.room_a,
            Vec::new(),
            None,
            &format!("status chatter {i}"),
            End::Complete,
        );
    }

    let domain_rows = |vault: &mut Vault| -> usize {
        let count = vault
            .stored_rows()
            .into_iter()
            .filter(|(k, _)| {
                let t = k.table.as_str();
                t.starts_with("talk.")
                    || t.starts_with("memory.")
                    || t.starts_with("checkin.")
                    || t.starts_with("run.")
                    || t == "vault.act"
                    || t.starts_with("setting.")
            })
            .count();
        vault.reopen();
        count
    };
    let rows_before = domain_rows(&mut fx.vault);
    let (raw_conf, conf) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    let rows_after = domain_rows(&mut fx.vault);
    assert_eq!(
        rows_before, rows_after,
        "reading place_asks must create no return, acceptance, decision or work rows"
    );

    let (prefix, tail) = postcard::take_from_bytes::<PlaceAsks>(&raw_conf).expect("prefix split");
    assert_eq!(prefix.items, conf.items);
    let tail_decisions: Vec<ItemDecision> = postcard::from_bytes(tail).expect("tail decisions");
    assert_eq!(tail_decisions, conf.decisions);
    assert_eq!(conf.items, unconf.items);
    assert_eq!(conf.decisions.len(), conf.items.len());
    for (item, dec) in conf.items.iter().zip(conf.decisions.iter()) {
        assert_eq!(dec.id, item.id);
        assert_eq!(dec.revision, Some(rev));
        assert!(matches!(
            dec.decision,
            Decision::Route { room, lead, .. }
                if room == fx.room_a.room && lead == fx.lead_a.person.0
        ));
    }

    let wake_args = WakeArgs {
        room: fx.room_a.room,
        lead: fx.lead_a.person.0,
        page: None,
        expect_entry: None,
    };
    let (wake_bytes, _) = done(
        fx.vault.call_as(
            &fx.carrier_a.key,
            verbs::WAKE_READ,
            &wake_args,
            fx.room_a.place,
        ),
        &verbs::WAKE_READ,
    );
    let wake: WakeLine = decode(&wake_bytes);
    assert_eq!(wake.line, "nothing due");
    assert!(!wake.taken);
    pack_talk::writes_room_index(true);
}

#[test]
fn place_asks_projects_open_items_once_oldest_first() {
    run_projects_open_items_once_oldest_first(true);
    run_projects_open_items_once_oldest_first(false);
}

fn run_omits_closed_foreign_and_writer_only_items(indexed: bool) {
    pack_talk::writes_room_index(indexed);
    let mut fx = Fixture::open();

    let mut cfg = BTreeMap::new();
    cfg.insert(
        place_key(&fx.room_a.place),
        entry_val(fx.room_a.room, fx.lead_a.person.0, fx.full_handlers_a()),
    );
    fx.set_carry_owner(cfg);

    fx.vault.machine.at(30_000);
    let ask_open = fx.post_turn(
        Some(fx.lead_a),
        fx.room_a,
        vec![fx.owner],
        None,
        "open ask",
        End::Complete,
    );
    let ask_closed_direct = fx.post_turn(
        Some(fx.lead_a),
        fx.room_a,
        vec![fx.owner],
        None,
        "closed directly by Owner",
        End::Complete,
    );
    let ask_closed_carried = fx.post_turn(
        Some(fx.lead_a),
        fx.room_a,
        vec![fx.owner],
        None,
        "closed via relay carry",
        End::Complete,
    );
    let ask_spoofed = fx.post_turn(
        Some(fx.lead_a),
        fx.room_a,
        vec![fx.owner],
        None,
        "must resist spoofed closure",
        End::Complete,
    );

    let long_line = "J".repeat(160);
    let job_open = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "job",
        &format!("{long_line}\njob open payload"),
        false,
    );
    let job_closed = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "job",
        &format!("{long_line}\njob closed payload"),
        false,
    );

    let fetch_open = fx.create_request(fx.lead_a, fx.room_a.place, "fetch", "open fetch", false);
    let fetch_closed =
        fx.create_request(fx.lead_a, fx.room_a.place, "fetch", "closed fetch", false);
    let private_req = fx.create_request(fx.lead_a, fx.room_a.place, "fetch", "private draft", true);

    let foreign_ask = fx.post_turn(
        Some(fx.lead_b),
        fx.room_b,
        vec![fx.owner],
        None,
        "company B ask",
        End::Complete,
    );
    let foreign_req = fx.create_request(
        fx.lead_b,
        fx.room_b.place,
        "fetch",
        "company B fetch",
        false,
    );

    // Valid closures.
    fx.post_turn(
        None,
        fx.room_a,
        vec![fx.lead_a.person.0],
        Some(ask_closed_direct.messages[0]),
        "approved directly",
        End::Complete,
    );
    fx.carry_answer(
        fx.carrier_a,
        fx.room_a,
        ask_closed_carried.turn,
        "carried yes",
    );
    fx.post_job_end(
        fx.carrier_a,
        fx.room_a,
        Vec::new(),
        &format!("job end {}: completed cleanly", job_closed.to_hex()),
        End::Complete,
    );
    fx.post_turn(
        Some(fx.fetch_r1),
        fx.room_a,
        vec![fx.lead_a.person.0],
        None,
        &format!(
            "answer to request {} (fetch): fetched page 14",
            fetch_closed.to_hex()
        ),
        End::Complete,
    );

    // Invalid / spoofed closure attempts that must leave items open.
    fx.post_turn(
        None,
        fx.room_a,
        vec![fx.lead_a.person.0],
        None,
        &format!(
            "answer to ask {} (ask): text without answers link",
            ask_spoofed.turn.to_hex()
        ),
        End::Complete,
    );
    fx.post_turn(
        Some(fx.fetch_r1),
        fx.room_a,
        vec![fx.lead_a.person.0],
        Some(ask_spoofed.messages[0]),
        "bystander answering owner ask",
        End::Complete,
    );
    fx.post_turn(
        None,
        fx.room_a,
        vec![fx.lead_a.person.0],
        Some(ask_spoofed.messages[0]),
        "incomplete owner reply",
        End::Incomplete,
    );
    fx.post_turn(
        None,
        fx.room_a,
        vec![fx.lead_a.person.0, fx.fetch_r1.person.0],
        Some(ask_spoofed.messages[0]),
        "broadcast reply",
        End::Complete,
    );
    fx.post_turn(
        Some(fx.fetch_r1),
        fx.room_a,
        vec![fx.lead_a.person.0],
        None,
        &format!(
            "answer to request {} (job): text cannot close a job",
            job_open.to_hex()
        ),
        End::Complete,
    );
    fx.post_job_end(
        fx.carrier_a,
        fx.room_a,
        Vec::new(),
        &format!("job end {}: still running", job_open.to_hex()),
        End::Incomplete,
    );
    fx.post_turn(
        Some(fx.fetch_r2),
        fx.room_a,
        vec![fx.lead_a.person.0],
        None,
        &format!(
            "answer to request {} (fetch): unauthorized receiver",
            fetch_open.to_hex()
        ),
        End::Complete,
    );
    fx.post_turn(
        Some(fx.fetch_r1),
        fx.room_a,
        vec![fx.lead_a.person.0],
        None,
        &format!(
            "answer to request {} (picture): wrong kind",
            fetch_open.to_hex()
        ),
        End::Complete,
    );
    fx.post_turn(
        Some(fx.fetch_r1),
        fx.room_a,
        vec![fx.lead_a.person.0],
        None,
        &format!(
            "answer to request {} (fetch): half done",
            fetch_open.to_hex()
        ),
        End::Incomplete,
    );
    fx.post_turn(
        Some(fx.fetch_r1),
        fx.room_a,
        vec![fx.lead_a.person.0, fx.owner],
        None,
        &format!(
            "answer to request {} (fetch): broadcast",
            fetch_open.to_hex()
        ),
        End::Complete,
    );

    let (_, seen) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    let mut got_ids: Vec<Id> = seen.items.iter().map(|i| i.id).collect();
    got_ids.sort();
    let mut want_ids = vec![ask_open.turn, ask_spoofed.turn, job_open, fetch_open];
    want_ids.sort();
    assert_eq!(
        got_ids, want_ids,
        "indexed={indexed}: only truly open items stay"
    );

    for excluded in [
        ask_closed_direct.turn,
        ask_closed_carried.turn,
        job_closed,
        fetch_closed,
        private_req,
        foreign_ask.turn,
        foreign_req,
    ] {
        assert!(
            !seen.items.iter().any(|i| i.id == excluded),
            "excluded id {excluded} appeared"
        );
    }
    pack_talk::writes_room_index(true);
}

#[test]
fn place_asks_omits_closed_foreign_and_writer_only_items() {
    run_omits_closed_foreign_and_writer_only_items(true);
    run_omits_closed_foreign_and_writer_only_items(false);
}

#[test]
fn place_asks_shows_only_matched_route_and_revision() {
    let mut fx = Fixture::open();

    let mut handlers_a = fx.full_handlers_a();
    handlers_a.insert(
        "fetch".into(),
        handler_val("person", &["fetch", "picture"], Some(fx.fetch_r1.person.0)),
    );
    let mut handlers_b = BTreeMap::new();
    handlers_b.insert(
        "fetch".into(),
        handler_val("person", &["fetch"], Some(fx.outsider.person.0)),
    );

    let mut cfg = BTreeMap::new();
    cfg.insert(
        place_key(&fx.home),
        entry_val(fx.room_c.room, fx.lead_c.person.0, BTreeMap::new()),
    );
    cfg.insert(
        place_key(&fx.room_a.place),
        entry_val(fx.room_a.room, fx.lead_a.person.0, handlers_a),
    );
    cfg.insert(
        place_key(&fx.room_b.place),
        entry_val(fx.room_b.room, fx.lead_b.person.0, handlers_b),
    );
    let rev = fx.set_carry_owner(cfg.clone());

    fx.vault.machine.at(40_000);
    let ask_id = fx
        .post_turn(
            Some(fx.lead_a),
            fx.room_a,
            vec![fx.owner],
            None,
            "owner ask",
            End::Complete,
        )
        .turn;
    let job_id = fx.create_request(fx.lead_a, fx.room_a.place, "job", "run job", false);
    let fetch_id = fx.create_request(fx.lead_a, fx.room_a.place, "fetch", "fetch data", false);
    let queue_id = fx.create_request(fx.lead_a, fx.room_a.place, "queue-order", "order", false);
    let picture_id = fx.create_request(fx.lead_a, fx.room_a.place, "picture", "draw", false);
    let publish_id = fx.create_request(fx.lead_a, fx.room_a.place, "publish", "ship", false);
    let c_req = fx.create_request(
        fx.lead_c,
        fx.room_c.place,
        "fetch",
        "unmatched place c",
        false,
    );

    let (raw, routed) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    let json = serde_json::to_string(&routed).expect("json");
    let raw_str = String::from_utf8_lossy(&raw);
    for secret in [
        fx.room_b.room.to_hex(),
        fx.lead_b.person.0.to_hex(),
        fx.outsider.person.0.to_hex(),
    ] {
        assert!(
            !json.contains(&secret),
            "other entry leaked into json: {secret}"
        );
        assert!(!raw_str.contains(&secret));
    }
    assert!(
        !json.contains("accepts"),
        "input list must not leave this read: {json}"
    );

    let by_id: BTreeMap<Id, ItemDecision> =
        routed.decisions.into_iter().map(|d| (d.id, d)).collect();
    let check_route = |id: Id, want: Handler| {
        let dec = by_id.get(&id).expect("decision for item");
        assert_eq!(dec.revision, Some(rev));
        assert_eq!(
            dec.decision,
            Decision::Route {
                room: fx.room_a.room,
                lead: fx.lead_a.person.0,
                handler: want
            }
        );
    };
    check_route(ask_id, Handler::Relay);
    check_route(job_id, Handler::Ticket);
    check_route(fetch_id, Handler::Person(fx.fetch_r1.person.0));
    check_route(queue_id, Handler::Person(fx.queue_r.person.0));
    check_route(picture_id, Handler::Person(fx.picture_r.person.0));
    check_route(publish_id, Handler::Person(fx.publish_r.person.0));

    // Ancestor world() entry must NOT match place_c; NoRule discloses no revision.
    let (_, seen_c) =
        fx.read_place_asks_raw(Some(fx.carrier_c), fx.room_c.place, Some(fx.room_c.room));
    assert_eq!(seen_c.items.len(), 1);
    assert_eq!(
        seen_c.decisions,
        vec![ItemDecision {
            id: c_req,
            revision: None,
            decision: Decision::Wait(WaitReason::NoRule),
        }]
    );

    // Only the Owner can change/authorise talk.carry:
    // lead/carrier hold no setting.set power; an ordinary setter hits setting.risky_needs_owner.
    let slot = SlotValue {
        key: keys::CARRY,
        place: SettingPlace::Vault,
        value: Value::Map(cfg.clone()),
    };
    let lead_try = fx.vault.call_signed(
        &fx.lead_a.key,
        SETTING_SET,
        &slot,
        core_vault::log::log_place(),
    );
    assert_eq!(refused(lead_try).word.as_str(), "grant.missing_power");
    let carrier_try = fx.vault.call_signed(
        &fx.carrier_a.key,
        SETTING_SET,
        &slot,
        core_vault::log::log_place(),
    );
    assert_eq!(refused(carrier_try).word.as_str(), "grant.missing_power");
    let ordinary_setter = fx.vault.let_in("ordinary-setter", None);
    fx.vault.give(
        Holder::person(ordinary_setter.person),
        None,
        &[SETTING_SET],
        core_pack_api::decls::grant::Reach::Vault,
    );
    let ordinary_try = fx.vault.call_signed(
        &ordinary_setter.key,
        SETTING_SET,
        &slot,
        core_vault::log::log_place(),
    );
    assert_eq!(
        refused(ordinary_try).word.as_str(),
        "setting.risky_needs_owner"
    );

    // A delegate holding an Owner Grant naming setting.key.talk.carry still cannot authorise
    // routing.
    let delegate = fx.vault.let_in("delegate", None);
    let key_power = setting_key_power(&keys::CARRY).expect("setting key power");
    fx.vault.give(
        Holder::person(delegate.person),
        None,
        &[SETTING_SET, key_power],
        core_pack_api::decls::grant::Reach::Vault,
    );
    let del_set = fx
        .vault
        .set_signed(Some(delegate.key), keys::CARRY, Value::Map(cfg.clone()));
    done(del_set, &SETTING_SET);
    let (_, delegated) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert!(!delegated.decisions.is_empty());
    for dec in &delegated.decisions {
        assert_eq!(
            dec.revision, None,
            "delegated revision must not be disclosed as proved"
        );
        assert_eq!(dec.decision, Decision::Wait(WaitReason::InvalidRule));
    }

    // Restore Owner-signed rule and verify a routed publish request grants no authority over a
    // held act.
    let rev_after = fx.set_carry_owner(cfg);
    let unnamed = fx
        .vault
        .let_in_agent("unnamed-agent", Some(fx.room_a.place));
    add_member(&mut fx.vault, fx.room_a, unnamed.person.0);
    let held_args = PostArgs {
        placing: TurnPlacing {
            room: fx.room_a.room,
            thread: None,
            head: fx.heads.get(&fx.room_a.room).copied(),
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: "held proposal".into(),
            quote: None,
        }],
        end: End::Complete,
        level: None,
    };
    let held_frame = ActInput {
        place: Some(fx.room_a.place),
        args: postcard::to_allocvec(&held_args).expect("encode"),
        ..ActInput::default()
    };
    let held_ans = fx.vault.call(
        Some(unnamed.key),
        verbs::TURN_POST,
        held_frame,
        fx.room_a.place,
    );
    let core_gate::types::CallAnswer::Held { held, .. } = held_ans else {
        panic!("unnamed agent write must be held");
    };
    let held_stands = |vault: &mut Vault| -> bool {
        let found = vault.stored_rows().into_iter().any(|(k, _)| {
            k.table.as_str() == "gate.held" && Id::from_stored(&k.key) == Some(held.0)
        });
        vault.reopen();
        found
    };
    assert!(held_stands(&mut fx.vault), "held act stands before read");
    let (_, after_publish_read) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert!(after_publish_read.decisions.iter().any(|d| {
        d.id == publish_id
            && d.revision == Some(rev_after)
            && d.decision
                == Decision::Route {
                    room: fx.room_a.room,
                    lead: fx.lead_a.person.0,
                    handler: Handler::Person(fx.publish_r.person.0),
                }
    }));
    assert!(
        held_stands(&mut fx.vault),
        "routing a publish request must not approve or resolve any held act"
    );
}

#[test]
fn place_asks_unrouted_item_stays_with_reason() {
    let mut fx = Fixture::open();
    fx.vault.machine.at(50_000);

    let good_ask = fx
        .post_turn(
            Some(fx.lead_a),
            fx.room_a,
            vec![fx.owner],
            None,
            "sole owner ask",
            End::Complete,
        )
        .turn;
    let multi_ask = fx
        .post_turn(
            Some(fx.lead_a),
            fx.room_a,
            vec![fx.owner, fx.fetch_r1.person.0],
            None,
            "multi audience ask",
            End::Complete,
        )
        .turn;
    let peer_ask = fx
        .post_turn(
            Some(fx.lead_a),
            fx.room_a,
            vec![fx.fetch_r1.person.0],
            None,
            "non-owner ask",
            End::Complete,
        )
        .turn;
    let non_lead_ask = fx
        .post_turn(
            Some(fx.fetch_r1),
            fx.room_a,
            vec![fx.owner],
            None,
            "ask from non-lead",
            End::Complete,
        )
        .turn;
    let incomplete_ask = fx
        .post_turn(
            Some(fx.lead_a),
            fx.room_a,
            vec![fx.owner],
            None,
            "incomplete ask",
            End::Incomplete,
        )
        .turn;
    let non_lead_req = fx.create_request(
        fx.fetch_r1,
        fx.room_a.place,
        "fetch",
        "non-lead fetch",
        false,
    );
    let ambiguous_req = fx.create_note_raw(
        fx.lead_a,
        fx.room_a.place,
        "request fetch: ambiguous",
        "two request kinds",
        vec![
            "request".into(),
            "request-fetch".into(),
            "request-picture".into(),
        ],
        false,
    );
    let picture_req = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "picture",
        "needs handler",
        false,
    );
    let fetch_req = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "fetch",
        "outsider handler",
        false,
    );
    let queue_req = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "queue-order",
        "no-post handler",
        false,
    );
    let publish_req = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "publish",
        "not-in-room handler",
        false,
    );

    let mut handlers = BTreeMap::new();
    handlers.insert("ask".into(), handler_val("relay", &["ask"], None));
    handlers.insert(
        "fetch".into(),
        handler_val("person", &["fetch"], Some(fx.outsider.person.0)),
    );
    handlers.insert(
        "queue-order".into(),
        handler_val("person", &["queue-order"], Some(fx.no_post.person.0)),
    );
    handlers.insert(
        "publish".into(),
        handler_val("person", &["publish"], Some(fx.not_in_room.person.0)),
    );
    let mut cfg = BTreeMap::new();
    cfg.insert(
        place_key(&fx.room_a.place),
        entry_val(fx.room_a.room, fx.lead_a.person.0, handlers),
    );
    let rev = fx.set_carry_owner(cfg);

    let (_, seen) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    let decs: BTreeMap<Id, ItemDecision> = seen.decisions.into_iter().map(|d| (d.id, d)).collect();

    assert_eq!(
        decs[&good_ask],
        ItemDecision {
            id: good_ask,
            revision: Some(rev),
            decision: Decision::Route {
                room: fx.room_a.room,
                lead: fx.lead_a.person.0,
                handler: Handler::Relay,
            },
        }
    );
    for bad_source in [
        multi_ask,
        peer_ask,
        non_lead_ask,
        incomplete_ask,
        non_lead_req,
        ambiguous_req,
    ] {
        assert_eq!(
            decs[&bad_source],
            ItemDecision {
                id: bad_source,
                revision: Some(rev),
                decision: Decision::Wait(WaitReason::NotEligible),
            },
            "expected NotEligible for {bad_source}"
        );
    }
    assert_eq!(
        decs[&picture_req],
        ItemDecision {
            id: picture_req,
            revision: Some(rev),
            decision: Decision::Wait(WaitReason::NoHandler),
        }
    );
    for unpermitted in [fetch_req, queue_req, publish_req] {
        assert_eq!(
            decs[&unpermitted],
            ItemDecision {
                id: unpermitted,
                revision: Some(rev),
                decision: Decision::Wait(WaitReason::NotPermitted),
            },
            "expected NotPermitted for {unpermitted}"
        );
    }

    let (_, none_room) = fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, None);
    assert!(!none_room.items.is_empty());
    for dec in &none_room.decisions {
        assert_eq!(dec.revision, Some(rev));
        assert_eq!(dec.decision, Decision::Wait(WaitReason::WrongRoom));
    }
    let (_, wrong_room) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_b.room));
    assert!(!wrong_room.items.is_empty());
    for dec in &wrong_room.decisions {
        assert_eq!(dec.revision, Some(rev));
        assert_eq!(dec.decision, Decision::Wait(WaitReason::WrongRoom));
    }

    let mut bad_handlers = BTreeMap::new();
    bad_handlers.insert("ask".into(), handler_val("ticket", &["ask"], None));
    let mut bad_cfg = BTreeMap::new();
    bad_cfg.insert(
        place_key(&fx.room_a.place),
        entry_val(fx.room_a.room, fx.lead_a.person.0, bad_handlers),
    );
    let bad_rev = fx.set_carry_owner(bad_cfg);
    let (_, malformed) = fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, None);
    for dec in &malformed.decisions {
        assert_eq!(dec.revision, Some(bad_rev));
        assert_eq!(dec.decision, Decision::Wait(WaitReason::InvalidRule));
    }
}

#[test]
fn place_asks_reroute_applies_without_restart() {
    let mut fx = Fixture::open();
    fx.vault.machine.at(60_000);

    let req = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "fetch",
        "fetch live report",
        false,
    );

    let mut cfg1 = BTreeMap::new();
    let mut h1 = BTreeMap::new();
    h1.insert(
        "fetch".into(),
        handler_val("person", &["fetch"], Some(fx.fetch_r1.person.0)),
    );
    cfg1.insert(
        place_key(&fx.room_a.place),
        entry_val(fx.room_a.room, fx.lead_a.person.0, h1),
    );
    let rev1 = fx.set_carry_owner(cfg1);

    let (_, seen1) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert_eq!(
        seen1.decisions,
        vec![ItemDecision {
            id: req,
            revision: Some(rev1),
            decision: Decision::Route {
                room: fx.room_a.room,
                lead: fx.lead_a.person.0,
                handler: Handler::Person(fx.fetch_r1.person.0),
            },
        }]
    );

    let mut cfg2 = BTreeMap::new();
    let mut h2 = BTreeMap::new();
    h2.insert(
        "fetch".into(),
        handler_val("person", &["fetch"], Some(fx.fetch_r2.person.0)),
    );
    cfg2.insert(
        place_key(&fx.room_a.place),
        entry_val(fx.room_a.room, fx.lead_a.person.0, h2),
    );
    let rev2 = fx.set_carry_owner(cfg2);
    assert_ne!(rev1, rev2);

    let (_, seen2) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert_eq!(
        seen2.decisions,
        vec![ItemDecision {
            id: req,
            revision: Some(rev2),
            decision: Decision::Route {
                room: fx.room_a.room,
                lead: fx.lead_a.person.0,
                handler: Handler::Person(fx.fetch_r2.person.0),
            },
        }]
    );

    fx.post_turn(
        Some(fx.fetch_r1),
        fx.room_a,
        vec![fx.lead_a.person.0],
        None,
        &format!(
            "answer to request {} (fetch): stale old receiver",
            req.to_hex()
        ),
        End::Complete,
    );
    let (_, still_open) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert_eq!(still_open.items.len(), 1);
    assert_eq!(still_open.items[0].id, req);

    fx.post_turn(
        Some(fx.fetch_r2),
        fx.room_a,
        vec![fx.lead_a.person.0],
        None,
        &format!(
            "answer to request {} (fetch): live report attached",
            req.to_hex()
        ),
        End::Complete,
    );
    let (empty_bytes, closed) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert!(closed.items.is_empty());
    assert!(closed.decisions.is_empty());
    assert_eq!(
        empty_bytes,
        postcard::to_allocvec(&PlaceAsks { items: Vec::new() }).expect("empty"),
        "empty results have no tail"
    );

    let req2 = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "fetch",
        "before handover",
        false,
    );
    remove_member(&mut fx.vault, fx.room_a, fx.lead_a.person.0);
    let lead_a2 = make_agent(&mut fx.vault, "lead-a2", Some(fx.room_a.place));
    add_member(&mut fx.vault, fx.room_a, lead_a2.person.0);
    let req3 = fx.create_request(lead_a2, fx.room_a.place, "fetch", "after handover", false);

    let (_, pre_handover) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert!(
        pre_handover
            .decisions
            .iter()
            .all(|d| d.decision == Decision::Wait(WaitReason::InvalidRule))
    );

    let mut cfg3 = BTreeMap::new();
    let mut h3 = BTreeMap::new();
    h3.insert(
        "fetch".into(),
        handler_val("person", &["fetch"], Some(fx.fetch_r2.person.0)),
    );
    cfg3.insert(
        place_key(&fx.room_a.place),
        entry_val(fx.room_a.room, lead_a2.person.0, h3),
    );
    let rev3 = fx.set_carry_owner(cfg3);

    let (_, post_handover) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    let by_id: BTreeMap<Id, ItemDecision> = post_handover
        .decisions
        .into_iter()
        .map(|d| (d.id, d))
        .collect();
    assert_eq!(
        by_id[&req2],
        ItemDecision {
            id: req2,
            revision: Some(rev3),
            decision: Decision::Wait(WaitReason::NotEligible),
        }
    );
    assert_eq!(
        by_id[&req3],
        ItemDecision {
            id: req3,
            revision: Some(rev3),
            decision: Decision::Route {
                room: fx.room_a.room,
                lead: lead_a2.person.0,
                handler: Handler::Person(fx.fetch_r2.person.0),
            },
        }
    );

    fx.vault.reopen();
    let (_, after_reopen) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert_eq!(after_reopen.decisions.len(), 2);
    assert!(
        after_reopen
            .decisions
            .iter()
            .all(|d| d.revision == Some(rev3))
    );

    let mut only_b = BTreeMap::new();
    only_b.insert(
        place_key(&fx.room_b.place),
        entry_val(fx.room_b.room, fx.lead_b.person.0, BTreeMap::new()),
    );
    fx.set_carry_owner(only_b);
    let (_, disabled) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert!(
        disabled
            .decisions
            .iter()
            .all(|d| d.revision.is_none() && d.decision == Decision::Wait(WaitReason::NoRule))
    );

    fx.set_carry_owner(BTreeMap::new());
    let (raw_empty_cfg, unconf_again) =
        fx.read_place_asks_raw(Some(fx.carrier_a), fx.room_a.place, Some(fx.room_a.room));
    assert!(unconf_again.decisions.is_empty());
    assert_eq!(
        raw_empty_cfg,
        postcard::to_allocvec(&PlaceAsks {
            items: unconf_again.items
        })
        .expect("old")
    );
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ViewCounts {
    gets: usize,
    scans: usize,
    scan_rows: usize,
    turn_table_scans: usize,
    turn_table_scan_rows: usize,
    message_table_scans: usize,
    message_table_scan_rows: usize,
    index_table_scans: usize,
    index_table_scan_rows: usize,
    range_scans: usize,
    range_scan_rows: usize,
    indexed_calls: usize,
    indexed_rows: usize,
}

#[derive(Clone, Default)]
struct ObservedControls {
    counts: std::sync::Arc<std::sync::Mutex<ViewCounts>>,
    legacy_asks_room: std::sync::Arc<std::sync::Mutex<Option<Id>>>,
}

impl ObservedControls {
    fn reset_counts(&self) {
        *self.counts.lock().expect("counts lock") = ViewCounts::default();
    }

    fn take_counts(&self) -> ViewCounts {
        std::mem::take(&mut *self.counts.lock().expect("counts lock"))
    }

    fn set_legacy_asks_room(&self, room: Option<Id>) {
        *self.legacy_asks_room.lock().expect("legacy lock") = room;
    }
}

struct CountingView<'a> {
    inner: &'a dyn View,
    counts: std::sync::Arc<std::sync::Mutex<ViewCounts>>,
}

impl View for CountingView<'_> {
    fn word_index(&self) -> Option<&dyn core_pack_api::rows::words::WordIndex> {
        self.inner.word_index()
    }

    fn get(
        &self,
        key: &core_pack_api::rows::store::RowKey,
    ) -> Option<core_pack_api::rows::store::Row> {
        self.counts.lock().expect("counts lock").gets += 1;
        self.inner.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
        let rows = self.inner.scan(table, prefix);
        let mut c = self.counts.lock().expect("counts lock");
        c.scans += 1;
        c.scan_rows += rows.len();
        if *table == core_pack_api::rows::conversation::TABLE_TURN {
            c.turn_table_scans += 1;
            c.turn_table_scan_rows += rows.len();
        } else if *table == core_pack_api::rows::conversation::TABLE_MESSAGE {
            c.message_table_scans += 1;
            c.message_table_scan_rows += rows.len();
        } else if *table == pack_talk::kinds::ROOM_INDEX {
            c.index_table_scans += 1;
            c.index_table_scan_rows += rows.len();
        }
        rows
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn callers_value(
        &self,
        key: &core_pack_api::rows::store::RowKey,
    ) -> Option<core_pack_api::rows::scope::ScopeValue> {
        self.inner.callers_value(key)
    }

    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.inner.kind_of(kind)
    }

    fn kept(&self, what: &[u8]) -> Option<Vec<u8>> {
        self.inner.kept(what)
    }

    fn keep(&self, what: &[u8], sum: &[u8]) {
        self.inner.keep(what, sum);
    }

    fn kept_from(&self, what: &[u8], tables: &[Name]) -> Option<Vec<u8>> {
        self.inner.kept_from(what, tables)
    }

    fn keep_from(&self, what: &[u8], tables: &[Name], value: &[u8]) {
        self.inner.keep_from(what, tables, value);
    }

    fn indexed(
        &self,
        index: &core_pack_api::rows::store::RowIndex,
        key: &[u8],
    ) -> Option<Vec<(Vec<u8>, core_pack_api::rows::store::Row)>> {
        let rows = self.inner.indexed(index, key);
        if let Some(list) = &rows {
            let mut c = self.counts.lock().expect("counts lock");
            c.indexed_calls += 1;
            c.indexed_rows += list.len();
        }
        rows
    }

    fn indexed_range(
        &self,
        index: &Name,
        lo: &[u8],
        hi: Option<&[u8]>,
        limit: usize,
        newest: bool,
    ) -> Option<Vec<(Vec<u8>, core_pack_api::rows::store::Row)>> {
        let rows = self.inner.indexed_range(index, lo, hi, limit, newest);
        if let Some(list) = &rows {
            let mut c = self.counts.lock().expect("counts lock");
            c.indexed_calls += 1;
            c.indexed_rows += list.len();
        }
        rows
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
        let rows = self.inner.scan_range(table, from, to, limit);
        let mut c = self.counts.lock().expect("counts lock");
        c.range_scans += 1;
        c.range_scan_rows += rows.len();
        rows
    }
}

fn asks_marker_key_of(room: Id) -> core_pack_api::rows::store::RowKey {
    core_pack_api::rows::store::RowKey::new(
        pack_talk::kinds::ROOM_INDEX,
        [
            pack_talk::kept_forms::conversation_row_key(room)
                .key
                .as_slice(),
            b"/index/asks",
        ]
        .concat(),
    )
}

fn job_end_prefix_of(room: Id) -> Vec<u8> {
    [
        pack_talk::kept_forms::conversation_row_key(room)
            .key
            .as_slice(),
        b"/index/j/",
    ]
    .concat()
}

fn downgrade_asks_index_batch(batch: &mut core_pack_api::rows::store::Batch, room: Id) {
    let marker_key = asks_marker_key_of(room);
    let job_end_prefix = job_end_prefix_of(room);
    let is_job_end = |key: &core_pack_api::rows::store::RowKey| {
        key.table == pack_talk::kinds::ROOM_INDEX && key.key.starts_with(&job_end_prefix)
    };
    batch.expects.retain(|exp| !is_job_end(&exp.key));
    batch.wants.retain_mut(|want| match want {
        core_pack_api::rows::store::Want::Put(draft) if is_job_end(&draft.key) => false,
        core_pack_api::rows::store::Want::Put(draft) if draft.key == marker_key => {
            draft.body = b"indexed by ask".to_vec();
            true
        }
        _ => true,
    });
}

struct ObservedTalkBody {
    inner: pack_talk::TalkBody,
    controls: ObservedControls,
}

impl CompiledBody for ObservedTalkBody {
    fn pin(&self) -> Pin {
        self.inner.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let counting = CountingView {
            inner: view,
            counts: self.controls.counts.clone(),
        };
        let mut answer = self.inner.call(name, cx, &counting, input, core)?;
        if let Some(room) = *self.controls.legacy_asks_room.lock().expect("legacy lock") {
            downgrade_asks_index_batch(&mut answer.batch, room);
        }
        Ok(answer)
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

    fn test_run(&self) -> core_pack_api::TestRun {
        self.inner.test_run()
    }

    fn read_look_up(
        &self,
        operation: &Name,
        answer: &core_pack_api::FarAnswer,
    ) -> core_pack_api::LookUpVerdict {
        self.inner.read_look_up(operation, answer)
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.inner.reads_input(verb, input)
    }
}

fn open_observed_fixture() -> (Fixture, ObservedControls) {
    let controls = ObservedControls::default();
    let nd = notes_decl();
    let td = declaration();
    let mut vault = Vault::open(
        Build::default()
            .with_pack(
                td.clone(),
                ObservedTalkBody {
                    inner: body(),
                    controls: controls.clone(),
                },
            )
            .with_pack(nd.clone(), NotesFixtureBody { decl: nd.clone() }),
    );
    vault.install(&td);
    vault.install(&nd);
    vault.never_ask_for_reversible_work();
    let owner = vault.owner_person().0;
    let home = world();
    let room_a = make_room(&mut vault, sub_place(b"company-a"));
    let room_b = make_room(&mut vault, sub_place(b"company-b"));
    let room_c = make_room(&mut vault, sub_place(b"company-c"));

    let lead_a = make_agent(&mut vault, "lead-a", Some(room_a.place));
    add_member(&mut vault, room_a, lead_a.person.0);
    let lead_b = make_agent(&mut vault, "lead-b", Some(room_b.place));
    add_member(&mut vault, room_b, lead_b.person.0);
    let lead_c = make_agent(&mut vault, "lead-c", Some(room_c.place));
    add_member(&mut vault, room_c, lead_c.person.0);

    let carrier_a = make_carrier(&mut vault, "carrier-a", room_a);
    let carrier_c = make_carrier(&mut vault, "carrier-c", room_c);

    let fetch_r1 = vault.let_in("fetch-r1", Some(room_a.place));
    add_member(&mut vault, room_a, fetch_r1.person.0);
    let fetch_r2 = vault.let_in("fetch-r2", Some(room_a.place));
    add_member(&mut vault, room_a, fetch_r2.person.0);
    let queue_r = vault.let_in("queue-r", Some(room_a.place));
    add_member(&mut vault, room_a, queue_r.person.0);
    let picture_r = vault.let_in("picture-r", Some(room_a.place));
    add_member(&mut vault, room_a, picture_r.person.0);
    let publish_r = vault.let_in("publish-r", Some(room_a.place));
    add_member(&mut vault, room_a, publish_r.person.0);

    let outsider = vault.let_in("outsider", Some(room_b.place));
    add_member(&mut vault, room_b, outsider.person.0);

    let no_post = vault.let_in("no-post", None);
    vault.give(
        Holder::person(no_post.person),
        None,
        &[powers::READ],
        core_pack_api::decls::grant::Reach::At(room_a.place),
    );
    add_member(&mut vault, room_a, no_post.person.0);

    let not_in_room = vault.let_in("not-in-room", Some(room_a.place));

    (
        Fixture {
            vault,
            heads: BTreeMap::new(),
            owner,
            home,
            room_a,
            room_b,
            room_c,
            lead_a,
            lead_b,
            lead_c,
            carrier_a,
            carrier_c,
            fetch_r1,
            fetch_r2,
            queue_r,
            picture_r,
            publish_r,
            outsider,
            no_post,
            not_in_room,
        },
        controls,
    )
}

impl Fixture {
    fn post_chatter(&mut self, room: RoomSpec, prefix: &str, count: usize) {
        for i in 0..count {
            self.post_turn(
                Some(self.lead_a),
                room,
                Vec::new(),
                None,
                &format!("{prefix} {i}"),
                End::Complete,
            );
        }
    }

    fn read_place_asks_counted(
        &mut self,
        controls: &ObservedControls,
        who: Option<LetIn>,
        place: Place,
        room: Option<Id>,
    ) -> (RoutedAsks, ViewCounts) {
        controls.reset_counts();
        let (_, routed) = self.read_place_asks_raw(who, place, room);
        (routed, controls.take_counts())
    }
}

struct MemRows {
    rows: BTreeMap<core_pack_api::rows::store::RowKey, core_pack_api::rows::store::Row>,
    seq: u64,
}

impl MemRows {
    fn new() -> Self {
        Self {
            rows: BTreeMap::new(),
            seq: 0,
        }
    }

    fn apply_batch(
        &mut self,
        batch: core_pack_api::rows::store::Batch,
        who: Id,
        when: Moment,
        act: Id,
    ) {
        for exp in &batch.expects {
            let current = self.rows.get(&exp.key).map(|r| r.version());
            match exp.is {
                core_pack_api::rows::store::Expected::Absent => {
                    assert!(
                        current.is_none(),
                        "expected absent key {:?}, found existing row",
                        exp.key
                    );
                }
                core_pack_api::rows::store::Expected::Present => {
                    assert!(
                        current.is_some(),
                        "expected present key {:?}, found absent",
                        exp.key
                    );
                }
                core_pack_api::rows::store::Expected::Version(v) => {
                    assert_eq!(
                        current,
                        Some(v),
                        "expected version mismatch on {:?}",
                        exp.key
                    );
                }
            }
        }
        let stamp = core_pack_api::rows::store::Stamp {
            who,
            when,
            basis: act,
            machine: Id::of(TEST, &[b"dual-room-machine"]),
        };
        for want in batch.wants {
            match want {
                core_pack_api::rows::store::Want::Put(draft) => {
                    let (key, row) = draft.stamped(&stamp);
                    self.rows.insert(key, row);
                }
                core_pack_api::rows::store::Want::Delete(key) => {
                    self.rows.remove(&key);
                }
                core_pack_api::rows::store::Want::Owe { .. } => {}
            }
        }
        self.seq += 1;
    }
}

impl View for MemRows {
    fn get(
        &self,
        key: &core_pack_api::rows::store::RowKey,
    ) -> Option<core_pack_api::rows::store::Row> {
        self.rows.get(key).cloned()
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
        self.rows
            .iter()
            .filter(|(k, _)| k.table == *table && k.key.starts_with(prefix))
            .map(|(k, r)| (k.key.clone(), r.clone()))
            .collect()
    }

    fn seq(&self) -> u64 {
        self.seq
    }
}

struct DualRoomCore {
    owners: Vec<Id>,
    rosters: BTreeMap<Id, Vec<Id>>,
    can_post: Vec<Id>,
    carry_value: Value,
    carry_rev: Id,
}

impl core_pack_api::rows::memory::MemoryCalls for DualRoomCore {
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &core_pack_api::rows::memory::WriteContext,
        _: core_pack_api::rows::memory::NewRecord,
    ) -> Result<
        (
            core_pack_api::rows::memory::RecordId,
            core_pack_api::rows::store::Batch,
        ),
        Refusal,
    > {
        Err(Refusal::new(Name::new("test.no_record"), "unused"))
    }

    fn archive(
        &self,
        _: &dyn View,
        _: &core_pack_api::rows::memory::WriteContext,
        _: &core_pack_api::rows::store::RowKey,
    ) -> Result<core_pack_api::rows::store::Batch, Refusal> {
        Err(Refusal::new(Name::new("test.no_archive"), "unused"))
    }

    fn put_table_row(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &core_pack_api::rows::memory::WriteContext,
        row: core_pack_api::rows::store::Draft,
        _: &[core_pack_api::rows::store::RowKey],
    ) -> Result<core_pack_api::rows::store::Batch, Refusal> {
        Ok(core_pack_api::rows::store::Batch::new().put(row))
    }

    fn read_row(
        &self,
        view: &dyn View,
        key: &core_pack_api::rows::store::RowKey,
    ) -> Option<core_pack_api::rows::store::Row> {
        view.get(key)
    }

    fn read_rows(
        &self,
        _: &dyn View,
        _: &Name,
        _: &core_pack_api::rows::memory::Filter,
        _: usize,
    ) -> Vec<core_pack_api::rows::memory::Seen> {
        Vec::new()
    }

    fn plain_search(
        &self,
        _: &dyn View,
        _: &core_pack_api::rows::memory::Query,
    ) -> Vec<core_pack_api::rows::memory::Found> {
        Vec::new()
    }
}

impl CoreCalls for DualRoomCore {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> core_pack_api::InnerCall {
        if *verb == core_pack_api::READ_ROSTER {
            let frame: ActInput = postcard::from_bytes(input).expect("roster frame");
            let q: core_pack_api::ScopeRosterQuery =
                postcard::from_bytes(&frame.args).expect("roster query");
            let roster = self
                .rosters
                .get(&q.of)
                .map(|members| core_pack_api::ScopeRoster {
                    of: q.of,
                    private_thread: false,
                    members: members
                        .iter()
                        .map(|who| core_pack_api::ScopeRosterMember {
                            who: *who,
                            agent: false,
                            label: None,
                            in_now: true,
                            role: None,
                            stretches: vec![core_pack_api::rows::scope::Window::ALWAYS],
                        })
                        .collect(),
                });
            return core_pack_api::InnerCall::Done(
                postcard::to_allocvec(&roster).expect("encode roster"),
            );
        }
        core_pack_api::InnerCall::Refused(Refusal::new(
            Name::new("test.no_verb"),
            format!("unexpected inner verb {verb}"),
        ))
    }

    fn call_port(
        &self,
        call: &core_pack_api::PortCall,
        _: &[u8],
        _: Option<&core_pack_api::BoundEnvelope>,
    ) -> core_pack_api::PortAnswer {
        core_pack_api::PortAnswer::Refused(Refusal::new(
            Name::new("test.no_port"),
            format!("unexpected port {}", call.port),
        ))
    }

    fn stage_blob(&self, _: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
        Err(Refusal::new(Name::new("test.no_blob"), "unused"))
    }

    fn read_blob(
        &self,
        _: &dyn View,
        _: &core_pack_api::rows::store::RowKey,
        _: &core_pack_api::rows::store::BlobHash,
        _: core_pack_api::rows::store::ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(Name::new("test.no_blob"), "unused"))
    }

    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        self
    }

    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(self.owners.clone())
    }

    fn setting_origin(&self, key: &Name) -> Result<core_pack_api::SettingOrigin, Refusal> {
        if *key == keys::CARRY {
            return Ok(core_pack_api::SettingOrigin {
                value: self.carry_value.clone(),
                mark: core_pack_api::decls::setting::SetBy::Risky,
                acts: vec![core_pack_api::SigningAct {
                    act: self.carry_rev,
                    at: Moment(1_000),
                    who: Holder {
                        kind: core_pack_api::decls::grant::HolderKind::Person,
                        id: self.owners[0],
                    },
                }],
            });
        }
        Err(Refusal::new(Name::new("test.no_origin"), "unused"))
    }

    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        None
    }

    fn room_has_member(&self, room: Id, person: Id) -> bool {
        self.rosters
            .get(&room)
            .is_some_and(|members| members.contains(&person))
    }

    fn person_has_own_power(&self, person: Id, power: &Name) -> bool {
        *power == powers::POST && self.can_post.contains(&person)
    }
}

struct DualRoomBench {
    talk: pack_talk::TalkBody,
    place: Place,
    room_a: Id,
    room_other: Id,
    owner: Id,
    lead: Id,
    peer: Id,
    carrier: Id,
    rev: Id,
    rows: MemRows,
    core: DualRoomCore,
    settings: BTreeMap<Name, Value>,
    heads: BTreeMap<Id, Id>,
    clock: u64,
    step: u64,
}

impl DualRoomBench {
    fn open() -> Self {
        let place = sub_place(b"dual-room-place");
        let room_a = Id::of(TEST, &[b"dual-room-a"]);
        let room_other = Id::of(TEST, &[b"dual-room-other"]);
        let owner = Id::of(TEST, &[b"dual-owner"]);
        let lead = Id::of(TEST, &[b"dual-lead"]);
        let peer = Id::of(TEST, &[b"dual-peer"]);
        let carrier = Id::of(TEST, &[b"dual-carrier"]);
        let rev = Id::of(TEST, &[b"dual-carry-rev"]);

        let mut handlers = BTreeMap::new();
        handlers.insert("ask".into(), handler_val("relay", &["ask"], None));
        let mut cfg = BTreeMap::new();
        cfg.insert(place_key(&place), entry_val(room_a, lead, handlers));
        let carry_value = Value::Map(cfg);

        let mut settings: BTreeMap<Name, Value> = declaration()
            .keys
            .into_iter()
            .map(|k| (k.name, k.default))
            .collect();
        settings.insert(keys::CARRY, carry_value.clone());

        let members = vec![owner, lead, peer, carrier];
        let mut rosters = BTreeMap::new();
        rosters.insert(room_a, members.clone());
        rosters.insert(room_other, members);

        let core = DualRoomCore {
            owners: vec![owner],
            rosters,
            can_post: vec![owner, lead, peer],
            carry_value,
            carry_rev: rev,
        };

        Self {
            talk: body(),
            place,
            room_a,
            room_other,
            owner,
            lead,
            peer,
            carrier,
            rev,
            rows: MemRows::new(),
            core,
            settings,
            heads: BTreeMap::new(),
            clock: 40_000,
            step: 0,
        }
    }

    fn next_cx(&mut self, who: Id) -> ActContext {
        self.clock += 100;
        self.step += 1;
        let actor = Holder {
            kind: core_pack_api::decls::grant::HolderKind::Person,
            id: who,
        };
        ActContext {
            actor,
            for_whom: actor,
            place: self.place,
            settings: self.settings.clone(),
            at: Moment(self.clock),
            act: Id::of(TEST, &[b"dual-act", &self.step.to_le_bytes()]),
            scope: core_pack_api::rows::scope::ScopeValue::nothing(who, Moment(self.clock)),
        }
    }

    fn try_post(
        &mut self,
        who: Id,
        room: Id,
        addressed: Vec<Id>,
        answers: Option<Id>,
        text: &str,
        end: End,
    ) -> Result<Posted, Refusal> {
        let cx = self.next_cx(who);
        let args = PostArgs {
            placing: TurnPlacing {
                room,
                thread: None,
                head: self.heads.get(&room).copied(),
                answers,
                addressed: addressed.into_iter().map(Addressed::Person).collect(),
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: text.into(),
                quote: None,
            }],
            end,
            level: None,
        };
        let input = ActInput {
            place: Some(self.place),
            args: postcard::to_allocvec(&args).expect("encode post"),
            ..ActInput::default()
        }
        .encode();
        let answer = self
            .talk
            .call(&verbs::TURN_POST, &cx, &self.rows, &input, &self.core)?;
        self.rows.apply_batch(answer.batch, who, cx.at, cx.act);
        let posted: Posted = decode(&answer.output);
        if let Some(head) = posted.head {
            self.heads.insert(room, head);
        }
        Ok(posted)
    }

    fn post(
        &mut self,
        who: Id,
        room: Id,
        addressed: Vec<Id>,
        answers: Option<Id>,
        text: &str,
        end: End,
    ) -> Posted {
        self.try_post(who, room, addressed, answers, text, end)
            .expect("post succeeds")
    }

    fn try_carry(&mut self, room: Id, ask: Id, text: &str) -> Result<Posted, Refusal> {
        let cx = self.next_cx(self.carrier);
        let args = CarryArgs {
            room,
            ask,
            text: text.into(),
        };
        let input = ActInput {
            args: postcard::to_allocvec(&args).expect("encode carry"),
            ..ActInput::default()
        }
        .encode();
        let answer = self.talk.call(
            &verbs::TURN_CARRY_ANSWER,
            &cx,
            &self.rows,
            &input,
            &self.core,
        )?;
        self.rows
            .apply_batch(answer.batch, self.carrier, cx.at, cx.act);
        let posted: Posted = decode(&answer.output);
        if let Some(head) = posted.head {
            self.heads.insert(room, head);
        }
        Ok(posted)
    }

    fn inject_cross_room_answer_turn(
        &mut self,
        who: Id,
        ans_room: Id,
        answers_msg: Id,
        mark: Option<pack_talk::forms::TurnMark>,
    ) {
        self.clock += 100;
        self.step += 1;
        let turn_id = Id::of(TEST, &[b"cross-room-turn", &self.step.to_le_bytes()]);
        let session = Id::of(TEST, &[b"cross-room-session", &self.step.to_le_bytes()]);
        let turn = pack_talk::forms::Turn {
            room: ans_room,
            session,
            author: who,
            at: Moment(self.clock),
            follows: None,
            thread: None,
            answers: Some(answers_msg),
            addressed_to: vec![self.lead],
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end: End::Complete,
            mark,
        };
        let body = pack_talk::kept_forms::turn_body(&turn, String::new(), level::PRIVATE)
            .expect("turn body");
        let draft = core_pack_api::rows::store::Draft::in_form(
            pack_talk::kept_forms::turn_row_key(ans_room, turn_id),
            core_pack_api::rows::conversation::TABLE_TURN,
            self.place,
            &body,
        )
        .expect("turn draft");
        let batch = core_pack_api::rows::store::Batch::new().put(draft);
        let act = Id::of(TEST, &[b"cross-room-act", &self.step.to_le_bytes()]);
        self.rows.apply_batch(batch, who, Moment(self.clock), act);
    }

    fn read_place_asks(&mut self, room: Option<Id>) -> RoutedAsks {
        let cx = self.next_cx(self.carrier);
        let args = PlaceAsksArgs { room };
        let input = ActInput {
            args: postcard::to_allocvec(&args).expect("encode read"),
            ..ActInput::default()
        }
        .encode();
        let answer = self
            .talk
            .call(&verbs::READ_PLACE_ASKS, &cx, &self.rows, &input, &self.core)
            .expect("read_place_asks succeeds");
        decode(&answer.output)
    }
}

fn run_non_return_room_direct_closure(indexed: bool) {
    pack_talk::writes_room_index(indexed);
    let mut b = DualRoomBench::open();

    let ask_other_owner = b.post(
        b.lead,
        b.room_other,
        vec![b.owner],
        None,
        "other room ask for Owner",
        End::Complete,
    );
    let ask_other_peer = b.post(
        b.lead,
        b.room_other,
        vec![b.peer],
        None,
        "other room ask for peer",
        End::Complete,
    );
    let ask_other_carried = b.post(
        b.lead,
        b.room_other,
        vec![b.owner],
        None,
        "other room ask with carried answer",
        End::Complete,
    );
    let ask_other_invalid = b.post(
        b.lead,
        b.room_other,
        vec![b.owner],
        None,
        "other room ask with wrong-room/invalid answers",
        End::Complete,
    );

    let ask_return_open = b.post(
        b.lead,
        b.room_a,
        vec![b.owner],
        None,
        "return room open ask",
        End::Complete,
    );
    let ask_return_direct = b.post(
        b.lead,
        b.room_a,
        vec![b.owner],
        None,
        "return room direct-closed ask",
        End::Complete,
    );
    let ask_return_carried = b.post(
        b.lead,
        b.room_a,
        vec![b.owner],
        None,
        "return room carried-closed ask",
        End::Complete,
    );

    // Before answers: all four room_other asks are open on both room: Some(room_other) and None.
    let pre_other = b.read_place_asks(Some(b.room_other));
    assert_eq!(
        pre_other.items.iter().map(|i| i.id).collect::<Vec<_>>(),
        vec![
            ask_other_owner.turn,
            ask_other_peer.turn,
            ask_other_carried.turn,
            ask_other_invalid.turn,
        ]
    );

    // Valid direct Complete answers in room_other by the addressed recipients.
    b.post(
        b.owner,
        b.room_other,
        vec![b.lead],
        Some(ask_other_owner.messages[0]),
        "direct Owner answer in room_other",
        End::Complete,
    );
    b.post(
        b.peer,
        b.room_other,
        vec![b.lead],
        Some(ask_other_peer.messages[0]),
        "direct peer answer in room_other",
        End::Complete,
    );

    // TurnMark::Carried answer in room_other must NOT close ask_other_carried.
    b.try_carry(
        b.room_other,
        ask_other_carried.turn,
        "carried reply in non-return room",
    )
    .expect("carry in room_other posts turn");

    // Cross-room post & carry attempts are refused by turn_plan / carry.
    let err_a_to_other = b
        .try_post(
            b.owner,
            b.room_a,
            vec![b.lead],
            Some(ask_other_invalid.messages[0]),
            "cross-room post from room_a",
            End::Complete,
        )
        .expect_err("cross-room post refused");
    assert_eq!(err_a_to_other.word, pack_talk::words::LINK_REFUSED);

    let err_other_to_a = b
        .try_post(
            b.owner,
            b.room_other,
            vec![b.lead],
            Some(ask_return_open.messages[0]),
            "cross-room post from room_other",
            End::Complete,
        )
        .expect_err("cross-room post refused");
    assert_eq!(err_other_to_a.word, pack_talk::words::LINK_REFUSED);

    let err_carry_cross = b
        .try_carry(b.room_other, ask_return_open.turn, "cross-room carry")
        .expect_err("cross-room carry refused");
    assert_eq!(err_carry_cross.word, pack_talk::words::NOT_AN_ASK);

    // Even if cross-room answer turns exist in the store (room_a answering room_other, or
    // room_other direct/carried answering room_a), ask_closed_bound must NOT close either ask.
    b.inject_cross_room_answer_turn(b.owner, b.room_a, ask_other_invalid.messages[0], None);
    b.inject_cross_room_answer_turn(b.owner, b.room_other, ask_return_open.messages[0], None);
    b.inject_cross_room_answer_turn(
        b.carrier,
        b.room_other,
        ask_return_open.messages[0],
        Some(pack_talk::forms::TurnMark::Carried),
    );

    // Incomplete direct reply and bystander direct reply in room_other do not close.
    b.post(
        b.owner,
        b.room_other,
        vec![b.lead],
        Some(ask_other_invalid.messages[0]),
        "incomplete Owner reply in room_other",
        End::Incomplete,
    );
    b.post(
        b.peer,
        b.room_other,
        vec![b.lead],
        Some(ask_other_invalid.messages[0]),
        "bystander reply in room_other",
        End::Complete,
    );

    // Return-room direct and carried closures remain unchanged.
    b.post(
        b.owner,
        b.room_a,
        vec![b.lead],
        Some(ask_return_direct.messages[0]),
        "direct Owner answer in room_a",
        End::Complete,
    );
    b.try_carry(b.room_a, ask_return_carried.turn, "carried reply in room_a")
        .expect("carry in room_a succeeds");

    // 1. room: Some(room_other)
    let by_other = b.read_place_asks(Some(b.room_other));
    assert_eq!(
        by_other.items.iter().map(|i| i.id).collect::<Vec<_>>(),
        vec![ask_other_carried.turn, ask_other_invalid.turn],
        "indexed={indexed}: direct Complete answers in room_other close, while carried/wrong-room stay open"
    );
    assert!(by_other.decisions.iter().all(|d| {
        d.revision == Some(b.rev) && d.decision == Decision::Wait(WaitReason::WrongRoom)
    }));

    // 2. room: None (scans BOTH room_other and room_a together at Place P)
    let by_none = b.read_place_asks(None);
    assert_eq!(
        by_none.items.iter().map(|i| i.id).collect::<Vec<_>>(),
        vec![
            ask_other_carried.turn,
            ask_other_invalid.turn,
            ask_return_open.turn,
        ],
        "indexed={indexed}: room: None closes direct-answered room_other asks and closed room_a asks, never cross-room or carried-in-other"
    );
    assert!(by_none.decisions.iter().all(|d| {
        d.revision == Some(b.rev) && d.decision == Decision::Wait(WaitReason::WrongRoom)
    }));

    // 3. room: Some(room_a)
    let by_return = b.read_place_asks(Some(b.room_a));
    assert_eq!(
        by_return.items.iter().map(|i| i.id).collect::<Vec<_>>(),
        vec![ask_return_open.turn]
    );
    assert_eq!(
        by_return.decisions,
        vec![ItemDecision {
            id: ask_return_open.turn,
            revision: Some(b.rev),
            decision: Decision::Route {
                room: b.room_a,
                lead: b.lead,
                handler: Handler::Relay,
            },
        }]
    );
    pack_talk::writes_room_index(true);
}

#[test]
fn place_asks_closes_non_return_room_ask_by_direct_answer_only() {
    run_non_return_room_direct_closure(true);
    run_non_return_room_direct_closure(false);
}

#[test]
fn place_asks_configured_indexed_read_stays_flat_as_chatter_grows() {
    pack_talk::writes_room_index(true);
    let (mut fx, controls) = open_observed_fixture();

    let mut cfg = BTreeMap::new();
    cfg.insert(
        place_key(&fx.room_a.place),
        entry_val(fx.room_a.room, fx.lead_a.person.0, fx.full_handlers_a()),
    );
    let rev = fx.set_carry_owner(cfg);

    fx.vault.machine.at(50_000);
    let ask_open = fx.post_turn(
        Some(fx.lead_a),
        fx.room_a,
        vec![fx.owner],
        None,
        "flat test open ask",
        End::Complete,
    );
    let ask_closed = fx.post_turn(
        Some(fx.lead_a),
        fx.room_a,
        vec![fx.owner],
        None,
        "flat test closed ask",
        End::Complete,
    );
    fx.post_turn(
        None,
        fx.room_a,
        vec![fx.lead_a.person.0],
        Some(ask_closed.messages[0]),
        "closed directly",
        End::Complete,
    );

    let job_open = fx.create_request(fx.lead_a, fx.room_a.place, "job", "open job", false);
    let job_closed = fx.create_request(fx.lead_a, fx.room_a.place, "job", "closed job", false);
    fx.post_job_end(
        fx.carrier_a,
        fx.room_a,
        Vec::new(),
        &format!("job end {}: finished", job_closed.to_hex()),
        End::Complete,
    );

    let fetch_open = fx.create_request(fx.lead_a, fx.room_a.place, "fetch", "open fetch", false);
    let fetch_closed =
        fx.create_request(fx.lead_a, fx.room_a.place, "fetch", "closed fetch", false);
    fx.post_turn(
        Some(fx.fetch_r1),
        fx.room_a,
        vec![fx.lead_a.person.0],
        None,
        &format!("answer to request {} (fetch): done", fetch_closed.to_hex()),
        End::Complete,
    );

    fx.post_chatter(fx.room_a, "initial chatter", 4);

    let (small_routed, counts_small) = fx.read_place_asks_counted(
        &controls,
        Some(fx.carrier_a),
        fx.room_a.place,
        Some(fx.room_a.room),
    );
    let expected_ids = vec![ask_open.turn, job_open, fetch_open];
    assert_eq!(
        small_routed.items.iter().map(|i| i.id).collect::<Vec<_>>(),
        expected_ids
    );
    assert_eq!(
        small_routed.decisions,
        vec![
            ItemDecision {
                id: ask_open.turn,
                revision: Some(rev),
                decision: Decision::Route {
                    room: fx.room_a.room,
                    lead: fx.lead_a.person.0,
                    handler: Handler::Relay,
                },
            },
            ItemDecision {
                id: job_open,
                revision: Some(rev),
                decision: Decision::Route {
                    room: fx.room_a.room,
                    lead: fx.lead_a.person.0,
                    handler: Handler::Ticket,
                },
            },
            ItemDecision {
                id: fetch_open,
                revision: Some(rev),
                decision: Decision::Route {
                    room: fx.room_a.room,
                    lead: fx.lead_a.person.0,
                    handler: Handler::Person(fx.fetch_r1.person.0),
                },
            },
        ]
    );
    assert_eq!(
        counts_small.turn_table_scans, 0,
        "configured indexed read must not fall back to TABLE_TURN whole-room scan: {counts_small:?}"
    );
    assert!(
        counts_small.index_table_scans > 0,
        "configured indexed read must query ROOM_INDEX: {counts_small:?}"
    );

    fx.post_chatter(fx.room_a, "growth chatter", 30);

    let (large_routed, counts_large) = fx.read_place_asks_counted(
        &controls,
        Some(fx.carrier_a),
        fx.room_a.place,
        Some(fx.room_a.room),
    );
    assert_eq!(large_routed.items, small_routed.items);
    assert_eq!(large_routed.decisions, small_routed.decisions);
    assert_eq!(
        counts_large, counts_small,
        "configured indexed read must stay flat in store reads/scans as chatter grows"
    );

    // Sanity check: room: None uses asks_whole and scans every turn row.
    let (_, whole_counts) =
        fx.read_place_asks_counted(&controls, Some(fx.carrier_a), fx.room_a.place, None);
    assert!(
        whole_counts.turn_table_scans >= 1 && whole_counts.turn_table_scan_rows >= 34,
        "whole-room fallback must be visible to the counter: {whole_counts:?}"
    );
}

#[test]
fn place_asks_upgrades_legacy_asks_marker_and_serves_flat_indexed_job_ends() {
    pack_talk::writes_room_index(true);
    let (mut fx, controls) = open_observed_fixture();

    let mut cfg = BTreeMap::new();
    cfg.insert(
        place_key(&fx.room_a.place),
        entry_val(fx.room_a.room, fx.lead_a.person.0, fx.full_handlers_a()),
    );
    let rev = fx.set_carry_owner(cfg);

    // Simulate a pre-existing room whose asks marker holds legacy `b"indexed by ask"` and no
    // JOB_END index entries.
    controls.set_legacy_asks_room(Some(fx.room_a.room));
    fx.vault.machine.at(60_000);
    let ask_open_pre = fx.post_turn(
        Some(fx.lead_a),
        fx.room_a,
        vec![fx.owner],
        None,
        "legacy room open ask",
        End::Complete,
    );
    let ask_closed_pre = fx.post_turn(
        Some(fx.lead_a),
        fx.room_a,
        vec![fx.owner],
        None,
        "legacy room closed ask",
        End::Complete,
    );
    fx.post_turn(
        None,
        fx.room_a,
        vec![fx.lead_a.person.0],
        Some(ask_closed_pre.messages[0]),
        "legacy direct answer",
        End::Complete,
    );

    let job_closed_pre = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "job",
        "legacy closed job",
        false,
    );
    let job_open_pre =
        fx.create_request(fx.lead_a, fx.room_a.place, "job", "legacy open job", false);
    fx.post_job_end(
        fx.carrier_a,
        fx.room_a,
        Vec::new(),
        &format!("job end {}: closed before upgrade", job_closed_pre.to_hex()),
        End::Complete,
    );

    let fetch_closed_pre = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "fetch",
        "legacy closed fetch",
        false,
    );
    fx.post_turn(
        Some(fx.fetch_r1),
        fx.room_a,
        vec![fx.lead_a.person.0],
        None,
        &format!(
            "answer to request {} (fetch): legacy done",
            fetch_closed_pre.to_hex()
        ),
        End::Complete,
    );

    // Bury the legacy JobEnd well before the room head/newest turn so a partial read_named during
    // upgrade would miss it.
    fx.post_chatter(fx.room_a, "legacy chatter", 8);
    controls.set_legacy_asks_room(None);

    let marker_key = asks_marker_key_of(fx.room_a.room);
    let job_end_prefix = job_end_prefix_of(fx.room_a.room);
    let before_rows = fx.vault.stored_rows();
    fx.vault.reopen();
    let legacy_marker = before_rows
        .iter()
        .find(|(k, _)| *k == marker_key)
        .expect("legacy asks marker row must exist");
    assert_eq!(legacy_marker.1.body.as_slice(), b"indexed by ask");
    assert!(
        before_rows
            .iter()
            .all(|(k, _)| !(k.table == pack_talk::kinds::ROOM_INDEX
                && k.key.starts_with(&job_end_prefix))),
        "legacy room must start with zero JOB_END index rows"
    );

    // Before the next post, configured place_asks still falls back cleanly and sees prior JobEnd.
    let (pre_routed, pre_counts) = fx.read_place_asks_counted(
        &controls,
        Some(fx.carrier_a),
        fx.room_a.place,
        Some(fx.room_a.room),
    );
    assert_eq!(
        pre_routed.items.iter().map(|i| i.id).collect::<Vec<_>>(),
        vec![ask_open_pre.turn, job_open_pre]
    );
    assert!(
        pre_counts.turn_table_scans >= 1,
        "legacy marker must fall back before upgrade: {pre_counts:?}"
    );

    // Next post under writes_room_index(true) upgrades cleanly without Expected::Absent conflict.
    fx.post_turn(
        Some(fx.lead_a),
        fx.room_a,
        Vec::new(),
        None,
        "upgrading post",
        End::Complete,
    );

    let after_rows = fx.vault.stored_rows();
    fx.vault.reopen();
    let upgraded_marker = after_rows
        .iter()
        .find(|(k, _)| *k == marker_key)
        .expect("upgraded asks marker row must exist");
    assert_eq!(
        upgraded_marker.1.body.as_slice(),
        b"indexed by ask and job end"
    );
    let backfilled_job_ends = after_rows
        .iter()
        .filter(|(k, _)| {
            k.table == pack_talk::kinds::ROOM_INDEX && k.key.starts_with(&job_end_prefix)
        })
        .count();
    assert_eq!(
        backfilled_job_ends, 1,
        "upgrade post must backfill prior JobEnd into ROOM_INDEX"
    );

    // New JobEnd closure after upgrade also indexes and closes accurately.
    let job_closed_post = fx.create_request(
        fx.lead_a,
        fx.room_a.place,
        "job",
        "post-upgrade closed job",
        false,
    );
    fx.post_job_end(
        fx.carrier_a,
        fx.room_a,
        Vec::new(),
        &format!("job end {}: closed after upgrade", job_closed_post.to_hex()),
        End::Complete,
    );
    fx.post_chatter(fx.room_a, "post-upgrade initial chatter", 4);

    let (after_small, counts_small) = fx.read_place_asks_counted(
        &controls,
        Some(fx.carrier_a),
        fx.room_a.place,
        Some(fx.room_a.room),
    );
    assert_eq!(
        after_small.items.iter().map(|i| i.id).collect::<Vec<_>>(),
        vec![ask_open_pre.turn, job_open_pre],
        "both prior and post-upgrade JobEnd closures must remain closed on indexed read"
    );
    assert_eq!(
        after_small.decisions,
        vec![
            ItemDecision {
                id: ask_open_pre.turn,
                revision: Some(rev),
                decision: Decision::Route {
                    room: fx.room_a.room,
                    lead: fx.lead_a.person.0,
                    handler: Handler::Relay,
                },
            },
            ItemDecision {
                id: job_open_pre,
                revision: Some(rev),
                decision: Decision::Route {
                    room: fx.room_a.room,
                    lead: fx.lead_a.person.0,
                    handler: Handler::Ticket,
                },
            },
        ]
    );
    assert_eq!(
        counts_small.turn_table_scans, 0,
        "upgraded room must serve configured place_asks from ROOM_INDEX: {counts_small:?}"
    );
    assert!(
        counts_small.index_table_scans > 0,
        "upgraded room must query ROOM_INDEX: {counts_small:?}"
    );

    fx.post_chatter(fx.room_a, "post-upgrade growth chatter", 30);

    let (after_large, counts_large) = fx.read_place_asks_counted(
        &controls,
        Some(fx.carrier_a),
        fx.room_a.place,
        Some(fx.room_a.room),
    );
    assert_eq!(after_large.items, after_small.items);
    assert_eq!(after_large.decisions, after_small.decisions);
    assert_eq!(
        counts_large, counts_small,
        "upgraded room must stay flat in store reads/scans as chatter grows"
    );
}
