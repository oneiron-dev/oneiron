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
