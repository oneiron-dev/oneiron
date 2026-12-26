//! A pack declares its room bindings (`Declaration::room_bindings`) and bound verbs
//! (`Declaration::bound_verbs`), and gets the full Gate room-seat guard with no change of the
//! Engine:
//! - MUST PROVE 1: `porch`, a pack built here, declares a binding kind, a bind verb, a bound read
//!   and a bound write; the Owner binds an agent's seat under a Delegate Grant that ends, the
//!   agent reads and says through `porch`, and one event told twice is one effect.
//! - MUST PROVE 2: commit checks are as strong for `porch`: altered route, two rows, wrong key, or
//!   Grant taken back before commit all refuse with `relay.denied` and land nothing.
//! - MUST PROVE 3: Talk and Notes run on the same declared facts (4-power Grant works, 1 power
//!   more refused, removing Notes does not end the seat) and the guard holds on an older vault
//!   before the Owner accepts the upgraded declaration.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::types::CallAnswer;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::READ as MEMORY_READ;
use core_pack_api::decls::grant::{GrantKind, Holder, Reach};
use core_pack_api::room_binding::{
    BoundVerbDecl, Ceiling, EventShape, EventSource, RoomBindArgs, RoomBindInput, RoomBinding,
    RoomBindingDecl, RoomBindingRow, RoomReadArgs, Watermark, binding_row_key,
    words as relay_words,
};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version, read_input,
};
use laboratory::*;
use pack_notes::forms::{RelayBriefView, RelayStopArgs, RelayStopped};
use pack_notes::verbs::{BRIEF_VIEW, CREATE as NOTES_CREATE, RELAY_STOP};
use pack_talk::forms::*;
use pack_talk::{kinds, powers, verbs};
use proofs_host::Steered;
use serde::{Deserialize, Serialize};
use serde_json::json;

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PorchSayArgs {
    binding: Id,
    room: Id,
    source: EventSource,
    text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PorchBound {
    binding: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PorchNoteRow {
    room: Id,
    text: String,
}

fn porch_declaration() -> Declaration {
    let mut d = Declaration::new(PORCH, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(PORCH_BINDING, PORCH_BINDING, Shape::Table),
        KindDecl::new(PORCH_SIDE_BINDING, PORCH_SIDE_BINDING, Shape::Table),
        KindDecl::new(PORCH_NOTE, PORCH_NOTE, Shape::Table),
    ];
    d.effects = vec![EffectDecl {
        name: PORCH_ROWS,
        guarded: false,
    }];
    let write = |name: Name| VerbDecl {
        place: PlaceFrom::Input,
        ..VerbDecl::write(
            name.clone(),
            name.clone(),
            name,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[PORCH_ROWS],
        )
    };
    let read = |name: Name| VerbDecl::read(name.clone(), name.clone(), name);
    d.verbs = vec![
        write(PORCH_BIND),
        write(PORCH_SIDE_BIND),
        read(PORCH_READ),
        read(PORCH_SIDE_READ),
        write(PORCH_SAY),
        read(PORCH_OTHER),
    ];
    d.room_bindings = vec![
        RoomBindingDecl {
            kind: PORCH_BINDING,
            bind_verb: PORCH_BIND,
            conversation_purpose: PORCH_CONV,
        },
        RoomBindingDecl {
            kind: PORCH_SIDE_BINDING,
            bind_verb: PORCH_SIDE_BIND,
            conversation_purpose: PORCH_CONV,
        },
    ];
    d.bound_verbs = vec![
        BoundVerbDecl {
            verb: PORCH_READ,
            binding_kind: PORCH_BINDING,
            event: None,
        },
        BoundVerbDecl {
            verb: PORCH_SAY,
            binding_kind: PORCH_BINDING,
            event: Some(EventShape::Text),
        },
        BoundVerbDecl {
            verb: PORCH_SIDE_READ,
            binding_kind: PORCH_SIDE_BINDING,
            event: None,
        },
    ];
    d.words.error_words = relay_words::ALL.to_vec();
    d
}

struct PorchBody {
    decl: Declaration,
}

impl PorchBody {
    fn new() -> Self {
        Self {
            decl: porch_declaration(),
        }
    }

    fn raw_args(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<Vec<u8>, Refusal> {
        let decl = self
            .decl
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .expect("porch verb declared");
        Ok(read_input(decl, &cx.place, input)?.args)
    }

    fn bind_kind(&self, cx: &ActContext, input: &[u8], kind: Name) -> Result<Answer, Refusal> {
        let verb = if kind == PORCH_BINDING {
            PORCH_BIND
        } else {
            PORCH_SIDE_BIND
        };
        let raw_args = self.raw_args(&verb, cx, input)?;
        let Ok((args, [])) = postcard::take_from_bytes::<RoomBindInput>(&raw_args) else {
            return Err(Refusal::new(
                relay_words::RELAY_DENIED,
                "relay access denied",
            ));
        };
        let ceiling = match args.ceiling {
            Some(band) => Ceiling::try_from(band)
                .map_err(|_| Refusal::new(relay_words::RELAY_DENIED, "relay access denied"))?,
            None => Ceiling::default(),
        };
        let giver = cx
            .actor
            .person_id()
            .ok_or_else(|| Refusal::new(relay_words::RELAY_DENIED, "relay access denied"))?;
        let binding_id = Id::of(
            PURPOSE_PORCH_BINDING,
            &[
                &cx.act.to_stored(),
                &args.grant.to_stored(),
                &args.room.to_stored(),
                &args.lead.to_stored(),
                args.route.as_bytes(),
            ],
        );
        let row = RoomBindingRow {
            binding: RoomBinding {
                binding: binding_id,
                grant: args.grant,
                place: cx.place,
                room: args.room,
                lead: args.lead,
                giver,
                route: args.route,
                bound_watermark: Watermark {
                    at: cx.at,
                    at_ids: Vec::new(),
                },
            },
            ceiling,
        };
        let key = binding_row_key(kind.clone(), &PORCH_CONV, args.room, binding_id);
        let batch = Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(Draft::new(key, kind, cx.place, row.encode()));
        Ok(Answer {
            output: raw(&PorchBound {
                binding: binding_id,
            }),
            batch,
            ..Answer::default()
        })
    }

    fn read_kind(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        verb: Name,
    ) -> Result<Answer, Refusal> {
        let raw_args = self.raw_args(&verb, cx, input)?;
        let Ok((args, [])) = postcard::take_from_bytes::<RoomReadArgs>(&raw_args) else {
            return Err(Refusal::new(
                relay_words::RELAY_DENIED,
                "relay access denied",
            ));
        };
        let mut texts: Vec<String> = view
            .scan(&PORCH_NOTE, &[])
            .into_iter()
            .filter_map(|(_, row)| row.read_in_form::<PorchNoteRow>().ok())
            .filter(|note| note.room == args.room)
            .map(|note| note.text)
            .collect();
        texts.sort();
        Ok(Answer {
            output: raw(&texts),
            ..Answer::default()
        })
    }

    fn say(&self, cx: &ActContext, input: &[u8]) -> Result<Answer, Refusal> {
        let denied = || Refusal::new(relay_words::RELAY_DENIED, "relay access denied");
        let (_owner, _grant, replay, args): (Id, Id, Option<Id>, &[u8]) =
            postcard::from_bytes(input).map_err(|_| denied())?;
        if let Some(effect) = replay {
            return Ok(Answer {
                output: raw(&effect),
                ..Answer::default()
            });
        }
        let args: PorchSayArgs = postcard::from_bytes(args).map_err(|_| denied())?;
        let effect = Id::of(PURPOSE_PORCH_SAID, &[&cx.act.to_stored()]);
        let key = RowKey::by_id(PORCH_NOTE, effect);
        let note = PorchNoteRow {
            room: args.room,
            text: args.text,
        };
        let draft =
            Draft::in_form(key.clone(), PORCH_NOTE, cx.place, &note).map_err(|_| denied())?;
        let batch = Batch::new().expect(key, Expected::Absent).put(draft);
        Ok(Answer {
            output: raw(&effect),
            batch,
            ..Answer::default()
        })
    }
}

impl CompiledBody for PorchBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name == PORCH_BIND {
            self.bind_kind(cx, input, PORCH_BINDING)
        } else if *name == PORCH_SIDE_BIND {
            self.bind_kind(cx, input, PORCH_SIDE_BINDING)
        } else if *name == PORCH_READ || *name == PORCH_SIDE_READ {
            self.read_kind(cx, view, input, name.clone())
        } else if *name == PORCH_SAY {
            self.say(cx, input)
        } else if *name == PORCH_OTHER {
            Ok(Answer {
                output: raw(&()),
                ..Answer::default()
            })
        } else {
            Err(Refusal::new(relay_words::RELAY_DENIED, "no such verb"))
        }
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

fn lab_with_porch() -> (Lab, Steps) {
    let porch_steps = Steps::default();
    let steered = Steered::new(PorchBody::new(), porch_steps.clone());
    let more = Build::default().with_pack(porch_declaration(), steered);
    let lab = Lab::with(pack_talk::declaration(), more);
    (lab, porch_steps)
}

/// MUST PROVE 1: `porch` binds a seat under an expiring Delegate Grant, reads and says through
/// `porch`, deduplicates identical events, allows more than one binding kind per pack, and
/// refuses a binding kept in a kind nobody declares when the declaration is checked.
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
    let bind_args = RoomBindArgs {
        grant,
        room: lab.room.id,
        lead: lead.person.0,
        route: "porch-door".into(),
    };
    let bound: PorchBound = lab.done(None, PORCH_BIND, &bind_args);

    let read_args = RoomReadArgs {
        binding: bound.binding,
        room: lab.room.id,
        after: None,
        page: None,
        rows: None,
    };
    // The Owner cannot read as the bound seat; only the agent by its own key can.
    denied(lab.call(None, PORCH_READ, &read_args));
    let before: Vec<String> = lab.done(Some(guest.key), PORCH_READ, &read_args);
    assert!(before.is_empty());

    // The agent says something through `porch`; the same event told twice is one effect.
    let say = PorchSayArgs {
        binding: bound.binding,
        room: lab.room.id,
        source: EventSource {
            route: "porch-door".into(),
            id: "evt-1".into(),
            at: Moment(123),
        },
        text: "knock knock".into(),
    };
    let first: Id = lab.done(Some(guest.key), PORCH_SAY, &say);
    let after_first: Vec<String> = lab.done(Some(guest.key), PORCH_READ, &read_args);
    assert_eq!(after_first, ["knock knock"]);

    lab.vault.reopen();
    let again: Id = lab.done(Some(guest.key), PORCH_SAY, &say);
    assert_eq!(again, first);
    assert_eq!(lab.rows(&PORCH_NOTE).len(), 1);

    // Same event id with different words is a conflict; malformed source is bad_source.
    let conflict = PorchSayArgs {
        text: "different words".into(),
        ..say.clone()
    };
    assert_eq!(
        lab.refused(Some(guest.key), PORCH_SAY, &conflict),
        relay_words::RELAY_SOURCE_CONFLICT
    );
    let bad_src = PorchSayArgs {
        source: EventSource {
            route: "porch-door".into(),
            id: " ".into(),
            at: Moment(123),
        },
        ..say
    };
    assert_eq!(
        lab.refused(Some(guest.key), PORCH_SAY, &bad_src),
        relay_words::RELAY_BAD_SOURCE
    );

    // A second binding kind in the same pack works beside the first (no one-kind-per-pack limit).
    let side_grant = lab.delegate(guest, &[PORCH_SIDE_READ]);
    let side_bound: PorchBound = lab.done(
        None,
        PORCH_SIDE_BIND,
        &RoomBindArgs {
            grant: side_grant,
            room: lab.room.id,
            lead: lead.person.0,
            route: "side-door".into(),
        },
    );
    let side_seen: Vec<String> = lab.done(
        Some(guest.key),
        PORCH_SIDE_READ,
        &RoomReadArgs {
            binding: side_bound.binding,
            room: lab.room.id,
            after: None,
            page: None,
            rows: None,
        },
    );
    assert_eq!(side_seen, ["knock knock"]);
}

/// MUST PROVE 2: for `porch`, the commit refuses an altered route, two rows, a wrong key, or a
/// Grant taken back between judgement and commit, answering `relay.denied` and landing nothing.
#[test]
fn porch_commit_refuses_altered_route_extra_row_wrong_key_and_revoked_grant() {
    let (mut lab, porch_steps) = lab_with_porch();
    let (lead, guest) = (lab.lead("lead"), lab.agent("guest", &[]));
    let grant = lab.delegate(guest, &[PORCH_READ, PORCH_SAY]);
    let args = RoomBindArgs {
        grant,
        room: lab.room.id,
        lead: lead.person.0,
        route: "porch-door".into(),
    };

    // 1. Body returns a binding with another route -> relay.denied, nothing lands.
    porch_steps.next(PORCH_BIND, |call| {
        let mut ans = call.answer()?;
        let core_pack_api::rows::store::Want::Put(draft) = &mut ans.batch.wants[0] else {
            panic!("expected Put");
        };
        let mut row = RoomBindingRow::decode_new(&draft.body).unwrap();
        row.binding.route = "hijacked-route".into();
        draft.body = row.encode();
        Ok(ans)
    });
    denied(lab.call(None, PORCH_BIND, &args));
    assert!(lab.rows(&PORCH_BINDING).is_empty());

    // 2. Body returns two rows -> relay.denied, nothing lands.
    let room_id = lab.room.id;
    let place = lab.room.place;
    porch_steps.next(PORCH_BIND, move |call| {
        let mut ans = call.answer()?;
        let extra_key = RowKey::by_id(PORCH_NOTE, id("smuggled-row"));
        let extra = Draft::in_form(
            extra_key,
            PORCH_NOTE,
            place,
            &PorchNoteRow {
                room: room_id,
                text: "smuggled".into(),
            },
        )
        .unwrap();
        ans.batch = ans.batch.put(extra);
        Ok(ans)
    });
    denied(lab.call(None, PORCH_BIND, &args));
    assert!(lab.rows(&PORCH_BINDING).is_empty());
    assert!(lab.rows(&PORCH_NOTE).is_empty());

    // 3. Body returns the right row under a wrong key -> relay.denied, nothing lands.
    porch_steps.next(PORCH_BIND, move |call| {
        let mut ans = call.answer()?;
        let core_pack_api::rows::store::Want::Put(draft) = &mut ans.batch.wants[0] else {
            panic!("expected Put");
        };
        let wrong_key = binding_row_key(PORCH_BINDING, &PORCH_CONV, room_id, id("wrong-key-id"));
        draft.key = wrong_key.clone();
        ans.batch.expects.clear();
        ans.batch = ans.batch.expect(wrong_key, Expected::Absent);
        Ok(ans)
    });
    denied(lab.call(None, PORCH_BIND, &args));
    assert!(lab.rows(&PORCH_BINDING).is_empty());

    // 4. Grant is taken back between judgement (hold) and commit -> relay.denied, nothing lands.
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

/// MUST PROVE 3: Talk and Notes declare the five verbs on `Declaration`, run on those declared
/// facts with one 4-power Grant, refuse any Grant with one power more (pack, other pack, or core),
/// and keep working when `notes` is removed.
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
    assert_eq!(
        talk_decl.bound_verbs,
        vec![
            BoundVerbDecl {
                verb: verbs::RELAY_READ,
                binding_kind: kinds::RELAY_BINDING,
                event: None,
            },
            BoundVerbDecl {
                verb: verbs::RELAY_SAY,
                binding_kind: kinds::RELAY_BINDING,
                event: Some(EventShape::Text),
            },
            BoundVerbDecl {
                verb: verbs::RELAY_PRESS,
                binding_kind: kinds::RELAY_BINDING,
                event: Some(EventShape::RowAndText),
            },
        ]
    );
    assert_eq!(
        notes_decl.bound_verbs,
        vec![BoundVerbDecl {
            verb: RELAY_STOP,
            binding_kind: kinds::RELAY_BINDING,
            event: Some(EventShape::Bare),
        }]
    );

    let (mut lab, _) = lab_with_porch();
    let (lead, relay) = (lab.lead("lead"), lab.agent("relay", &[]));
    let carrier = lab.carrier("carrier");
    let four = [
        powers::RELAY_READ,
        powers::RELAY_SAY,
        powers::RELAY_PRESS,
        RELAY_STOP,
    ];
    let grant = lab.delegate(relay, &four);
    let binding = lab.bind(grant, lead, "phone");

    // 1. Read
    lab.post(Some(lead.key), lab.to(&[lab.owner]), "status ask?");
    let mail = lab.mail(relay, binding, None);
    assert_eq!(said(&mail), [("ask", "status ask?")]);

    // 2. Say
    let say_args: RelaySayArgs = of_json(lab.event(binding, "phone", "s1", json!({"text": "hi"})));
    let _: RelayTurn = lab.done(Some(relay.key), verbs::RELAY_SAY, &say_args);

    // 3. Press
    let card = lab.card(lead, lab.owner, "Ship now?");
    done(
        lab.press(relay, (binding, "phone"), "p1", &card, "r-2"),
        &verbs::RELAY_PRESS,
    );

    // 4. Stop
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
        let mut five = four.to_vec();
        five.push(extra.clone());
        let wide = lab.delegate(relay, &five);
        denied(lab.call(None, verbs::RELAY_BIND, &lab.bind_args(wide, lead, "wide")));
    }
    // Same for Porch: an unbound Porch power, a Talk relay power, or a core power is refused.
    for extra in [PORCH_OTHER, powers::RELAY_READ, MEMORY_READ] {
        let wide = lab.delegate(relay, &[PORCH_READ, extra]);
        denied(lab.call(
            None,
            PORCH_BIND,
            &RoomBindArgs {
                grant: wide,
                room: lab.room.id,
                lead: lead.person.0,
                route: "porch-wide".into(),
            },
        ));
    }

    // Resume wakes before removing `notes` so we verify mail still reads after removal.
    lab.say_wakes(None, "resumed");
    // Removing `notes` leaves `notes.relay_stop` in the Grant counting for nothing without ending
    // the phone's seat on Talk.
    lab.remove_pack(pack_notes::PACK);
    let after_remove = lab.mail(relay, binding, None);
    assert_eq!(said(&after_remove), [("ask", "status ask?")]);
    let bad_removed = lab.delegate(relay, &[powers::RELAY_READ, NOTES_CREATE]);
    denied(lab.call(
        None,
        verbs::RELAY_BIND,
        &lab.bind_args(bad_removed, lead, "wide-after-remove"),
    ));
}

/// Opening an older vault whose catalogue holds pre-declaration Talk and Notes (empty
/// `room_bindings` and `bound_verbs`): before the Owner accepts the upgrade, the guard STILL
/// holds on all five verbs because the two lists live on `Declaration`, not on `KindDecl`.
#[test]
fn old_vault_without_room_binding_declarations_still_holds_the_guard_before_accept() {
    let mut old_talk = pack_talk::declaration();
    old_talk.room_bindings.clear();
    old_talk.bound_verbs.clear();
    old_talk
        .words
        .error_words
        .retain(|w| !relay_words::ALL.contains(w));

    let mut old_notes = pack_notes::declaration();
    old_notes.bound_verbs.clear();
    old_notes
        .words
        .error_words
        .retain(|w| !relay_words::ALL.contains(w));

    let old_notes_body = Steered::pinned(old_notes.pin(), pack_notes::body(), Steps::default());
    let more = Build::default().with_pack(old_notes, old_notes_body);
    let mut lab = Lab::with(old_talk, more);

    // Reopen linking today's compiled Talk and Notes WITHOUT calling `accept_upgrade`.
    lab.reopen_linking_today();

    let (lead, relay) = (lab.lead("lead"), lab.agent("relay", &[]));
    let four = [
        powers::RELAY_READ,
        powers::RELAY_SAY,
        powers::RELAY_PRESS,
        RELAY_STOP,
    ];

    // 1. Guard on `talk.relay.bind` holds: non-delegate Grant or extra-power Grant is refused.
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

    // Valid bind succeeds.
    let grant = lab.delegate(relay, &four);
    let binding = lab.bind(grant, lead, "phone");

    // 2-5. Guards on `talk.relay.read`, `talk.relay.say`, `talk.relay.press`, and
    // `notes.relay_stop` all hold: wrong caller / wrong route are refused `relay.denied`, while
    // valid bound calls succeed.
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
