//! A second publisher exercises the Gate’s room binding rules independently of Talk.

use crate::laboratory::*;
use crate::publisher::{Act, Publisher};
use crate::relay::denied;
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::READ as MEMORY_READ;
use core_pack_api::decls::grant::{GrantKind, Holder, Reach};
use core_pack_api::room_binding::{
    BoundVerbDecl, Ceiling, EventShape, EventSource, RoomBindInput, RoomBinding, RoomBindingDecl,
    RoomBindingRow, RoomReadArgs, Watermark, binding_row_key, words as relay_words,
};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    Answer, BodyForm, Declaration, EffectDecl, PlaceFrom, Undo, VerbDecl, Version, read_input,
};
use pack_notes::forms::{RelayBriefView, RelayStopArgs, RelayStopped};
use pack_notes::verbs::{BRIEF_VIEW, CREATE as NOTES_CREATE, RELAY_STOP};
use pack_talk::forms::*;
use pack_talk::{kinds, powers, verbs};
use proofs_host::Steered;
use serde::{Deserialize, Serialize};
use serde_json::json;

const PHONE: [Name; 4] = [
    powers::RELAY_READ,
    powers::RELAY_SAY,
    powers::RELAY_PRESS,
    RELAY_STOP,
];
const PORCH: Name = Name::new("porch");
const PORCH_BINDING: Name = Name::new("porch.binding");
const PORCH_SIDE_BINDING: Name = Name::new("porch.side_binding");
const PORCH_NOTE: Name = Name::new("porch.note");
const PORCH_ROWS: Name = Name::new("porch.rows");
const PORCH_CONV: Name = Name::new("porch.conversation");
const PORCH_BIND: Name = Name::new("porch.bind");
const PORCH_SIDE_BIND: Name = Name::new("porch.side_bind");
const PORCH_READ: Name = Name::new("porch.read");
const PORCH_SIDE_READ: Name = Name::new("porch.side_read");
const PORCH_SAY: Name = Name::new("porch.say");
const PORCH_OTHER: Name = Name::new("porch.other");

const PURPOSE_PORCH_BINDING: Purpose = Purpose::new("porch.binding_id");
const PURPOSE_PORCH_SAID: Purpose = Purpose::new("porch.said_id");

#[derive(Serialize, Deserialize)]
struct PorchSayArgs {
    binding: Id,
    room: Id,
    source: EventSource,
    text: String,
}

#[derive(Serialize, Deserialize)]
struct PorchNoteRow {
    room: Id,
    text: String,
}

fn bound(verb: Name, binding_kind: Name, event: Option<EventShape>) -> BoundVerbDecl {
    BoundVerbDecl {
        verb,
        binding_kind,
        event,
    }
}

fn porch_declaration() -> Declaration {
    let mut d = Declaration::new(PORCH, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl {
        name: PORCH_ROWS,
        guarded: false,
    });
    for kind in [PORCH_BINDING, PORCH_SIDE_BINDING, PORCH_NOTE] {
        d.kinds
            .push(KindDecl::new(kind.clone(), kind, Shape::Table));
    }
    for name in [PORCH_BIND, PORCH_SIDE_BIND, PORCH_SAY] {
        let mut verb = VerbDecl::write(
            name.clone(),
            name.clone(),
            name,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[PORCH_ROWS],
        );
        verb.place = PlaceFrom::Input;
        d.verbs.push(verb);
    }
    for name in [PORCH_READ, PORCH_SIDE_READ, PORCH_OTHER] {
        d.verbs
            .push(VerbDecl::read(name.clone(), name.clone(), name));
    }
    for (kind, bind_verb) in [
        (PORCH_BINDING, PORCH_BIND),
        (PORCH_SIDE_BINDING, PORCH_SIDE_BIND),
    ] {
        d.room_bindings.push(RoomBindingDecl {
            kind,
            bind_verb,
            conversation_purpose: PORCH_CONV,
        });
    }
    d.bound_verbs = vec![
        bound(PORCH_READ, PORCH_BINDING, None),
        bound(PORCH_SAY, PORCH_BINDING, Some(EventShape::Text)),
        bound(PORCH_SIDE_READ, PORCH_SIDE_BINDING, None),
    ];
    d.words.error_words = relay_words::ALL.to_vec();
    d
}

fn rejected() -> Refusal {
    Refusal::new(relay_words::RELAY_DENIED, "relay access denied")
}

fn exact<T: serde::de::DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes(input) {
        Ok((args, [])) => Ok(args),
        _ => Err(rejected()),
    }
}

fn insert(key: RowKey, draft: Draft, id: Id) -> Answer {
    Answer {
        batch: Batch::new().expect(key, Expected::Absent).put(draft),
        output: raw(&id),
        ..Answer::default()
    }
}

fn porch(act: Act<'_>) -> Result<Answer, Refusal> {
    if *act.name == PORCH_SAY {
        let (_, _, replay, bytes): (Id, Id, Option<Id>, &[u8]) =
            postcard::from_bytes(act.input).map_err(|_| rejected())?;
        if let Some(id) = replay {
            return Ok(Answer {
                output: raw(&id),
                ..Answer::default()
            });
        }
        let args: PorchSayArgs = exact(bytes)?;
        let id = Id::of(PURPOSE_PORCH_SAID, &[&act.cx.act.to_stored()]);
        let key = RowKey::by_id(PORCH_NOTE, id);
        let note = PorchNoteRow {
            room: args.room,
            text: args.text,
        };
        let draft =
            Draft::in_form(key.clone(), PORCH_NOTE, act.cx.place, &note).map_err(|_| rejected())?;
        return Ok(insert(key, draft, id));
    }
    if *act.name == PORCH_OTHER {
        return Ok(Answer::default());
    }
    let decl = act
        .declaration
        .verbs
        .iter()
        .find(|v| v.name == *act.name)
        .ok_or_else(|| Refusal::new(relay_words::RELAY_DENIED, "no such verb"))?;
    let args = read_input(decl, &act.cx.place, act.input)?.args;
    if *act.name == PORCH_READ || *act.name == PORCH_SIDE_READ {
        let read: RoomReadArgs = exact(&args)?;
        let mut notes: Vec<_> = act
            .view
            .scan(&PORCH_NOTE, &[])
            .into_iter()
            .map(|(_, row)| row.read_in_form::<PorchNoteRow>().unwrap())
            .filter(|note| note.room == read.room)
            .map(|note| note.text)
            .collect();
        notes.sort();
        return Ok(Answer {
            output: raw(&notes),
            ..Answer::default()
        });
    }
    let kind = act
        .declaration
        .room_bindings
        .iter()
        .find(|b| b.bind_verb == *act.name)
        .ok_or_else(rejected)?
        .kind
        .clone();
    let args: RoomBindInput = exact(&args)?;
    let ceiling = args
        .ceiling
        .map(Ceiling::try_from)
        .transpose()
        .map_err(|_| rejected())?
        .unwrap_or_default();
    let giver = act.cx.actor.person_id().ok_or_else(rejected)?;
    let binding = Id::of(
        PURPOSE_PORCH_BINDING,
        &[
            &act.cx.act.to_stored(),
            &args.grant.to_stored(),
            &args.room.to_stored(),
            &args.lead.to_stored(),
            args.route.as_bytes(),
        ],
    );
    let key = binding_row_key(kind.clone(), &PORCH_CONV, args.room, binding);
    let row = RoomBindingRow {
        binding: RoomBinding {
            binding,
            grant: args.grant,
            place: act.cx.place,
            room: args.room,
            lead: args.lead,
            giver,
            route: args.route,
            bound_watermark: Watermark {
                at: act.cx.at,
                at_ids: vec![],
            },
        },
        ceiling,
    };
    let draft = Draft::new(key.clone(), kind, act.cx.place, row.encode());
    Ok(insert(key, draft, binding))
}

fn lab_with_porch() -> (Lab, Steps) {
    let steps = Steps::default();
    let decl = porch_declaration();
    let porch = Steered::new(Publisher::new(decl.clone(), porch), steps.clone());
    let more = Build::default().with_pack(decl, porch);
    (Lab::with(pack_talk::declaration(), more), steps)
}

#[test]
fn porch_declares_a_room_binding_seats_an_agent_and_deduplicates_events() {
    // A binding kept in a kind nobody declares is refused when the declaration is checked.
    let mut bad = porch_declaration();
    bad.room_bindings[0].kind = Name::new("porch.undeclared");
    bad.bound_verbs[0].binding_kind = Name::new("porch.undeclared");
    bad.bound_verbs[1].binding_kind = Name::new("porch.undeclared");
    assert_eq!(
        core_pack::validate(&bad).unwrap_err().word,
        core_pack::words::UNKNOWN_REFERENCE
    );

    let (mut lab, _) = lab_with_porch();
    let (lead, guest) = (lab.lead("lead"), lab.agent("guest", &[]));
    let grant = lab.delegate(guest, &[PORCH_READ, PORCH_SAY]);
    let bind = lab.bind_args(grant, lead, "porch-door");
    let binding: Id = lab.done(None, PORCH_BIND, &bind);
    let room = lab.room.id;
    let read_args = RoomReadArgs {
        binding,
        room,
        after: None,
        page: None,
        rows: None,
    };
    let key = Some(guest.key);
    denied(lab.call(None, PORCH_READ, &read_args));
    let before: Vec<String> = lab.done(key, PORCH_READ, &read_args);
    assert!(before.is_empty());

    // The agent says something through `porch`; the same event told twice is one effect.
    let say = |event: &str, text: &str| PorchSayArgs {
        binding,
        room,
        text: text.into(),
        source: EventSource {
            route: "porch-door".into(),
            id: event.into(),
            at: Moment(123),
        },
    };
    let event = say("evt-1", "knock knock");
    let first: Id = lab.done(key, PORCH_SAY, &event);
    let after_first: Vec<String> = lab.done(key, PORCH_READ, &read_args);
    assert_eq!(after_first, ["knock knock"]);

    lab.vault.reopen();
    let again: Id = lab.done(key, PORCH_SAY, &event);
    assert_eq!(again, first);
    assert_eq!(lab.rows(&PORCH_NOTE).len(), 1);

    // Same event id with different words is a conflict; malformed source is bad_source.
    for (bad, why) in [
        (
            say("evt-1", "different words"),
            relay_words::RELAY_SOURCE_CONFLICT,
        ),
        (say(" ", "knock knock"), relay_words::RELAY_BAD_SOURCE),
    ] {
        assert_eq!(lab.refused(key, PORCH_SAY, &bad), why);
    }
    let grant = lab.delegate(guest, &[PORCH_SIDE_READ]);
    let bind = lab.bind_args(grant, lead, "side-door");
    let binding: Id = lab.done(None, PORCH_SIDE_BIND, &bind);
    let side = RoomReadArgs {
        binding,
        ..read_args
    };
    let side_seen: Vec<String> = lab.done(key, PORCH_SIDE_READ, &side);
    assert_eq!(side_seen, ["knock knock"]);
}

#[test]
fn porch_commit_refuses_altered_route_extra_row_wrong_key_and_revoked_grant() {
    let (mut lab, porch_steps) = lab_with_porch();
    let (lead, guest) = (lab.lead("lead"), lab.agent("guest", &[]));
    let grant = lab.delegate(guest, &[PORCH_READ, PORCH_SAY]);
    let args = lab.bind_args(grant, lead, "porch-door");
    let Room { id: room, place } = lab.room;
    enum Change {
        Route,
        ExtraRow,
        Key,
    }
    for change in [Change::Route, Change::ExtraRow, Change::Key] {
        porch_steps.next(PORCH_BIND, move |call| {
            let mut answer = call.answer()?;
            let core_pack_api::rows::store::Want::Put(draft) = &mut answer.batch.wants[0] else {
                panic!("expected a binding");
            };
            match change {
                Change::Route => {
                    let mut row = RoomBindingRow::decode_new(&draft.body).unwrap();
                    row.binding.route = "hijacked-route".into();
                    draft.body = row.encode();
                }
                Change::ExtraRow => {
                    let key = RowKey::by_id(PORCH_NOTE, id("smuggled-row"));
                    let note = PorchNoteRow {
                        room,
                        text: "smuggled".into(),
                    };
                    let extra = Draft::in_form(key, PORCH_NOTE, place, &note).unwrap();
                    answer.batch = answer.batch.put(extra);
                }
                Change::Key => {
                    let key = binding_row_key(PORCH_BINDING, &PORCH_CONV, room, id("wrong-key-id"));
                    draft.key = key.clone();
                    answer.batch.expects.clear();
                    answer.batch = answer.batch.expect(key, Expected::Absent);
                }
            }
            Ok(answer)
        });
        denied(lab.call(None, PORCH_BIND, &args));
        assert!(lab.rows(&PORCH_BINDING).is_empty());
        assert!(lab.rows(&PORCH_NOTE).is_empty());
    }
    let second = lab.vault.let_in_owner("second owner");
    let hold_row = lab.vault.always_ask_for_effect(PORCH_ROWS);
    let CallAnswer::Held { held, .. } = lab.call(None, PORCH_BIND, &args) else {
        panic!("expected bind to wait for Check-in hold");
    };
    lab.take_back(grant);
    lab.vault.answer_the_ask_as(Some(second.key), held);
    let (_, refused) = lab.vault.ticks_and_refusals(8);
    assert_eq!(refused[0].word, relay_words::RELAY_DENIED);
    assert!(lab.rows(&PORCH_BINDING).is_empty());
    lab.vault.take_back_mode_row(hold_row);
}

#[test]
fn talk_and_notes_run_on_declared_facts_and_refuse_extra_powers() {
    // Shipped declarations hold that all five verbs are declared so.
    let talk_decl = pack_talk::declaration();
    let notes_decl = pack_notes::declaration();
    assert_eq!(
        talk_decl.room_bindings,
        vec![RoomBindingDecl {
            kind: kinds::RELAY_BINDING,
            bind_verb: verbs::RELAY_BIND,
            conversation_purpose: Name::new("talk.conversation"),
        }]
    );
    let kind = kinds::RELAY_BINDING;
    assert_eq!(
        talk_decl.bound_verbs,
        [
            bound(verbs::RELAY_READ, kind.clone(), None),
            bound(verbs::RELAY_SAY, kind.clone(), Some(EventShape::Text)),
            bound(
                verbs::RELAY_PRESS,
                kind.clone(),
                Some(EventShape::RowAndText)
            )
        ]
    );
    assert_eq!(
        notes_decl.bound_verbs,
        [bound(RELAY_STOP, kind, Some(EventShape::Bare))]
    );
    let (mut lab, _) = lab_with_porch();
    let (lead, relay) = (lab.lead("lead"), lab.agent("relay", &[]));
    let carrier = lab.carrier("carrier");

    let grant = lab.delegate(relay, &PHONE);
    let binding = lab.bind(grant, lead, "phone");

    lab.post(Some(lead.key), lab.to(&[lab.owner]), "status ask?");
    let mail = lab.mail(relay, binding, None);
    assert_eq!(said(&mail), [("ask", "status ask?")]);

    let say_args: RelaySayArgs = of_json(lab.event(binding, "phone", "s1", json!({"text": "hi"})));
    let _: RelayTurn = lab.done(Some(relay.key), verbs::RELAY_SAY, &say_args);

    let card = lab.card(lead, lab.owner, "Ship now?");
    done(
        lab.press(relay, (binding, "phone"), "p1", &card, "r-2"),
        &verbs::RELAY_PRESS,
    );

    lab.enrol(60, 9);
    lab.say_wakes(None, "resumed");
    let stop_args: RelayStopArgs = of_json(lab.event(binding, "phone", "st1", json!({})));
    let stopped: RelayStopped = lab.done(Some(relay.key), RELAY_STOP, &stop_args);
    let brief: RelayBriefView = lab.done(
        None,
        BRIEF_VIEW,
        &of_json::<pack_notes::forms::NoteNamed>(json!({"note": stopped.note})),
    );
    assert_eq!(brief.view.note.title, "paused");
    assert_eq!(lab.wake(Some(carrier.key), lead.person.0).line, "paused");

    // A Grant with one power more (own pack, notes, core, or another binding pack) is refused.
    for extra in [powers::READ, NOTES_CREATE, MEMORY_READ, PORCH_READ] {
        let mut five = PHONE.to_vec();
        five.push(extra.clone());
        let wide = lab.delegate(relay, &five);
        denied(lab.call(None, verbs::RELAY_BIND, &lab.bind_args(wide, lead, "wide")));
    }
    // Same for Porch: an unbound Porch power, a Talk relay power, or a core power is refused.
    for extra in [PORCH_OTHER, powers::RELAY_READ, MEMORY_READ] {
        let wide = lab.delegate(relay, &[PORCH_READ, extra]);
        let bind = lab.bind_args(wide, lead, "porch-wide");
        denied(lab.call(None, PORCH_BIND, &bind));
    }

    // Resume wakes before removing `notes` so we verify mail still reads after removal.
    lab.say_wakes(None, "resumed");
    // Removing Notes deactivates `notes.relay_stop` without revoking Talk access.
    lab.vault.remove_pack(&pack_notes::PACK);
    let after_remove = lab.mail(relay, binding, None);
    assert_eq!(said(&after_remove), [("ask", "status ask?")]);
    let bad_removed = lab.delegate(relay, &[powers::RELAY_READ, NOTES_CREATE]);
    denied(lab.call(
        None,
        verbs::RELAY_BIND,
        &lab.bind_args(bad_removed, lead, "wide-after-remove"),
    ));
}

#[test]
fn old_vault_without_room_binding_declarations_still_holds_the_guard_before_accept() {
    let mut old_talk = pack_talk::declaration();
    let mut old_notes = pack_notes::declaration();
    for old in [&mut old_talk, &mut old_notes] {
        old.room_bindings.clear();
        old.bound_verbs.clear();
        old.words
            .error_words
            .retain(|w| !relay_words::ALL.contains(w));
    }
    let old_notes_body = Steered::pinned(old_notes.pin(), pack_notes::body(), Steps::default());
    let more = Build::default().with_pack(old_notes, old_notes_body);
    let mut lab = Lab::with(old_talk, more);

    lab.link(pack_talk::declaration());
    lab.link(pack_notes::declaration());
    lab.vault.reopen();

    let (lead, relay) = (lab.lead("lead"), lab.agent("relay", &[]));

    let ordinary = lab
        .vault
        .give_of_kind(
            Holder::person(relay.person),
            None,
            &[powers::RELAY_READ],
            Reach::At(lab.room.place),
            GrantKind::Ordinary,
        )
        .0;
    denied(lab.call(
        None,
        verbs::RELAY_BIND,
        &lab.bind_args(ordinary, lead, "phone"),
    ));
    let wide = lab.delegate(relay, &[powers::RELAY_READ, powers::READ]);
    denied(lab.call(None, verbs::RELAY_BIND, &lab.bind_args(wide, lead, "phone")));

    let grant = lab.delegate(relay, &PHONE);
    let binding = lab.bind(grant, lead, "phone");

    let mail_args = lab.mail_args(binding, None, None, 10);
    denied(lab.call(None, verbs::RELAY_READ, &mail_args));
    let _ = lab.mail(relay, binding, None);

    let wrong_say: RelaySayArgs =
        of_json(lab.event(binding, "wrong-route", "s1", json!({"text": "nope"})));
    denied(lab.call(Some(relay.key), verbs::RELAY_SAY, &wrong_say));
    let good_say: RelaySayArgs = of_json(lab.event(binding, "phone", "s1", json!({"text": "ok"})));
    let _: RelayTurn = lab.done(Some(relay.key), verbs::RELAY_SAY, &good_say);

    let card = lab.card(lead, lab.owner, "Ship?");
    denied(lab.press(relay, (binding, "wrong-route"), "p1", &card, "blue"));
    done(
        lab.press(relay, (binding, "phone"), "p1", &card, "blue"),
        &verbs::RELAY_PRESS,
    );

    let wrong_stop: RelayStopArgs = of_json(lab.event(binding, "wrong-route", "st1", json!({})));
    denied(lab.call(Some(relay.key), RELAY_STOP, &wrong_stop));
    let good_stop: RelayStopArgs = of_json(lab.event(binding, "phone", "st1", json!({})));
    let _: RelayStopped = lab.done(Some(relay.key), RELAY_STOP, &good_stop);
}
