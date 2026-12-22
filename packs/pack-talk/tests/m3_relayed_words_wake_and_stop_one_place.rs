//! The Owner's words and his stop, carried by a relay (`talk.relay.say`, `notes.relay_stop`): they are the relay's own
//! acts, marked with who carried them for whom, and reach the one place of the binding.

mod laboratory;

use laboratory::*;
use pack_notes::forms::{RelayBriefView, RelayStopArgs, RelayStopped};
use pack_notes::verbs::{ARCHIVE, BRIEF_VIEW, RELAY_STOP};
use pack_talk::forms::*;
use pack_talk::{powers, verbs, words};
use serde_json::{Value, json};

const BYLINE: &str = "Words carried from the Owner (not signed by the Owner):\n";
const ROUTE: &str = "phone";

#[test]
fn relayed_words_wake_and_stop_one_place() {
    let mut lab = Lab::open();
    let (lead, relay) = (lab.lead("lead"), lab.agent("relay", &[]));
    let carrier = lab.carrier("carrier");
    let (key, by, lead_id) = (Some(relay.key), Some(carrier.key), lead.person.0);
    let grant = lab.delegate(relay, &[powers::RELAY_SAY, RELAY_STOP]);
    let binding = lab.bind(grant, lead, ROUTE);
    let say = |lab: &Lab, event: &str, more: Value| -> RelaySayArgs {
        let mut args = json!({"text": "/stop"});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        of_json(lab.event(binding, ROUTE, event, args))
    };
    let stop = |lab: &Lab, event: &str| -> RelayStopArgs {
        of_json(lab.event(binding, ROUTE, event, json!({})))
    };

    // Words: a turn of the relay's with the byline above them, addressed to nobody, that wakes the lead once.
    let first = say(&lab, "first", json!({}));
    let turn: RelayTurn = lab.done(key, verbs::RELAY_SAY, &first);
    let read = lab.read_turn(None, turn.turn);
    assert!(json!(read)["turn"]["relay"].get("option").is_none());
    let (seen, proof) = (read.turn.unwrap(), read.relay.unwrap());
    assert_eq!(seen.messages[0].text, Some(format!("{BYLINE}/stop")));
    assert_eq!((seen.row.author, seen.row.mark), (relay.person.0, None));
    assert!(seen.row.addressed_to.is_empty());
    assert_eq!(
        (proof.kind, proof.owner, proof.grant),
        (RelayKind::Words, lab.owner, grant)
    );
    assert_eq!(proof.source, first.source);
    assert!(lab.take(by, lead_id).taken);
    let request = lab.note(
        Some(lead.key),
        "request fetch: a file",
        &["request", "request-fetch"],
        "find the file of the week",
    );
    let text = format!("answer to request {} (fetch): no command", request.to_hex());
    let _: RelayTurn = lab.done(
        key,
        verbs::RELAY_SAY,
        &say(&lab, "literal", json!({"text": text})),
    );
    let args = PlaceAsksArgs {
        room: Some(lab.room.id),
    };
    let asks: PlaceAsks = lab.done(by, verbs::READ_PLACE_ASKS, &args);
    assert_eq!(asks.items[0].id, request, "words carried answer nothing");
    lab.take(by, lead_id);

    // The same event is the same turn; its id with other words, or for the stop, is a conflict.
    lab.vault.reopen();
    let again: RelayTurn = lab.done(key, verbs::RELAY_SAY, &first);
    assert_eq!(again, turn);
    assert!(!lab.take(by, lead_id).taken);
    let conflict = words::RELAY_SOURCE_CONFLICT;
    let other = say(&lab, "first", json!({"text": "other"}));
    assert_eq!(lab.refused(key, verbs::RELAY_SAY, &other), conflict);
    assert_eq!(lab.refused(key, RELAY_STOP, &stop(&lab, "first")), conflict);
    for source in [
        json!(null),
        json!([ROUTE, "e", 0]),
        json!({"route": ROUTE, "id": "e", "at": "0"}),
    ] {
        let args = say(&lab, "e", json!({"source": source}));
        assert_eq!(
            lab.refused(key, verbs::RELAY_SAY, &args),
            words::RELAY_BAD_SOURCE
        );
    }
    let elsewhere = lab.make_room(world("elsewhere"));
    denied(lab.call(
        key,
        verbs::RELAY_SAY,
        &say(&lab, "e", json!({"room": elsewhere.id})),
    ));

    // The stop: a note of the relay's that pauses the place as the Owner's own does, until he resumes it.
    lab.enrol(60, 9);
    lab.say_wakes(None, "resumed");
    let stopped: RelayStopped = lab.done(key, RELAY_STOP, &stop(&lab, "stop"));
    let note = json!({"note": stopped.note});
    let named: pack_notes::forms::NoteNamed = of_json(note);
    let brief: RelayBriefView = lab.done(None, BRIEF_VIEW, &named);
    assert_eq!(brief.view.note.title, "paused");
    assert_eq!(brief.relay.unwrap().owner, lab.owner);
    lab.say_wakes(Some(lead.key), "resumed");
    let _: RelayTurn = lab.done(key, verbs::RELAY_SAY, &say(&lab, "while paused", json!({})));
    for line in [lab.wake(by, lead_id), lab.take(by, lead_id)] {
        assert_eq!((line.line.as_str(), line.taken), ("paused", false));
    }
    lab.take_back(grant);
    let word = lab.refused(key, RELAY_STOP, &stop(&lab, "stop"));
    assert_ne!(word, conflict);
    let _: pack_notes::forms::NoteState = lab.done(None, ARCHIVE, &named);
    assert_eq!(
        lab.wake(by, lead_id).line,
        "paused",
        "its archive resumes nothing"
    );
    lab.say_wakes(None, "resumed");
    assert!(lab.take(by, lead_id).taken);

    // A new Grant frees the route, not the ids of the events already carried.
    let grant = lab.delegate(relay, &[RELAY_STOP]);
    let anew = lab.bind(grant, lead, ROUTE);
    let args: RelayStopArgs = of_json(lab.event(anew, ROUTE, "first", json!({})));
    assert_eq!(lab.refused(key, RELAY_STOP, &args), conflict);
}
