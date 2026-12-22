//! The kit's meters: one room's provider measurements, written by its meter alone and read as the
//! viewer, with no provider's organisation, seat or raw failure in what is kept or shown.
use proofs_host::kit::Kit;
use proofs_host::program::{Seat, text, with};
use serde_json::{Value, json};

#[test]
fn kit_piece() {
    let kit = Kit::new("meters", &["notes", "talk"]);
    let [meter, holder] = ["meter", "holder"].map(|label| kit.member_seat(label));
    let peer = kit.seat("peer");
    kit.give(
        peer.holder(),
        &["notes.brief.view", "notes.list", "memory.read"],
    );
    let room = kit.room(&[&meter, &holder, &peer]);
    let about = json!({"meter":meter.id, "lead":holder.id});
    let source = kit.filed(&meter, &kit.place, "usage-meter", &about);
    let blue = json!({"holder":holder.id, "provider":"cloud", "alias":"blue", "as_of_ms":99_000,
        "window":{"kind":"left", "percent":15}, "week":{"kind":"left", "percent":68}, "credits":12, "units":"tokens",
        "reset_ms":150_000, "lapse_ms":200_000, "share":"commons", "estimate":false, "unmetered":false,
        "occupied_seconds":8000, "org":"hidden-org", "seat":"hidden-seat", "diagnostic":"hidden-failure"});
    let old = with(&blue, json!({"alias":"old", "as_of_ms":1, "window":null}));
    let outside = with(
        &blue,
        json!({"alias":"hidden-room", "holder":kit.status["machine"]}),
    );
    let settings = json!({"desk":{"meter_age_s":30, "meter_alert_used_pct":80}});
    let input = json!({"meter":meter.id, "now_ms":100_000, "readings":[old, outside, blue]});
    let frame = kit.frame(&holder, &room, "tick", &source, settings, input);
    let run = |seat: &Seat, op: &str, frame: &Value, answers: &[&str]| {
        kit.answered(seat, op, &Value::Null, frame, answers)
    };
    // Only the meter writes, and only once it is released.
    assert_ne!(run(&peer, "refresh", &frame, &[]).state, "done");
    assert_ne!(run(&meter, "refresh", &frame, &["stop"]).state, "done");
    let written = run(&meter, "refresh", &frame, &[]).is("done");
    let stored = kit.owner("notes.brief.view", json!({"note":written.refs[0]}));
    assert!(stored["note"]["writer"] == meter.id && !stored.to_string().contains("hidden"));

    // Each viewer reads the share used whichever way it was given, and a stale one as unknown.
    let input = json!({"meter":meter.id, "now_ms":100_000});
    let frame = with(&frame, json!({"phase":"read", "input":input}));
    let seen = run(&holder, "read", &frame, &[]).is("done").refs;
    assert_eq!(run(&peer, "read", &frame, &[]).is("done").refs, seen);
    let accounts = &seen[0]["json"]["accounts"];
    assert_eq!(
        (&accounts[0]["window_used_pct"], &accounts[0]["action_due"]),
        (&json!(85), &json!(true))
    );
    assert_eq!(
        (
            &accounts[1]["window_used_pct"],
            &accounts[1]["availability"]
        ),
        (&Value::Null, &json!("stale"))
    );
    assert!(text(&seen[0]["phone"]).contains("window 85% USED | week 32% USED"));
    assert!(accounts[2].is_null() && !seen.to_string().contains("hidden"));

    // Nothing without the release, from a source the meter did not write, or after a revocation.
    assert_ne!(run(&peer, "read", &frame, &["null"]).state, "done");
    let fake = kit.filed(&holder, &kit.place, "usage-meter", &about);
    let wrong = with(
        &frame,
        json!({"source":fake["note"], "revision":fake["pin"]}),
    );
    assert_ne!(run(&holder, "read", &wrong, &[]).state, "done");
    kit.revoke(&peer);
    assert_ne!(run(&peer, "read", &frame, &[]).state, "done");
}
