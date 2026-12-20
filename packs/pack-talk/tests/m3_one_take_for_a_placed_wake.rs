//! End-to-end Gate integration tests for `m3-one-take-for-a-placed-wake`:
//! guarded `talk.wake.read` / `talk.wake.take` (`seat` tag, `Claim` / `Finish`,
//! `talk.wake.placement`, `talk.wake.slot`), optimistic concurrency between two
//! clients facing one token, and durable K1 busy/gap/per_hour limits across reopens.

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::types::{CallAnswer, CallId, Receipt};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach, pack_holder, roles};
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{DocumentForm, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, RolePreset, Undo, VerbDecl, Version, read_input,
};
use pack_talk::forms::{
    End, PartArgs, PostArgs, Posted, TurnPlacing, WakeArgs, WakeLine, WakeMark,
};
use pack_talk::kept_forms::conversation_row_key;
use pack_talk::placed::{
    Action, Binding, Claim, Finish, GuardedWake, Outcome, Win, encode_read_args, encode_take_args,
    slot_key,
};
use pack_talk::{body, declaration, keys, kinds, powers, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("talk.m3_one_take_for_a_placed_wake");
const NOTES_PACK: Name = Name::new("notes");
const NOTES_NOTE: Name = Name::new("notes.note");
const NOTES_CREATE: Name = Name::new("notes.create");
const NOTES_EFFECT: Name = Name::new("notes.rows");

const PROXY_PACK: Name = Name::new("proxy");
const PROXY_READ: Name = Name::new("proxy.wake_read");
const PROXY_TAKE: Name = Name::new("proxy.wake_take");
const PROXY_EFFECT: Name = Name::new("proxy.rows");

fn id(tag: &[u8]) -> Id {
    Id::of(TEST, &[tag])
}

fn win(tag: &[u8]) -> Win {
    Win {
        order: id(&[tag, b"-order"].concat()),
        key: id(&[tag, b"-key"].concat()),
        machine: id(&[tag, b"-machine"].concat()),
        generation: id(&[tag, b"-gen"].concat()),
        session: id(&[tag, b"-session"].concat()),
    }
}

fn lead_mark_key(room: Id, lead: Id) -> RowKey {
    let mut bytes = conversation_row_key(room).key;
    bytes.extend_from_slice(b"/wake/");
    bytes.extend_from_slice(&lead.to_stored());
    RowKey::new(kinds::WAKE_MARK, bytes)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CreateNoteArgs {
    title: String,
    text: String,
    tags: Vec<String>,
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
    d.kinds = vec![note];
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

struct NotesBody {
    decl: Declaration,
}

impl CompiledBody for NotesBody {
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
            .expect("notes verb");
        let frame = read_input(verb, &cx.place, input)?;
        let args: CreateNoteArgs = postcard::from_bytes(&frame.args).expect("note args");
        let mut fields = BTreeMap::new();
        fields.insert("kind".into(), "observation".into());
        if !args.tags.is_empty() {
            fields.insert("tags".into(), args.tags.join("\n"));
        }
        let new_entity = NewEntity {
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
        let (EntityId(note), batch) =
            core.memory()
                .put_entity(view, &self.decl.kinds[0], &wcx, new_entity)?;
        Ok(Answer {
            output: postcard::to_allocvec(&CreatedNote { note }).unwrap(),
            batch,
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _h: &Name,
        _cx: &ActContext,
        _v: &dyn View,
        _p: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Fixture pack that forwards a nested call to `talk.wake.read` or `talk.wake.take`.
fn proxy_decl() -> Declaration {
    let mut d = Declaration::new(PROXY_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: PROXY_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![
        VerbDecl::read(
            PROXY_READ,
            Name::new("proxy.form.raw"),
            Name::new("proxy.form.raw"),
        ),
        VerbDecl::write(
            PROXY_TAKE,
            Name::new("proxy.form.raw"),
            Name::new("proxy.form.raw"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[PROXY_EFFECT],
        ),
    ];
    d.grant_asked.powers = [powers::WAKE_READ, powers::WAKE_TAKE].into_iter().collect();
    d
}

struct ProxyBody {
    decl: Declaration,
}

impl CompiledBody for ProxyBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .decl
            .verbs
            .iter()
            .find(|v| v.name == *name)
            .expect("proxy verb");
        let frame = read_input(verb, &cx.place, input)?;
        let target = if name == &PROXY_READ {
            verbs::WAKE_READ
        } else {
            verbs::WAKE_TAKE
        };
        let inner_frame = ActInput {
            place: None,
            args: frame.args,
            ..ActInput::default()
        };
        match core.call_verb(&target, &inner_frame.encode()) {
            InnerCall::Done(out) => Ok(Answer {
                output: out,
                ..Answer::default()
            }),
            InnerCall::Refused(r) => Err(r),
            other => Err(Refusal::new(
                Name::new("proxy.unexpected"),
                format!("unexpected inner outcome: {other:?}"),
            )),
        }
    }
    fn hook(
        &self,
        _h: &Name,
        _cx: &ActContext,
        _v: &dyn View,
        _p: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Optional wrapper around `pack_talk::body()` to test true optimistic-concurrency races:
/// `Capture` records the `Answer` returned by `body().call(...)` and returns a refusal so
/// nothing commits; `Replay` returns that captured `Answer` unchanged to the Gate after
/// another client's commit has already landed.
#[derive(Clone, Default)]
enum RaceMode {
    #[default]
    Normal,
    Capture,
    Replay(Answer),
    DelegateTo(Holder),
}

#[derive(Clone, Default)]
struct RaceControl {
    mode: Arc<Mutex<RaceMode>>,
    captured: Arc<Mutex<Option<Answer>>>,
}

struct RaceTalkBody {
    control: RaceControl,
}

impl CompiledBody for RaceTalkBody {
    fn pin(&self) -> Pin {
        body().pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &verbs::WAKE_TAKE {
            let mode = self.control.mode.lock().unwrap().clone();
            match mode {
                RaceMode::Capture => {
                    let answer = body().call(name, cx, view, input, core)?;
                    *self.control.captured.lock().unwrap() = Some(answer);
                    *self.control.mode.lock().unwrap() = RaceMode::Normal;
                    return Err(Refusal::new(
                        pack_talk::words::NOT_BUILT,
                        "captured answer before commit for race replay",
                    ));
                }
                RaceMode::Replay(answer) => {
                    *self.control.mode.lock().unwrap() = RaceMode::Normal;
                    return Ok(answer);
                }
                RaceMode::DelegateTo(for_whom) => {
                    *self.control.mode.lock().unwrap() = RaceMode::Normal;
                    let mut delegated = cx.clone();
                    delegated.for_whom = for_whom;
                    return body().call(name, &delegated, view, input, core);
                }
                RaceMode::Normal => {}
            }
        }
        body().call(name, cx, view, input, core)
    }
    fn hook(
        &self,
        h: &Name,
        cx: &ActContext,
        view: &dyn View,
        p: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        body().hook(h, cx, view, p)
    }
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        body().reads_input(verb, input)
    }
}

struct PlacedFixture {
    vault: Vault,
    race: RaceControl,
    place: Place,
    room: Id,
    lead: LetIn,
    carrier: LetIn,
    other_carrier: LetIn,
    workload: Id,
    authority: Id,
    head: Option<Id>,
}

impl PlacedFixture {
    fn open(with_proxy: bool) -> Self {
        let race = RaceControl::default();
        let td = declaration();
        let nd = notes_decl();
        let pd = proxy_decl();
        let mut build = Build::default()
            .with_pack(
                td.clone(),
                RaceTalkBody {
                    control: race.clone(),
                },
            )
            .with_pack(nd.clone(), NotesBody { decl: nd.clone() });
        if with_proxy {
            build = build.with_pack(pd.clone(), ProxyBody { decl: pd.clone() });
        }
        let mut vault = Vault::open(build);
        vault.install(&td);
        vault.install(&nd);
        if with_proxy {
            vault.install(&pd);
            let proxy_holder = pack_holder(&PROXY_PACK);
            vault.give(
                proxy_holder,
                None,
                &[
                    powers::WAKE_READ,
                    powers::WAKE_TAKE,
                    core_pack_api::decls::grant::powers::READ,
                ],
                Reach::Vault,
            );
        }
        vault.never_ask_for_reversible_work();

        let place = Place::whole_world(id(b"world-primary"));
        let room = make_room(&mut vault, place);

        let lead = make_agent(&mut vault, "lead", Some(place));
        add_member(&mut vault, place, room, lead.person.0);

        // Carrier holds ONLY WAKE_READ and WAKE_TAKE at the place, named to the machine, in the room.
        let carrier = make_carrier(&mut vault, "carrier-issuer", place, room);
        let other_carrier = make_carrier(&mut vault, "carrier-other", place, room);
        if with_proxy {
            vault.give(
                Holder::person(carrier.person),
                None,
                &[PROXY_READ, PROXY_TAKE],
                Reach::At(place),
            );
        }

        Self {
            vault,
            race,
            place,
            room,
            lead,
            carrier,
            other_carrier,
            workload: id(b"workload-turn-v1"),
            authority: id(b"authority-rev-1"),
            head: None,
        }
    }

    fn set_clock(&mut self, gap_s: i64, per_hour: i64, deadline_s: i64) {
        let mut fields = BTreeMap::new();
        fields.insert("gap_s".into(), Value::Int(gap_s));
        fields.insert("per_hour".into(), Value::Int(per_hour));
        fields.insert("deadline_s".into(), Value::Int(deadline_s));
        let mut worlds = BTreeMap::new();
        worlds.insert(self.place.world.to_hex(), Value::Map(fields));
        let ans = self.vault.set_signed_at(
            None,
            keys::WAKE_CLOCK,
            SettingPlace::Vault,
            Value::Map(worlds),
        );
        done(ans, &Name::new("setting.set"));
    }

    fn set_placement(&mut self, authority: Id) -> Id {
        self.authority = authority;
        let val = placement_value(
            self.place.world,
            self.room,
            self.lead.person.0,
            self.carrier.person.0,
            self.workload,
            authority,
        );
        let ans = self
            .vault
            .set_signed_at(None, keys::WAKE_PLACEMENT, SettingPlace::Vault, val);
        let (_, receipt) = done(ans, &Name::new("setting.set"));
        signed_act_id(&receipt)
    }

    fn set_placement_raw(&mut self, value: Value) {
        let ans = self
            .vault
            .set_signed_at(None, keys::WAKE_PLACEMENT, SettingPlace::Vault, value);
        done(ans, &Name::new("setting.set"));
    }

    fn wake_decision(&mut self, label: &str) -> Id {
        let args = CreateNoteArgs {
            title: label.into(),
            text: format!("Owner {label} wake"),
            tags: vec!["wake-pause".into()],
        };
        let frame = ActInput {
            place: None,
            args: postcard::to_allocvec(&args).unwrap(),
            ..ActInput::default()
        };
        let (out, _) = done(
            self.vault.owner_frame(NOTES_CREATE, frame, self.place),
            &NOTES_CREATE,
        );
        decode::<CreatedNote>(&out).note
    }

    fn post_turn(&mut self, who: Option<core_secret::KeyHandle>, text: &str) -> Id {
        let post = PostArgs {
            placing: TurnPlacing {
                room: self.room,
                thread: None,
                head: self.head,
                answers: None,
                addressed: Vec::new(),
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: text.into(),
                quote: None,
            }],
            end: End::Complete,
            level: None,
        };
        let frame = ActInput {
            place: Some(self.place),
            args: postcard::to_allocvec(&post).unwrap(),
            ..ActInput::default()
        };
        let (out, _) = done(
            self.vault.call(who, verbs::TURN_POST, frame, self.place),
            &verbs::TURN_POST,
        );
        let posted: Posted = decode(&out);
        self.head = Some(posted.turn);
        posted.turn
    }

    fn wake_args(&self, page: Option<u32>) -> WakeArgs {
        WakeArgs {
            room: self.room,
            lead: self.lead.person.0,
            page,
            expect_entry: None,
        }
    }

    fn guarded_read_as(
        &mut self,
        who: Option<core_secret::KeyHandle>,
        args: WakeArgs,
    ) -> CallAnswer {
        let frame = ActInput {
            place: None,
            args: encode_read_args(&args),
            ..ActInput::default()
        };
        self.vault.call(who, verbs::WAKE_READ, frame, self.place)
    }

    fn guarded_read(&mut self, page: Option<u32>) -> GuardedWake {
        let ans = self.guarded_read_as(Some(self.carrier.key), self.wake_args(page));
        let (out, _) = done(ans, &verbs::WAKE_READ);
        decode(&out)
    }

    fn plain_read(&mut self, who: Option<core_secret::KeyHandle>, page: Option<u32>) -> WakeLine {
        let frame = ActInput {
            place: None,
            args: postcard::to_allocvec(&self.wake_args(page)).unwrap(),
            ..ActInput::default()
        };
        let (out, _) = done(
            self.vault.call(who, verbs::WAKE_READ, frame, self.place),
            &verbs::WAKE_READ,
        );
        decode(&out)
    }

    fn guarded_take_as(
        &mut self,
        who: Option<core_secret::KeyHandle>,
        args: WakeArgs,
        action: Action,
    ) -> CallAnswer {
        let frame = ActInput {
            place: None,
            args: encode_take_args(&args, &action),
            ..ActInput::default()
        };
        self.vault.call(who, verbs::WAKE_TAKE, frame, self.place)
    }

    fn guarded_take(&mut self, page: Option<u32>, action: Action) -> CallAnswer {
        self.guarded_take_as(Some(self.carrier.key), self.wake_args(page), action)
    }

    fn claim_from(&self, read: &GuardedWake, w: Win) -> Claim {
        let clock = read.line.clock.as_ref().expect("resumed clock");
        Claim {
            place: self.place,
            prior: read.line.takes,
            token: clock.due_token.clone().expect("due token"),
            entry: None,
            control: clock.stop_revision.clone(),
            revision: read.revision,
            win: w,
        }
    }

    fn rows_of_kind(&mut self, table: &Name) -> Vec<(RowKey, Row)> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows.into_iter()
            .filter(|(k, _)| k.table == *table)
            .collect()
    }

    fn mark_and_slot_snapshot(&mut self) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
        let mk = lead_mark_key(self.room, self.lead.person.0);
        let sk = slot_key(self.place.world);
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        let mark = rows
            .iter()
            .find(|(k, _)| *k == mk)
            .map(|(_, r)| r.body.clone());
        let slot = rows
            .iter()
            .find(|(k, _)| *k == sk)
            .map(|(_, r)| r.body.clone());
        (mark, slot)
    }
}

fn placement_value(
    world: Id,
    room: Id,
    lead: Id,
    carrier: Id,
    workload: Id,
    authority: Id,
) -> Value {
    let mut entry = BTreeMap::new();
    entry.insert("room".into(), Value::Text(room.to_hex()));
    entry.insert("lead".into(), Value::Text(lead.to_hex()));
    entry.insert("carrier".into(), Value::Text(carrier.to_hex()));
    entry.insert("workload".into(), Value::Text(workload.to_hex()));
    entry.insert("authority".into(), Value::Text(authority.to_hex()));
    let mut worlds = BTreeMap::new();
    worlds.insert(world.to_hex(), Value::Map(entry));
    Value::Map(worlds)
}

fn make_room(vault: &mut Vault, place: Place) -> Id {
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&Nothing).unwrap(),
        ..ActInput::default()
    };
    let (out, _) = done(vault.owner_frame(MAKE_ROOM, frame, place), &MAKE_ROOM);
    decode(&out)
}

fn add_member(vault: &mut Vault, place: Place, room: Id, who: Id) {
    let add = RoomAdd {
        room,
        who,
        history: History::Full,
        role: None,
    };
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&add).unwrap(),
        ..ActInput::default()
    };
    done(vault.owner_frame(ADD_TO_ROOM, frame, place), &ADD_TO_ROOM);
}

fn make_agent(vault: &mut Vault, label: &str, member_at: Option<Place>) -> LetIn {
    let agent = vault.let_in_agent(label, member_at);
    let machine = vault.host().gate().machine();
    let named = (agent.person.0, machine, None::<Id>);
    let ans = vault.owner_answer(NAME_AGENT, &named, core_vault::log::log_place());
    vault.done_or_confirmed(ans, &NAME_AGENT);
    agent
}

fn make_carrier(vault: &mut Vault, label: &str, place: Place, room: Id) -> LetIn {
    let carrier = make_agent(vault, label, None);
    vault.give(
        Holder::person(carrier.person),
        None,
        &[powers::WAKE_READ, powers::WAKE_TAKE],
        Reach::At(place),
    );
    add_member(vault, place, room, carrier.person.0);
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

fn did_not_win(ans: CallAnswer) {
    match ans {
        CallAnswer::Refused { .. } => {}
        CallAnswer::Done { output, receipt } => {
            let g: GuardedWake = decode(&output);
            assert!(!g.line.taken, "non-winning take must not report taken=true");
            assert!(
                receipt.changed.is_empty(),
                "non-winning take must not mutate rows"
            );
        }
        other => panic!("unexpected non-win answer: {other:?}"),
    }
}

#[test]
fn one_conditional_take_wins() {
    let mut f = PlacedFixture::open(false);
    f.set_clock(60, 3, 300);
    let rev = f.set_placement(id(b"auth-1"));
    let resume_id = f.wake_decision("resumed");
    f.post_turn(None, "owner asks the lead to check the ledger");

    // Two independent clients read the exact same due token and binding state.
    let read_a = f.guarded_read(Some(64));
    let read_b = f.guarded_read(Some(64));
    assert_eq!(read_a, read_b);
    assert_eq!(
        read_a.binding,
        Binding {
            room: f.room,
            lead: f.lead.person.0,
            carrier: f.carrier.person.0,
            workload: f.workload,
            authority: f.authority,
        }
    );
    assert_eq!(read_a.revision, rev);
    assert!(read_a.admitted);
    assert_eq!(read_a.active, None);
    assert_eq!(read_a.line.takes, 0);
    assert_eq!(
        read_a.line.clock.as_ref().unwrap().stop_revision,
        resume_id.to_hex()
    );

    let win_a = win(b"client-a");
    let win_b = win(b"client-b");
    let claim_a = f.claim_from(&read_a, win_a);
    let claim_b = f.claim_from(&read_b, win_b);

    // Client A prepares its winning Answer against snapshot S0 (captured before commit).
    *f.race.mode.lock().unwrap() = RaceMode::Capture;
    let captured_refusal = f.guarded_take(Some(64), Action::Claim(claim_a.clone()));
    assert_eq!(refused(captured_refusal).word, pack_talk::words::NOT_BUILT);
    let answer_a = f
        .race
        .captured
        .lock()
        .unwrap()
        .take()
        .expect("captured winning Answer from Client A");
    let preview_a: GuardedWake = decode(&answer_a.output);
    assert!(preview_a.line.taken);
    assert_eq!(preview_a.active, Some(win_a));

    // Client B races on the same snapshot S0 and commits FIRST.
    let (out_b, receipt_b) = done(
        f.guarded_take(Some(64), Action::Claim(claim_b)),
        &verbs::WAKE_TAKE,
    );
    let won_b: GuardedWake = decode(&out_b);
    assert!(won_b.line.taken);
    assert_eq!(won_b.line.takes, 1);
    assert_eq!(won_b.active, Some(win_b));
    assert!(!won_b.admitted);

    // Receipt.changed names BOTH the lead's mark key and the place's slot key in ONE commit.
    let expected_mark_key = lead_mark_key(f.room, f.lead.person.0);
    let expected_slot_key = slot_key(f.place.world);
    assert!(receipt_b.changed.contains(&expected_mark_key));
    assert!(receipt_b.changed.contains(&expected_slot_key));

    // Now hand Client A's captured Answer (from S0) to the Gate: stale batch MUST be refused.
    *f.race.mode.lock().unwrap() = RaceMode::Replay(answer_a);
    let stale_ans = f.guarded_take(Some(64), Action::Claim(claim_a.clone()));
    refused(stale_ans);

    // A fresh sequential Claim by Client A against the same token also fails without changing rows.
    let before = f.mark_and_slot_snapshot();
    did_not_win(f.guarded_take(Some(64), Action::Claim(claim_a)));
    assert_eq!(f.mark_and_slot_snapshot(), before);

    // Owner's plain talk.wake.read sees the exact same mark advanced by the guarded take.
    let owner_plain = f.plain_read(None, Some(64));
    assert_eq!(owner_plain.takes, 1);
    assert!(!owner_plain.taken);

    // Verify exact stored rows in the closed vault's store.
    let marks = f.rows_of_kind(&kinds::WAKE_MARK);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].0, expected_mark_key);
    let stored_mark: WakeMark = decode(&marks[0].1.body);
    assert_eq!(stored_mark.by, f.carrier.person.0);
    assert_eq!(stored_mark.takes, 1);

    let slots = f.rows_of_kind(&kinds::WAKE_SLOT);
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].0, expected_slot_key);
    assert_eq!(slots[0].1.place, f.place);
    assert_eq!(slots[0].1.place.world, f.place.world);

    // Same named CallId on a guarded read retrieves the exact same outcome.
    let read_call_id = CallId::of(&[b"idempotent-guarded-read"]);
    let read_input = ActInput {
        place: None,
        args: encode_read_args(&f.wake_args(Some(64))),
        ..ActInput::default()
    }
    .encode();
    let (idemp_out1, _) = done(
        f.vault
            .host()
            .call_with_this_machines_key(
                read_call_id,
                verbs::WAKE_READ,
                read_input.clone(),
                f.place,
            )
            .expect("owner key signs"),
        &verbs::WAKE_READ,
    );
    let (idemp_out2, _) = done(
        f.vault
            .host()
            .call_with_this_machines_key(read_call_id, verbs::WAKE_READ, read_input, f.place)
            .expect("owner key signs"),
        &verbs::WAKE_READ,
    );
    assert_eq!(idemp_out1, idemp_out2);

    // Finish win_b cleanly with NotSent; verify mark is untouched, slot is closed, and a
    // second Finish call cannot reuse the receipt as another release.
    f.post_turn(None, "another owner turn while win_b is active");
    let after_read = f.guarded_read(Some(64));
    assert_eq!(after_read.active, Some(win_b));
    assert!(!after_read.admitted);

    let (first_out, first_rcpt) = done(
        f.guarded_take(
            Some(64),
            Action::Finish(Finish {
                win: win_b,
                outcome: Outcome::NotSent,
            }),
        ),
        &verbs::WAKE_TAKE,
    );
    let finished: GuardedWake = decode(&first_out);
    assert_eq!(finished.active, None);
    assert!(finished.admitted);
    assert!(!first_rcpt.changed.contains(&expected_mark_key));
    assert!(first_rcpt.changed.contains(&expected_slot_key));

    let snap_after_finish = f.mark_and_slot_snapshot();
    did_not_win(f.guarded_take(
        Some(64),
        Action::Finish(Finish {
            win: win_b,
            outcome: Outcome::NotSent,
        }),
    ));
    assert_eq!(f.mark_and_slot_snapshot(), snap_after_finish);
}

#[test]
fn place_limits_survive_a_new_client() {
    let mut f = PlacedFixture::open(false);
    f.vault.machine.at(1_000_000);
    f.set_clock(60, 2, 300);
    f.set_placement(id(b"auth-limits-1"));
    f.wake_decision("resumed");

    // 1. Client A wins on Turn 1.
    f.post_turn(None, "turn 1 for placed wake");
    let r1 = f.guarded_read(Some(64));
    assert!(r1.admitted);
    let win1 = win(b"worker-1");
    let (out1, rcpt1) = done(
        f.guarded_take(Some(64), Action::Claim(f.claim_from(&r1, win1))),
        &verbs::WAKE_TAKE,
    );
    let w1: GuardedWake = decode(&out1);
    assert!(w1.line.taken && w1.line.takes == 1 && w1.active == Some(win1));
    let start1_ms = rcpt1.at.0;

    // 2. Close & reopen vault; a brand-new client B sees busy and cannot claim Turn 2,
    // even if time advances far past deadline_s (no timeout steals a slot).
    f.post_turn(None, "turn 2 while worker 1 is busy");
    f.vault.reopen();
    f.vault.machine.at(start1_ms + 600_000);
    let r_busy = f.guarded_read(Some(64));
    assert_eq!(r_busy.active, Some(win1));
    assert!(!r_busy.admitted);
    let snap = f.mark_and_slot_snapshot();
    did_not_win(f.guarded_take(
        Some(64),
        Action::Claim(f.claim_from(&r_busy, win(b"worker-2-while-busy"))),
    ));
    assert_eq!(f.mark_and_slot_snapshot(), snap);

    // 3. Lead posts a real turn; Finish closes win1 with verified turn + immutable SHA-1.
    let lead_turn = f.post_turn(Some(f.lead.key), "lead completed turn 1");
    let end1_ms = f.vault.now();
    let repo_sha = "a".repeat(40);
    let (fin1_out, fin1_rcpt) = done(
        f.guarded_take(
            Some(64),
            Action::Finish(Finish {
                win: win1,
                outcome: Outcome::Ended {
                    started_ms: end1_ms,
                    ended_ms: end1_ms,
                    empty_tree: true,
                    complete: true,
                    turn: Some(lead_turn),
                    repo: Some(repo_sha),
                },
            }),
        ),
        &verbs::WAKE_TAKE,
    );
    let fin1: GuardedWake = decode(&fin1_out);
    assert_eq!(fin1.active, None);
    assert!(
        !fin1.admitted,
        "immediately inside 60s gap from reconciled start"
    );
    assert_eq!(fin1.line.takes, 1, "Finish never advances WakeMark");
    assert!(
        !fin1_rcpt
            .changed
            .contains(&lead_mark_key(f.room, f.lead.person.0))
    );

    // 4. Close & reopen inside the gap (59s after start): new client is still blocked by gap.
    f.vault.reopen();
    f.vault.machine.at(end1_ms + 59_000);
    let r_gap = f.guarded_read(Some(64));
    assert_eq!(r_gap.active, None);
    assert!(!r_gap.admitted);
    let snap = f.mark_and_slot_snapshot();
    did_not_win(f.guarded_take(
        Some(64),
        Action::Claim(f.claim_from(&r_gap, win(b"worker-2-in-gap"))),
    ));
    assert_eq!(f.mark_and_slot_snapshot(), snap);

    // 5. Advance to exact gap boundary (60s after start), reopen: new client wins Turn 2!
    f.vault.reopen();
    f.vault.machine.at(end1_ms + 60_000);
    let r2 = f.guarded_read(Some(64));
    assert!(r2.admitted);
    let win2 = win(b"worker-2");
    let (out2, rcpt2) = done(
        f.guarded_take(Some(64), Action::Claim(f.claim_from(&r2, win2))),
        &verbs::WAKE_TAKE,
    );
    let w2: GuardedWake = decode(&out2);
    assert!(w2.line.taken && w2.line.takes == 2 && w2.active == Some(win2));
    let start2_ms = rcpt2.at.0;

    // Close win2 cleanly.
    done(
        f.guarded_take(
            Some(64),
            Action::Finish(Finish {
                win: win2,
                outcome: Outcome::Ended {
                    started_ms: start2_ms,
                    ended_ms: start2_ms,
                    empty_tree: true,
                    complete: true,
                    turn: None,
                    repo: None,
                },
            }),
        ),
        &verbs::WAKE_TAKE,
    );

    // 6. per_hour = 2 is now exhausted. Advance past gap (start2 + 60s), reopen:
    // new client is blocked by per_hour cap until start1 ages out of 3,600,000 ms!
    f.post_turn(None, "turn 3 after 2 starts this hour");
    f.vault.reopen();
    f.vault.machine.at(start2_ms + 60_000);
    let r_cap = f.guarded_read(Some(64));
    assert_eq!(r_cap.active, None);
    assert!(!r_cap.admitted);
    let snap = f.mark_and_slot_snapshot();
    did_not_win(f.guarded_take(
        Some(64),
        Action::Claim(f.claim_from(&r_cap, win(b"worker-3-over-cap"))),
    ));
    assert_eq!(f.mark_and_slot_snapshot(), snap);

    // Profile change well inside the 1-hour window: Owner raises per_hour to 3 -> immediately
    // admitted after reopen; then lowers per_hour back to 2 -> blocked again!
    f.vault.machine.at(end1_ms + 3_500_000);
    f.set_clock(60, 3, 300);
    f.vault.reopen();
    let r_raised = f.guarded_read(Some(64));
    assert!(r_raised.admitted);
    f.set_clock(60, 2, 300);
    f.vault.reopen();
    let r_lowered = f.guarded_read(Some(64));
    assert!(!r_lowered.admitted);

    // Still blocked right before the 3,600,000 ms window expires (vault.call steps +10ms).
    f.vault.machine.at(end1_ms + 3_599_980);
    let r_cap_edge = f.guarded_read(Some(64));
    assert!(!r_cap_edge.admitted);

    // 7. At exact 3,600,000 ms after first confirmed start, reopen: admitted and wins!
    f.vault.reopen();
    f.vault.machine.at(end1_ms + 3_600_000);
    let r3 = f.guarded_read(Some(64));
    assert!(r3.admitted);
    let win3 = win(b"worker-3");
    let (out3, _) = done(
        f.guarded_take(Some(64), Action::Claim(f.claim_from(&r3, win3))),
        &verbs::WAKE_TAKE,
    );
    let w3: GuardedWake = decode(&out3);
    assert!(w3.line.taken && w3.line.takes == 3 && w3.active == Some(win3));
}

#[test]
fn finish_outcomes_preserve_last_complete_and_never_steal_unknown_slots() {
    let mut f = PlacedFixture::open(false);
    f.vault.machine.at(2_000_000);
    f.set_clock(60, 1, 300);
    f.set_placement(id(b"auth-finish"));
    f.wake_decision("resumed");

    // Win 1 -> NotSent removes provisional debit so Win 2 is immediately admitted (even with per_hour=1).
    f.post_turn(None, "turn 1");
    let r1 = f.guarded_read(Some(64));
    let win1 = win(b"win-1");
    done(
        f.guarded_take(Some(64), Action::Claim(f.claim_from(&r1, win1))),
        &verbs::WAKE_TAKE,
    );
    let (ns_out, _) = done(
        f.guarded_take(
            Some(64),
            Action::Finish(Finish {
                win: win1,
                outcome: Outcome::NotSent,
            }),
        ),
        &verbs::WAKE_TAKE,
    );
    let ns: GuardedWake = decode(&ns_out);
    assert_eq!(ns.active, None);
    assert!(ns.admitted, "NotSent removes provisional debit");
    assert!(ns.last_complete.is_none());
    assert_eq!(
        ns.last_failure.as_ref().map(|r| &r.outcome),
        Some(&Outcome::NotSent)
    );

    // Win 2 -> Complete Ended with verified lead turn & SHA-256 repo revision sets last_complete.
    let owner_turn = f.post_turn(None, "turn 2");
    let r2 = f.guarded_read(Some(64));
    assert!(r2.admitted);
    let win2 = win(b"win-2");
    let (_, rcpt2) = done(
        f.guarded_take(Some(64), Action::Claim(f.claim_from(&r2, win2))),
        &verbs::WAKE_TAKE,
    );
    let lead_turn = f.post_turn(Some(f.lead.key), "lead answer 2");
    let sha256 = "f".repeat(64);
    let t2 = rcpt2.at.0;

    // Invalid finish checks: wrong win, Owner's turn instead of lead's, mutable repo ref, future time.
    let snap = f.mark_and_slot_snapshot();
    refused(f.guarded_take(
        Some(64),
        Action::Finish(Finish {
            win: win(b"wrong-win"),
            outcome: Outcome::NotSent,
        }),
    ));
    assert_eq!(f.mark_and_slot_snapshot(), snap);

    refused(f.guarded_take(
        Some(64),
        Action::Finish(Finish {
            win: win2,
            outcome: Outcome::Ended {
                started_ms: t2,
                ended_ms: t2,
                empty_tree: true,
                complete: true,
                turn: Some(owner_turn),
                repo: None,
            },
        }),
    ));
    refused(f.guarded_take(
        Some(64),
        Action::Finish(Finish {
            win: win2,
            outcome: Outcome::Ended {
                started_ms: t2,
                ended_ms: t2,
                empty_tree: true,
                complete: true,
                turn: Some(lead_turn),
                repo: Some("main".into()),
            },
        }),
    ));
    refused(f.guarded_take(
        Some(64),
        Action::Finish(Finish {
            win: win2,
            outcome: Outcome::Ended {
                started_ms: t2,
                ended_ms: t2 + 999_999,
                empty_tree: true,
                complete: true,
                turn: Some(lead_turn),
                repo: Some(sha256.clone()),
            },
        }),
    ));
    assert_eq!(f.mark_and_slot_snapshot(), snap);

    // Valid complete Finish closes Win 2.
    let (ok2_out, _) = done(
        f.guarded_take(
            Some(64),
            Action::Finish(Finish {
                win: win2,
                outcome: Outcome::Ended {
                    started_ms: t2,
                    ended_ms: f.vault.now(),
                    empty_tree: true,
                    complete: true,
                    turn: Some(lead_turn),
                    repo: Some(sha256),
                },
            }),
        ),
        &verbs::WAKE_TAKE,
    );
    let ok2: GuardedWake = decode(&ok2_out);
    assert_eq!(ok2.active, None);
    assert_eq!(ok2.last_complete.as_ref().map(|r| r.win), Some(win2));
    assert!(ok2.last_failure.is_none());

    // Advance 1 hour so Win 3 is admitted.
    f.vault.machine.at(t2 + 3_600_000);
    f.post_turn(None, "turn 3");
    let r3 = f.guarded_read(Some(64));
    let win3 = win(b"win-3");
    let (_, rcpt3) = done(
        f.guarded_take(Some(64), Action::Claim(f.claim_from(&r3, win3))),
        &verbs::WAKE_TAKE,
    );
    let t3 = rcpt3.at.0;

    // Ended with empty_tree=false closes NOTHING, preserves last_complete (win2), exposes failure.
    let (dirty_out, _) = done(
        f.guarded_take(
            Some(64),
            Action::Finish(Finish {
                win: win3,
                outcome: Outcome::Ended {
                    started_ms: t3,
                    ended_ms: t3,
                    empty_tree: false,
                    complete: false,
                    turn: None,
                    repo: None,
                },
            }),
        ),
        &verbs::WAKE_TAKE,
    );
    let dirty: GuardedWake = decode(&dirty_out);
    assert_eq!(dirty.active, Some(win3));
    assert!(!dirty.admitted);
    assert_eq!(dirty.last_complete.as_ref().map(|r| r.win), Some(win2));
    assert_eq!(dirty.last_failure.as_ref().map(|r| r.win), Some(win3));

    // Unknown closes NOTHING, even 100 hours later (no timeout steals slot), preserves last_complete.
    let (unk_out, _) = done(
        f.guarded_take(
            Some(64),
            Action::Finish(Finish {
                win: win3,
                outcome: Outcome::Unknown,
            }),
        ),
        &verbs::WAKE_TAKE,
    );
    let unk: GuardedWake = decode(&unk_out);
    assert_eq!(unk.active, Some(win3));
    assert_eq!(unk.last_complete.as_ref().map(|r| r.win), Some(win2));
    assert_eq!(
        unk.last_failure.as_ref().map(|r| &r.outcome),
        Some(&Outcome::Unknown)
    );
    f.vault.machine.at(t3 + 360_000_000);
    f.vault.reopen();
    let still_unk = f.guarded_read(Some(64));
    assert_eq!(still_unk.active, Some(win3));
    assert!(!still_unk.admitted);

    // Owner pauses the place; Finish with empty_tree=true, complete=false STILL closes win3,
    // preserves last_complete (win2), and exposes the failure!
    f.wake_decision("paused");
    let (inc_out, _) = done(
        f.guarded_take(
            Some(64),
            Action::Finish(Finish {
                win: win3,
                outcome: Outcome::Ended {
                    started_ms: t3,
                    ended_ms: t3 + 1_000,
                    empty_tree: true,
                    complete: false,
                    turn: None,
                    repo: None,
                },
            }),
        ),
        &verbs::WAKE_TAKE,
    );
    let inc: GuardedWake = decode(&inc_out);
    assert_eq!(inc.active, None);
    assert!(!inc.admitted, "still paused");
    assert_eq!(inc.last_complete.as_ref().map(|r| r.win), Some(win2));
    assert_eq!(inc.last_failure.as_ref().map(|r| r.win), Some(win3));
}

#[test]
fn stale_compares_actor_restrictions_nested_calls_wire_tails_and_empty_pages() {
    let mut f = PlacedFixture::open(true);
    f.set_clock(60, 5, 300);
    let rev1 = f.set_placement(id(b"auth-a"));
    f.wake_decision("resumed");

    // Empty-page cursor progress: 4 ineligible lead turns followed by 1 eligible Owner turn,
    // scanned with page = Some(1) must still find the due turn.
    for i in 0..4 {
        f.post_turn(Some(f.lead.key), &format!("lead note {i}"));
    }
    f.post_turn(None, "owner due turn after empty pages");

    let read = f.guarded_read(Some(1));
    assert!(read.admitted);
    assert!(read.line.clock.as_ref().unwrap().due_token.is_some());

    // Nested guarded read is permitted; nested guarded take is REFUSED.
    let nested_read_frame = ActInput {
        place: None,
        args: encode_read_args(&f.wake_args(Some(1))),
        ..ActInput::default()
    };
    let (nr_out, _) = done(
        f.vault
            .call(Some(f.carrier.key), PROXY_READ, nested_read_frame, f.place),
        &PROXY_READ,
    );
    let nr: GuardedWake = decode(&nr_out);
    assert_eq!(nr.revision, rev1);
    assert!(nr.admitted);

    let good_claim = f.claim_from(&read, win(b"nested-try"));
    let nested_take_frame = ActInput {
        place: None,
        args: encode_take_args(&f.wake_args(Some(1)), &Action::Claim(good_claim.clone())),
        ..ActInput::default()
    };
    let snap = f.mark_and_slot_snapshot();
    refused(
        f.vault
            .call(Some(f.carrier.key), PROXY_TAKE, nested_take_frame, f.place),
    );
    assert_eq!(f.mark_and_slot_snapshot(), snap);

    // Wrong actors: Owner and a second carrier cannot perform guarded takes; second carrier
    // cannot perform guarded read either.
    refused(f.guarded_take_as(
        None,
        f.wake_args(Some(1)),
        Action::Claim(good_claim.clone()),
    ));
    refused(f.guarded_take_as(
        Some(f.other_carrier.key),
        f.wake_args(Some(1)),
        Action::Claim(good_claim.clone()),
    ));
    refused(f.guarded_read_as(Some(f.other_carrier.key), f.wake_args(Some(1))));

    // Delegated call (for_whom != actor) by the issuing carrier is REFUSED.
    let owner_holder = Holder::person(f.vault.owner_person());
    *f.race.mode.lock().unwrap() = RaceMode::DelegateTo(owner_holder);
    refused(f.guarded_take(Some(1), Action::Claim(good_claim.clone())));
    assert_eq!(f.mark_and_slot_snapshot(), snap);

    // Malformed, trailing, ambiguous, and future wire tails are refused before effect.
    let base = postcard::to_allocvec(&f.wake_args(Some(1))).unwrap();
    let bad_take_cases = vec![
        [base.as_slice(), b"seat"].concat(),
        [base.as_slice(), b"next"].concat(),
        [base.as_slice(), b"sea"].concat(),
        [
            encode_take_args(&f.wake_args(Some(1)), &Action::Claim(good_claim.clone())).as_slice(),
            b"x",
        ]
        .concat(),
    ];
    let talk_body = body();
    for bad in bad_take_cases {
        let frame = ActInput {
            place: None,
            args: bad,
            ..ActInput::default()
        };
        assert!(!talk_body.reads_input(&verbs::WAKE_TAKE, &frame.encode()));
        refused(
            f.vault
                .call(Some(f.carrier.key), verbs::WAKE_TAKE, frame, f.place),
        );
    }
    let bad_read = ActInput {
        place: None,
        args: encode_take_args(&f.wake_args(Some(1)), &Action::Claim(good_claim.clone())),
        ..ActInput::default()
    };
    assert!(!talk_body.reads_input(&verbs::WAKE_READ, &bad_read.encode()));
    refused(
        f.vault
            .call(Some(f.carrier.key), verbs::WAKE_READ, bad_read, f.place),
    );

    // Every single Claim compare field mismatch fails without changing mark or slot.
    let bad_claims = vec![
        Claim {
            place: Place::whole_world(id(b"other-world")),
            ..good_claim.clone()
        },
        Claim {
            prior: 99,
            ..good_claim.clone()
        },
        Claim {
            token: id(b"wrong-token").to_hex(),
            ..good_claim.clone()
        },
        Claim {
            entry: Some("unexpected-entry".into()),
            ..good_claim.clone()
        },
        Claim {
            control: id(b"wrong-control").to_hex(),
            ..good_claim.clone()
        },
        Claim {
            revision: id(b"wrong-revision"),
            ..good_claim.clone()
        },
    ];
    for bc in bad_claims {
        did_not_win(f.guarded_take(Some(1), Action::Claim(bc)));
    }
    assert_eq!(f.mark_and_slot_snapshot(), snap);

    // Updating talk.wake.placement invalidates old revision; pausing & re-resuming invalidates old control.
    let rev2 = f.set_placement(id(b"auth-b"));
    assert_ne!(rev1, rev2);
    did_not_win(f.guarded_take(Some(1), Action::Claim(good_claim.clone())));
    f.wake_decision("paused");
    assert!(!f.guarded_read(Some(1)).admitted);
    did_not_win(f.guarded_take(
        Some(1),
        Action::Claim(Claim {
            revision: rev2,
            ..good_claim.clone()
        }),
    ));
    let resume2 = f.wake_decision("resumed");
    did_not_win(f.guarded_take(
        Some(1),
        Action::Claim(Claim {
            revision: rev2,
            ..good_claim
        }),
    ));
    assert_eq!(f.mark_and_slot_snapshot(), snap);

    // Fresh read with current revision + control + page=1 WINS!
    let fresh = f.guarded_read(Some(1));
    assert_eq!(fresh.revision, rev2);
    assert_eq!(
        fresh.line.clock.as_ref().unwrap().stop_revision,
        resume2.to_hex()
    );
    let win_ok = win(b"empty-page-win");
    let (ok_out, _) = done(
        f.guarded_take(Some(1), Action::Claim(f.claim_from(&fresh, win_ok))),
        &verbs::WAKE_TAKE,
    );
    let won: GuardedWake = decode(&ok_out);
    assert!(won.line.taken && won.line.takes == 1 && won.active == Some(win_ok));
}

#[test]
fn unguarded_take_rejected_invalid_binding_holds_and_legacy_unbound_still_works() {
    let mut f = PlacedFixture::open(false);
    f.set_clock(60, 5, 300);
    f.set_placement(id(b"auth-fence"));
    f.wake_decision("resumed");
    f.post_turn(None, "due on placed world");

    // Unguarded plain talk.wake.take is rejected on the bound world (carrier and Owner).
    let plain_frame = ActInput {
        place: None,
        args: postcard::to_allocvec(&f.wake_args(Some(64))).unwrap(),
        ..ActInput::default()
    };
    let snap = f.mark_and_slot_snapshot();
    refused(f.vault.call(
        Some(f.carrier.key),
        verbs::WAKE_TAKE,
        plain_frame.clone(),
        f.place,
    ));
    refused(
        f.vault
            .call(None, verbs::WAKE_TAKE, plain_frame.clone(), f.place),
    );
    assert_eq!(f.mark_and_slot_snapshot(), snap);

    // Claim a win, then remove talk.wake.placement (empty map): active fence STILL rejects plain take!
    let r = f.guarded_read(Some(64));
    let w = win(b"fence-through-removal");
    done(
        f.guarded_take(Some(64), Action::Claim(f.claim_from(&r, w))),
        &verbs::WAKE_TAKE,
    );
    f.post_turn(None, "due after placement removed while win active");
    f.set_placement_raw(Value::Map(BTreeMap::new()));
    refused(f.vault.call(
        Some(f.carrier.key),
        verbs::WAKE_TAKE,
        plain_frame.clone(),
        f.place,
    ));
    // Winning carrier can still reconcile/close its open win via Finish.
    let (closed_out, _) = done(
        f.guarded_take(
            Some(64),
            Action::Finish(Finish {
                win: w,
                outcome: Outcome::NotSent,
            }),
        ),
        &verbs::WAKE_TAKE,
    );
    assert_eq!(decode::<GuardedWake>(&closed_out).active, None);

    // Invalid/malformed talk.wake.placement (e.g. non-hex id or extra field or Owner as carrier)
    // holds and NEVER downgrades to unguarded take.
    let mut bad_hex = BTreeMap::new();
    bad_hex.insert("room".into(), Value::Text("not-a-valid-hex".into()));
    bad_hex.insert("lead".into(), Value::Text(f.lead.person.0.to_hex()));
    bad_hex.insert("carrier".into(), Value::Text(f.carrier.person.0.to_hex()));
    bad_hex.insert("workload".into(), Value::Text(f.workload.to_hex()));
    bad_hex.insert("authority".into(), Value::Text(f.authority.to_hex()));
    let mut bad_hex_map = BTreeMap::new();
    bad_hex_map.insert(f.place.world.to_hex(), Value::Map(bad_hex));
    f.set_placement_raw(Value::Map(bad_hex_map));
    refused(f.guarded_read_as(Some(f.carrier.key), f.wake_args(Some(64))));
    refused(f.vault.call(
        Some(f.carrier.key),
        verbs::WAKE_TAKE,
        plain_frame.clone(),
        f.place,
    ));

    // Malformed entry with extra field also holds, never downgrades.
    let mut bad_entry = BTreeMap::new();
    bad_entry.insert("room".into(), Value::Text(f.room.to_hex()));
    bad_entry.insert("lead".into(), Value::Text(f.lead.person.0.to_hex()));
    bad_entry.insert("carrier".into(), Value::Text(f.carrier.person.0.to_hex()));
    bad_entry.insert("workload".into(), Value::Text(f.workload.to_hex()));
    bad_entry.insert("authority".into(), Value::Text(f.authority.to_hex()));
    bad_entry.insert("extra".into(), Value::Text(f.authority.to_hex()));
    let mut bad_map = BTreeMap::new();
    bad_map.insert(f.place.world.to_hex(), Value::Map(bad_entry));
    f.set_placement_raw(Value::Map(bad_map));
    refused(f.guarded_read_as(Some(f.carrier.key), f.wake_args(Some(64))));
    refused(
        f.vault
            .call(Some(f.carrier.key), verbs::WAKE_TAKE, plain_frame, f.place),
    );

    // Restore valid placement on world-primary; verify a SECOND unbound world still runs
    // legacy manual/plain wake normally outside enrolment.
    f.set_placement(id(b"auth-restored"));
    let legacy_place = Place::whole_world(id(b"world-legacy-unbound"));
    let legacy_room = make_room(&mut f.vault, legacy_place);
    let legacy_lead = make_agent(&mut f.vault, "legacy-lead", Some(legacy_place));
    add_member(
        &mut f.vault,
        legacy_place,
        legacy_room,
        legacy_lead.person.0,
    );
    let legacy_carrier = make_carrier(&mut f.vault, "legacy-carrier", legacy_place, legacy_room);

    let post = PostArgs {
        placing: TurnPlacing {
            room: legacy_room,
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
            text: "legacy wake turn".into(),
            quote: None,
        }],
        end: End::Complete,
        level: None,
    };
    let post_frame = ActInput {
        place: Some(legacy_place),
        args: postcard::to_allocvec(&post).unwrap(),
        ..ActInput::default()
    };
    done(
        f.vault
            .call(None, verbs::TURN_POST, post_frame, legacy_place),
        &verbs::TURN_POST,
    );

    let legacy_args = WakeArgs {
        room: legacy_room,
        lead: legacy_lead.person.0,
        page: Some(64),
        expect_entry: None,
    };
    // Guarded read on unbound world is refused.
    let guarded_legacy = ActInput {
        place: None,
        args: encode_read_args(&legacy_args),
        ..ActInput::default()
    };
    refused(f.vault.call(
        Some(legacy_carrier.key),
        verbs::WAKE_READ,
        guarded_legacy,
        legacy_place,
    ));
    // Plain legacy take on unbound world succeeds!
    let plain_legacy = ActInput {
        place: None,
        args: postcard::to_allocvec(&legacy_args).unwrap(),
        ..ActInput::default()
    };
    let (legacy_out, _) = done(
        f.vault.call(
            Some(legacy_carrier.key),
            verbs::WAKE_TAKE,
            plain_legacy,
            legacy_place,
        ),
        &verbs::WAKE_TAKE,
    );
    let legacy_line: WakeLine = decode(&legacy_out);
    assert!(legacy_line.taken);
    assert_eq!(legacy_line.takes, 1);
}
