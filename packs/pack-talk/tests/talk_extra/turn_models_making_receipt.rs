//! The model comes from the same Gate work attempt that posted the turn.

use crate::laboratory::*;
use crate::publisher::{Act, Publisher};
use crate::scoped_reads::models_args;
use core_gate::core_body::part_a::scope::History;
use core_pack_api::base::register::Refusal;
use core_pack_api::body::EFFECT_A_MODEL_ANSWERS;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{pack_holder, powers};
use core_pack_api::{
    ActInput, Answer, BodyForm, Callers, Declaration, EffectDecl, InnerCall, PortDecl, Undo,
    VerbDecl, Version, WorkDecl, WorkTry,
};
use pack_talk::forms::*;
use pack_talk::{verbs, words};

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

fn post_from_model(act: Act<'_>) -> Result<Answer, Refusal> {
    let answer = Answer::default();
    if *act.name == WRITE {
        let (model, post): (Vec<u8>, Vec<u8>) = decode(&WorkTry::read(act.input)?.bytes);
        for (verb, frame) in [(ASK_MODEL, model), (verbs::TURN_POST, post)] {
            let told = act.core.call_verb(&verb, &frame);
            assert!(matches!(told, InnerCall::Done(_)), "{verb}: {told:?}");
        }
        return Ok(answer);
    }
    let args = decode::<ActInput>(act.input).args;
    if *act.name == ORDER {
        return Ok(answer.enqueuing(WRITE, &act.cx.act.to_stored(), args));
    }
    let (asked, answered): (String, Option<String>) = decode(&args);
    Ok(answer.served_by(&asked, answered.as_deref()))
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

fn writers() -> Lab {
    let build = Publisher::new(writer(), post_from_model).install(Build::default());
    let mut lab = Lab::with(pack_talk::declaration(), build);
    lab.join_with(pack_holder(&PACK).id, History::Full);
    lab
}

/// One model answers under its own name, the next delegates. A human closes the sequence.
/// Read the line as each receipt arrives, including when it is visible only at the thread place.
fn write_line(lab: &mut Lab, at: Place, who: Who, thread: Option<Id>) -> Vec<Id> {
    let room = lab.room.id;
    let args = models_args(room, thread, None);
    let mut ids = Vec::new();
    for made in [Some(("cedar", None)), Some(("pine", Some("birch"))), None] {
        let head = ids.last().copied().or(thread);
        let to = TurnPlacing {
            thread,
            ..placing(room, head)
        };
        let post = turn(to, "words");
        if let Some(names) = made {
            let frames = (frame(None, raw(&names)), frame(Some(at), raw(&post)));
            done(lab.call(None, ORDER, &frames), &ORDER);
            lab.vault.ticks(3);
        } else {
            let _: Posted = lab.done_at(at, who, verbs::TURN_POST, &post);
        }
        let page: TurnModels = lab.done_at(at, who, verbs::READ_TURN_MODELS, &args);
        let turn = page.turns.last().unwrap().turn;
        if thread.is_none() {
            assert_eq!(lab.page(None).head, Some(turn));
        }
        ids.push(turn);
        assert_eq!(page.turns.len(), ids.len());
        lab.vault.machine.later(1_000);
    }
    ids
}

fn models(lab: &mut Lab, at: Place, who: Who, thread: Option<Id>, ids: &[Id]) {
    let args = models_args(lab.room.id, thread, None);
    let page: TurnModels = lab.done_at(at, who, verbs::READ_TURN_MODELS, &args);
    let told: Vec<_> = page
        .turns
        .iter()
        .map(|t| (t.turn, t.model.as_deref()))
        .collect();
    let names = [Some("cedar"), Some("birch"), None];
    assert_eq!(told, ids.iter().copied().zip(names).collect::<Vec<_>>());
    assert_eq!(page.next_after, None);
}

#[test]
fn private_thread_turn_models_returns_making_models_at_thread_place() {
    use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, ThreadAdd};
    use core_pack_api::decls::grant::{Holder, Reach};
    use pack_talk::powers::{POST, READ};

    let mut lab = writers();
    let place = lab.room.place;
    let alice = lab.person("alice");
    let anchor = Some(lab.say(None, "indexed trunk anchor").turn);
    lab.vault.machine.later(1_000);
    let at = world("private-thread-models");
    let thread = lab.private_thread(at, [alice]);
    let add = ThreadAdd {
        thread,
        who: pack_holder(&PACK).id,
        history: History::Full,
    };
    lab.owner_placed(ADD_TO_THREAD, at, &add);
    lab.vault.give(
        Holder::person(alice.person),
        None,
        &[READ, POST],
        Reach::At(at),
    );
    let line = write_line(&mut lab, at, Some(alice.key), anchor);
    for who in [None, Some(alice.key)] {
        models(&mut lab, at, who, anchor, &line);
    }

    // Full thread history cannot expose a room anchor that predates membership.
    let late = lab.vault.let_in("late", Some(place));
    lab.join_with(late.person.0, History::FromNow);
    lab.join_thread(at, thread, late);
    lab.vault
        .give(Holder::person(late.person), None, &[READ], Reach::At(at));
    let ask = models_args(lab.room.id, anchor, None);
    let page: TurnModels = lab.done_at(at, Some(late.key), verbs::READ_TURN_MODELS, &ask);
    assert!(page.turns.is_empty());
}

#[test]
fn main_line_turn_models_matches_visibility_not_in_room_and_making_models() {
    let mut lab = writers();
    let room = lab.room;
    let line = write_line(&mut lab, room.place, None, None);
    models(&mut lab, room.place, None, None, &line);
    let root = line.last().copied();
    let replies = write_line(&mut lab, room.place, None, root);
    models(&mut lab, room.place, None, root, &replies);
    let fork = lab.post(None, placing(room.id, Some(line[0])), "off main line");
    assert!(!fork.head_moved);
    assert_eq!(fork.head, root);
    models(&mut lab, room.place, None, None, &line);

    let empty = lab.make_room(inside(room.place, "nothing said yet"));
    lab.plant_room_marker(empty);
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
                let (key, args) = (Some(outsider.key), models_args(asked, None, None));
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
        let told: TurnModels = lab.done(
            Some(late.key),
            verbs::READ_TURN_MODELS,
            &models_args(room.id, None, None),
        );
        told.turns.iter().map(|t| t.turn).collect()
    };
    assert!(told_to_late(&mut lab).is_empty());
    let since = lab.post(None, placing(room.id, None), "since he came").turn;
    let follows = lab.read_turn(None, since).turn.unwrap().row.follows;
    assert_eq!(follows, line.last().copied());
    assert_eq!(told_to_late(&mut lab), [since]);
}
