//! `talk.read.turn_models` names the model that made each turn: what the Gate recorded when the post was made in a try
//! that asked a model, and none for a person's post.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_a::scope::History;
use core_pack_api::body::EFFECT_A_MODEL_ANSWERS;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{pack_holder, powers};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PortDecl, Undo, VerbDecl, Version,
    WorkDecl, WorkTry,
};
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::kept_forms::conversation_row_key;
use pack_talk::{kinds, verbs, words};

const PACK: Name = Name::new("model");
const ORDER: Name = Name::new("model.order");
const WRITE: Name = Name::new("model.write");
const ASK_MODEL: Name = Name::new("model.ask_model");
const FORM: Name = Name::new("model.form");
const ROWS: Name = Name::new("model.rows");

/// A pack whose work asks a model and posts what it said, both in one try.
fn writer() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![PortDecl::new(Name::new("model.slot"), FORM, FORM)];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let write =
        |name, class, effect| VerbDecl::write(name, FORM, FORM, class, Undo::Unstated, &[effect]);
    d.verbs = vec![
        write(ORDER, REVERSIBLE_WORK, ROWS),
        VerbDecl {
            callers: Callers::CoreOnly,
            ..write(WRITE, STANDING_GRANT_WORK, ROWS)
        },
        write(ASK_MODEL, REVERSIBLE_WORK, EFFECT_A_MODEL_ANSWERS),
    ];
    d.work = vec![WorkDecl::new(WRITE)];
    let asked = [
        powers::WORK,
        powers::READ,
        WRITE,
        ASK_MODEL,
        verbs::TURN_POST,
    ];
    d.grant_asked.powers = asked.into_iter().collect();
    d
}

struct Writer;

impl CompiledBody for Writer {
    fn pin(&self) -> Pin {
        writer().pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let answer = Answer::default();
        if *name == WRITE {
            let (model, post): (Vec<u8>, Vec<u8>) = decode(&WorkTry::read(input)?.bytes);
            for (verb, input) in [(ASK_MODEL, model), (verbs::TURN_POST, post)] {
                let told = core.call_verb(&verb, &input);
                assert!(matches!(told, InnerCall::Done(_)), "{verb}: {told:?}");
            }
            return Ok(answer);
        }
        let args = decode::<ActInput>(input).args;
        if *name == ORDER {
            return Ok(answer.enqueuing(WRITE, &cx.act.to_stored(), args));
        }
        let (asked, answered): (String, Option<String>) = decode(&args);
        Ok(answer.served_by(&asked, answered.as_deref()))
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

/// One frame of the writer's work, carried as its own bytes: a frame that names no deadline leaves that last field out
/// (`ActInput::deadline_ms`), so it ends only where its bytes end and nothing can follow it in one value.
fn frame(place: Option<Place>, args: Vec<u8>) -> Vec<u8> {
    let input = ActInput {
        place,
        args,
        ..ActInput::default()
    };
    input.encode()
}

/// The model that answered stands for the one that was asked, on the trunk and in a thread alike.
#[test]
fn trunk_and_indexed_thread_use_each_posts_making_receipt() {
    let more = Build::default().with_pack(writer(), Writer);
    let mut lab = Lab::with(pack_talk::declaration(), more);
    lab.join_with(pack_holder(&PACK).id, History::Full);
    let room = lab.room.id;
    let mut thread = None;
    for _ in 0..2 {
        let args = ReadTurnModelsArgs {
            room,
            thread,
            after: None,
        };
        let mut head = thread;
        for made in [Some(("cedar", None)), Some(("pine", Some("birch"))), None] {
            let to = TurnPlacing {
                thread,
                head,
                ..placing(room, None)
            };
            let post = turn(to, "words");
            match made {
                Some(names) => {
                    let post = frame(Some(lab.room.place), raw(&post));
                    done(
                        lab.call(None, ORDER, &(frame(None, raw(&names)), post)),
                        &ORDER,
                    );
                    lab.vault.ticks(3);
                }
                None => drop(lab.post_with(None, verbs::TURN_POST, &post)),
            }
            let told: TurnModels = lab.done(None, verbs::READ_TURN_MODELS, &args);
            head = told.turns.last().map(|turn| turn.turn);
        }
        let told: TurnModels = lab.done(None, verbs::READ_TURN_MODELS, &args);
        let models: Vec<_> = told.turns.iter().map(|t| t.model.as_deref()).collect();
        assert_eq!(models, [Some("cedar"), Some("birch"), None]);
        thread = head;
    }
}

/// Fix 4 regression: in an indexed room, `talk.read.turn_models` with `thread: Some(anchor)` at
/// a private thread's place returns the private-thread turns and their making models when the
/// caller can see the trunk anchor, and hides them when a late room joiner cannot see `anchor`.
#[test]
fn private_thread_turn_models_returns_making_models_at_thread_place() {
    use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, START_THREAD, ThreadAdd};
    use core_pack_api::decls::grant::{Holder, Reach};

    let more = Build::default().with_pack(writer(), Writer);
    let mut lab = Lab::with(pack_talk::declaration(), more);
    lab.join_with(pack_holder(&PACK).id, History::Full);
    let alice = lab.vault.let_in("alice-thread-models", Some(world("home")));
    lab.join_with(alice.person.0, History::Full);
    let room = lab.room.id;

    // Post a trunk anchor so the room is indexed (`marker_key(room)` stands at `lab.room.place`).
    let anchor = lab.post(None, lab.to(&[]), "indexed trunk anchor").turn;
    lab.vault.machine.later(1_000);

    // Start a private thread at a place disjoint from `lab.room.place` (which is `world("home")`).
    let thread_place = world("private-thread-models");
    let thread: Id = decode(&lab.owner_placed(START_THREAD, thread_place, &room));
    for who in [pack_holder(&PACK).id, alice.person.0] {
        lab.owner_placed(
            ADD_TO_THREAD,
            thread_place,
            &ThreadAdd {
                thread,
                who,
                history: History::Full,
            },
        );
    }
    lab.vault.give(
        Holder::person(alice.person),
        None,
        &[pack_talk::powers::READ, pack_talk::powers::POST],
        Reach::At(thread_place),
    );

    let args = ReadTurnModelsArgs {
        room,
        thread: Some(anchor),
        after: None,
    };

    let mut head = anchor;
    for made in [Some(("cedar", None)), Some(("pine", Some("birch"))), None] {
        let to = TurnPlacing {
            thread: Some(anchor),
            head: Some(head),
            ..placing(room, None)
        };
        let post = turn(to, "private thread words");
        match made {
            Some(names) => {
                let post_input = frame(Some(thread_place), raw(&post));
                done(
                    lab.call(None, ORDER, &(frame(None, raw(&names)), post_input)),
                    &ORDER,
                );
                lab.vault.ticks(3);
            }
            None => {
                let _: Posted = decode(
                    &done(
                        lab.call_at(thread_place, Some(alice.key), verbs::TURN_POST, &post),
                        &verbs::TURN_POST,
                    )
                    .0,
                );
            }
        }
        let told: TurnModels = decode(
            &done(
                lab.call_at(
                    thread_place,
                    Some(alice.key),
                    verbs::READ_TURN_MODELS,
                    &args,
                ),
                &verbs::READ_TURN_MODELS,
            )
            .0,
        );
        head = told
            .turns
            .last()
            .expect("private-thread turn_models must be non-empty")
            .turn;
        lab.vault.machine.later(1_000);
    }

    for who in [None, Some(alice.key)] {
        let told: TurnModels = decode(
            &done(
                lab.call_at(thread_place, who, verbs::READ_TURN_MODELS, &args),
                &verbs::READ_TURN_MODELS,
            )
            .0,
        );
        let models: Vec<_> = told.turns.iter().map(|t| t.model.as_deref()).collect();
        assert_eq!(models, [Some("cedar"), Some("birch"), None]);
    }

    // A member who joined `room` with `History::FromNow` AFTER `anchor` (even with `History::Full`
    // in the private thread) cannot see `anchor`, so `talk.read.turn_models` with `thread: Some(anchor)`
    // returns empty (matching `talk.read.thread`).
    let late = lab.vault.let_in("late-thread-models", Some(world("home")));
    lab.join_with(late.person.0, History::FromNow);
    lab.owner_placed(
        ADD_TO_THREAD,
        thread_place,
        &ThreadAdd {
            thread,
            who: late.person.0,
            history: History::Full,
        },
    );
    lab.vault.give(
        Holder::person(late.person),
        None,
        &[pack_talk::powers::READ],
        Reach::At(thread_place),
    );
    let late_told: TurnModels = decode(
        &done(
            lab.call_at(thread_place, Some(late.key), verbs::READ_TURN_MODELS, &args),
            &verbs::READ_TURN_MODELS,
        )
        .0,
    );
    assert!(
        late_told.turns.is_empty(),
        "member who cannot see trunk anchor must not get turn models for that anchor"
    );
}

#[test]
fn turn_models_without_thread_returns_only_main_line_not_off_head_fork() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let root = lab.post(None, lab.to(&[]), "root").turn;
    let head = lab.post(None, lab.to(&[]), "main line").turn;
    let fork = lab.post(None, placing(room, Some(root)), "fork");
    assert!(!fork.head_moved);
    assert_eq!(fork.head, Some(head));

    let args = ReadTurnModelsArgs {
        room,
        thread: None,
        after: None,
    };
    let page: TurnModels = lab.done(None, verbs::READ_TURN_MODELS, &args);
    let turns: Vec<_> = page.turns.iter().map(|t| t.turn).collect();
    assert_eq!(turns, [root, head]);
    assert_eq!(page.next_after, None);
}

/// On an indexed room's main line each turn is told with the model that made it, and no turn of a thread or of a fork is
/// told. One who is not in the room is refused by name wherever he asks, whether a turn stands in it yet or not: by the
/// read when he may read rosters there, and else by the guard on his empty page. One who came late is told of the turns
/// since he came alone, though they follow turns he is not shown.
#[test]
fn main_line_turn_models_matches_visibility_not_in_room_and_making_models() {
    let more = Build::default().with_pack(writer(), Writer);
    let mut lab = Lab::with(pack_talk::declaration(), more);
    lab.join_with(pack_holder(&PACK).id, History::Full);
    let room = lab.room;
    let args = |room: Id| ReadTurnModelsArgs {
        room,
        thread: None,
        after: None,
    };

    let mut line = Vec::new();
    for made in [Some(("cedar", None)), Some(("pine", Some("birch"))), None] {
        let post = turn(placing(room.id, line.last().copied()), "words");
        match made {
            Some(names) => {
                let post = frame(Some(room.place), raw(&post));
                done(
                    lab.call(None, ORDER, &(frame(None, raw(&names)), post)),
                    &ORDER,
                );
                lab.vault.ticks(3);
            }
            None => drop(lab.post_with(None, verbs::TURN_POST, &post)),
        }
        line.extend(lab.page(None).head);
    }
    let thread = TurnPlacing {
        thread: Some(line[0]),
        ..placing(room.id, None)
    };
    lab.post(None, thread, "in a thread");
    lab.post(None, placing(room.id, Some(line[0])), "a fork");
    let told: TurnModels = lab.done(None, verbs::READ_TURN_MODELS, &args(room.id));
    let told: Vec<_> = told
        .turns
        .iter()
        .map(|t| (t.turn, t.model.as_deref()))
        .collect();
    let models = [Some("cedar"), Some("birch"), None];
    assert_eq!(told, line.iter().copied().zip(models).collect::<Vec<_>>());

    let empty = lab.make_room(inside(room.place, "nothing said yet"));
    lab.enter(empty);
    let marker = [conversation_row_key(empty.id).key.as_slice(), b"/index"].concat();
    lab.plant(vec![Draft::new(
        RowKey::new(kinds::ROOM_INDEX, marker),
        kinds::ROOM_INDEX,
        empty.place,
        Vec::from(*b"indexed"),
    )]);
    lab.enter(room);
    for (label, holds, why) in [
        (
            "reads rosters",
            vec![pack_talk::powers::READ, powers::READ],
            "this reader is in at this place: it reads no turn and no roster of it here",
        ),
        (
            "reads no roster",
            vec![pack_talk::powers::READ],
            "this actor is in at this place: no standing room membership here",
        ),
    ] {
        let outsider = lab.vault.let_in_agent(label, None);
        lab.allow(outsider, &holds);
        for asked in [empty.id, room.id] {
            for at in [empty.place, room.place] {
                let (key, args) = (Some(outsider.key), args(asked));
                let answer = lab.call_at(at, key, verbs::READ_TURN_MODELS, &args);
                let refusal = proofs_host::refused(answer);
                assert_eq!(refusal.word, words::NOT_IN_ROOM);
                assert_eq!(refusal.why, format!("room {asked} is not a room {why}"));
            }
        }
    }

    lab.vault.machine.later(1_000);
    let late = lab.vault.let_in("late", Some(room.place));
    lab.join_with(late.person.0, History::FromNow);
    lab.vault.machine.later(1_000);
    let told_to_late = |lab: &mut Lab| -> Vec<Id> {
        let told: TurnModels = lab.done(Some(late.key), verbs::READ_TURN_MODELS, &args(room.id));
        told.turns.iter().map(|t| t.turn).collect()
    };
    assert!(told_to_late(&mut lab).is_empty());
    let since = lab.post(None, placing(room.id, None), "since he came").turn;
    let follows = lab.read_turn(None, since).turn.unwrap().row.follows;
    assert_eq!(follows, line.last().copied());
    assert_eq!(told_to_late(&mut lab), [since]);
}
