//! The Gate records the model on a post made in a try, never on a human post.

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::EFFECT_A_MODEL_ANSWERS;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{pack_holder, powers};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PortDecl, Undo, VerbDecl, Version,
    WorkDecl, WorkTry,
};
use pack_talk::forms::{
    End, PartArgs, PostArgs, Posted, ReadTurnArgs, ReadTurnModelsArgs, TurnModel, TurnModels,
    TurnPlacing, TurnRead,
};
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_talk::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use std::sync::mpsc::{self, Receiver, Sender};

const MODEL: Name = Name::new("model");
const ORDER: Name = Name::new("model.order");
const WRITE: Name = Name::new("model.write");
const GENERATE: Name = Name::new("model.generate");
const PROBE: Name = Name::new("model.probe");

// This test pack offers the model slot, but does not fill the conversation keeper port.
fn model_pack() -> Declaration {
    const FORM: Name = Name::new("model.form");
    const POSTS: Name = Name::new("model.posts");
    let mut d = Declaration::new(MODEL, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![PortDecl::new(Name::new("model.slot"), FORM, FORM)];
    d.effects = vec![EffectDecl {
        name: POSTS,
        guarded: false,
    }];
    let write =
        |name, class, effect| VerbDecl::write(name, FORM, FORM, class, Undo::Unstated, &[effect]);
    d.verbs = vec![
        write(ORDER, REVERSIBLE_WORK, POSTS),
        VerbDecl {
            callers: Callers::CoreOnly,
            ..write(WRITE, STANDING_GRANT_WORK, POSTS)
        },
        write(GENERATE, REVERSIBLE_WORK, EFFECT_A_MODEL_ANSWERS),
        VerbDecl::read(PROBE, FORM, FORM),
    ];
    d.work = vec![WorkDecl::new(WRITE)];
    d.grant_asked.powers = [
        powers::WORK,
        powers::READ,
        WRITE,
        GENERATE,
        verbs::TURN_POST,
    ]
    .into_iter()
    .collect();
    d
}

fn frame(args: &impl Serialize, place: Option<Place>) -> ActInput {
    ActInput {
        args: postcard::to_allocvec(args).unwrap(),
        place,
        ..ActInput::default()
    }
}

fn inner(core: &dyn CoreCalls, verb: Name, input: ActInput) -> Vec<u8> {
    match core.call_verb(&verb, &input.encode()) {
        InnerCall::Done(bytes) => bytes,
        other => panic!("{verb}: {other:?}"),
    }
}

struct Writer(Sender<Posted>);

impl CompiledBody for Writer {
    fn pin(&self) -> Pin {
        model_pack().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let answer = Answer::default();
        if name == &ORDER {
            return Ok(answer.enqueuing(WRITE, &cx.act.to_stored(), args));
        }
        if name == &GENERATE {
            let (model, answered): (String, Option<String>) = decode(&args);
            return Ok(answer.served_by(&model, answered.as_deref()));
        }
        if name == &PROBE {
            let key = decode(&args);
            assert!(
                view.get(&key).is_some(),
                "the non-keeper can read this turn"
            );
            assert_eq!(core.turn_making_model(&key), None);
            return Ok(answer);
        }
        assert_eq!(name, &WRITE);
        // Both calls run in one try. The Gate carries the attribution to the second act.
        let (model, post): (ActInput, ActInput) = decode(&WorkTry::read(input)?.bytes);
        inner(core, GENERATE, model);
        let posted = inner(core, verbs::TURN_POST, post);
        self.0.send(decode(&posted)).unwrap();
        Ok(answer)
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

// Observe a point read inside the real keeper's act, without changing its answer.
struct CheckedTalk;

impl CompiledBody for CheckedTalk {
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
        let answer = body().call(name, cx, view, input, core)?;
        if name == &verbs::READ_TURN {
            let ReadTurnArgs { room, turn } = decode(&decode::<ActInput>(input).args);
            let key = turn_row_key(room, turn);
            let model = core.turn_making_model(&key);
            if let Some(seen) = decode::<TurnRead>(&answer.output).turn {
                assert_eq!(model.as_deref(), Some("cedar"));
                let message = message_row_key(room, turn, seen.messages[0].message);
                let basis = view.get(&key).unwrap().stamp.basis;
                assert_eq!(view.get(&message).unwrap().stamp.basis, basis);
                assert_eq!(core.turn_making_model(&message), None);
            } else {
                assert!(view.get(&key).is_none());
                assert_eq!(model, None);
            }
        }
        Ok(answer)
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        body().hook(name, cx, view, point)
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("talk.models_test"), &[b"home"]))
}

struct Room {
    vault: Vault,
    room: Id,
    place: Place,
    posts: Receiver<Posted>,
}

impl Room {
    fn open() -> Self {
        let (writer, posts) = mpsc::channel();
        let build = Build::default()
            .with_pack(declaration(), CheckedTalk)
            .with_pack(model_pack(), Writer(writer));
        let mut vault = Vault::open(build);
        vault.install(&declaration());
        vault.install(&model_pack());
        vault.never_ask_for_reversible_work();
        let place = Place {
            relationship: Axis::One(Id::of(Purpose::new("talk.models_test"), &[b"room"])),
            ..home()
        };
        let made = vault.owner_frame(MAKE_ROOM, frame(&Nothing, Some(place)), place);
        let room = decode(&done(made, &MAKE_ROOM).0);
        let mut this = Self {
            vault,
            room,
            place,
            posts,
        };
        this.add(pack_holder(&MODEL).id, History::Full);
        this
    }

    fn add(&mut self, who: Id, history: History) {
        let add = RoomAdd {
            room: self.room,
            who,
            history,
            role: None,
        };
        let input = frame(&add, Some(self.place));
        let answer = self.vault.owner_frame(ADD_TO_ROOM, input, self.place);
        self.vault.done_or_confirmed(answer, &ADD_TO_ROOM);
    }

    fn post(
        &mut self,
        thread: Option<Id>,
        head: Option<Id>,
        via: Option<(&str, Option<&str>)>,
    ) -> Id {
        let args = PostArgs {
            placing: TurnPlacing {
                room: self.room,
                thread,
                head,
                answers: None,
                addressed: Vec::new(),
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: "hello".into(),
                quote: None,
            }],
            end: End::Complete,
            level: None,
        };
        let post = frame(&args, Some(self.place));
        if let Some(names) = via {
            let order = (frame(&names, None), post);
            done(self.vault.owner_answer(ORDER, &order, self.place), &ORDER);
            self.vault.ticks(3);
            self.posts.try_recv().unwrap().turn
        } else {
            let answer = self.vault.owner_frame(verbs::TURN_POST, post, self.place);
            let (bytes, receipt) = done(answer, &verbs::TURN_POST);
            assert!(receipt.made_with.is_none());
            decode::<Posted>(&bytes).turn
        }
    }

    fn check_page(&mut self, thread: Option<Id>) -> Id {
        let a = self.post(thread, thread, Some(("cedar", None)));
        let b = self.post(thread, Some(a), Some(("pine", Some("birch"))));
        let c = self.post(thread, Some(b), None);
        let args = ReadTurnModelsArgs {
            room: self.room,
            thread,
            after: None,
        };
        let page: TurnModels = self.vault.owner(verbs::READ_TURN_MODELS, &args, self.place);
        assert_eq!(
            page.turns,
            [
                TurnModel {
                    turn: a,
                    model: Some("cedar".into())
                },
                TurnModel {
                    turn: b,
                    model: Some("birch".into())
                },
                TurnModel {
                    turn: c,
                    model: None
                },
            ]
        );
        assert_eq!(page.next_after, None);
        c
    }
}

#[test]
fn trunk_and_indexed_thread_use_each_posts_making_receipt() {
    let mut room = Room::open();
    let anchor = room.check_page(None);
    room.check_page(Some(anchor));
}

#[test]
fn only_the_keeper_can_resolve_a_visible_turn_and_not_its_message() {
    let mut r = Room::open();
    let turn = r.post(None, None, Some(("cedar", None)));
    let room = r.room;
    let point = ReadTurnArgs { room, turn };
    let shown: TurnRead = r.vault.owner(verbs::READ_TURN, &point, r.place);
    assert!(shown.turn.is_some());
    done(
        r.vault
            .owner_answer(PROBE, &turn_row_key(room, turn), r.place),
        &PROBE,
    );

    let late = r.vault.let_in("late", Some(home()));
    r.add(late.person.0, History::FromNow);
    let human = r.post(None, None, None);
    let hidden: TurnRead = r
        .vault
        .done_by(Some(late.key), verbs::READ_TURN, &point, r.place);
    assert!(hidden.turn.is_none());
    let args = ReadTurnModelsArgs {
        room,
        thread: None,
        after: None,
    };
    let page: TurnModels = r
        .vault
        .done_by(Some(late.key), verbs::READ_TURN_MODELS, &args, r.place);
    assert_eq!(
        page.turns,
        [TurnModel {
            turn: human,
            model: None
        }]
    );
}
