//! A wake the lead sets may name the entry it wants to be started by (a tag `wake-entry:<name>`): a take names the entry
//! it expects, and callers of before the entry read and send the same bytes.

mod laboratory;

use laboratory::*;
use pack_talk::forms::*;
use pack_talk::placed::*;
use pack_talk::{verbs, words};
use serde_json::json;

/// The forms of before each later field read as it left out; a field cut short is an error and never read as absent;
/// the guarded forms of before the entry are refused.
#[test]
fn wake_entry_compat() {
    let (room, lead) = (id("room"), id("lead"));
    let args = |entry: Option<&str>| WakeArgs {
        room,
        lead,
        page: Some(64),
        expect_entry: entry.map(Into::into),
        filter: None,
    };
    let old = raw(&(room, lead, Some(64u32)));
    assert_eq!(decode::<WakeInput>(&old), WakeInput::Plain(args(None)));
    let torn: [&[u8]; 4] = [&[1], &[1, 4, b'p', b'l'], &[2], &[1, 2, 0xff, 0xfe]];
    for tail in torn {
        let cut = [&old, tail].concat();
        assert!(decode_read_args(&cut).is_err() && decode_take_args(&cut).is_err());
    }
    let win = Win {
        order: room,
        key: lead,
        machine: room,
        generation: lead,
        session: room,
    };
    let finish = Action::Finish(Finish {
        win,
        outcome: Outcome::Unknown,
    });
    for entry in [None, Some(""), Some("plan")] {
        let args = args(entry);
        assert_eq!(raw(&args), raw(&(room, lead, Some(64u32), entry)));
        let plain = WakeInput::Plain(args.clone());
        assert_eq!(decode_take_args(&raw(&args)), Ok(plain.clone()));
        let take = WakeInput::SeatTake {
            args: args.clone(),
            action: finish.clone(),
        };
        assert_eq!(
            decode_take_args(&encode_take_args(&args, &finish)),
            Ok(take.clone())
        );
        let read = WakeInput::SeatRead(args.clone());
        assert_eq!(decode_read_args(&encode_read_args(&args)), Ok(read.clone()));
        for input in [plain, take, read] {
            assert_eq!(of_json::<WakeInput>(json!(input)), input);
        }
    }
    let seat = [old.as_slice(), SEAT_TAG].concat();
    assert!(decode_read_args(&seat).is_err());
    assert!(decode_take_args(&[seat, raw(&finish)].concat()).is_err());

    let clock = Some(WakeClock {
        gap_s: 30,
        per_hour: 6,
        deadline_s: 120,
        stop_revision: "revision".into(),
        due_token: Some("token".into()),
    });
    let whole = WakeLine {
        line: "due now".into(),
        taken: true,
        rows: 7,
        takes: 2,
        clock: clock.clone(),
        watch_ids: vec![room],
        entry: Some("plan".into()),
        pings: Vec::new(),
        turns: Vec::new(),
        stop_turn: None,
    };
    let base = WakeLine {
        clock: None,
        watch_ids: Vec::new(),
        entry: None,
        ..whole.clone()
    };
    let with_clock = WakeLine {
        clock: clock.clone(),
        ..base.clone()
    };
    let with_ids = WakeLine {
        entry: None,
        ..whole.clone()
    };
    let four = ("due now", true, 7u64, 2u64);
    let with_ping = WakeLine {
        pings: vec![WakePing {
            turn: id("turn"),
            author: lead,
            owner: false,
            at: Moment(12),
        }],
        ..whole.clone()
    };
    let frames = [
        (raw(&four), base),
        (raw(&(four, &clock)), with_clock),
        (raw(&(four, &clock, vec![room])), with_ids),
        (
            raw(&(four, &clock, vec![room], Some("plan"))),
            whole.clone(),
        ),
        (
            raw(&(four, &clock, vec![room], Some("plan"), &with_ping.pings)),
            with_ping,
        ),
    ];
    for (bytes, line) in &frames {
        assert_eq!(&decode::<WakeLine>(bytes), line);
        assert_eq!(decode::<WakeOutput>(bytes), WakeOutput::Plain(line.clone()));
    }
    for pair in frames.windows(2) {
        let cut = &pair[1].0[..pair[0].0.len() + 1];
        assert!(postcard::from_bytes::<WakeLine>(cut).is_err());
    }
    // No pings, no turns, no stop: the old prefix and three empty fields.
    assert_eq!(raw(&whole), [frames[3].0.as_slice(), &[0, 0, 0]].concat());
    assert!(
        json!(frames[0].1)
            .as_object()
            .unwrap()
            .contains_key("entry")
    );
}

#[test]
fn wake_line_turns_and_stop_turn_wire_compat() {
    let binding = Binding {
        room: id("room"),
        lead: id("lead"),
        carrier: id("carrier"),
        workload: id("workload"),
        authority: id("authority"),
    };
    let line = WakeLine {
        line: "due now: an answer in the room".into(),
        taken: false,
        rows: 4,
        takes: 1,
        clock: None,
        watch_ids: vec![],
        entry: None,
        pings: vec![WakePing {
            turn: id("ping"),
            author: id("peer"),
            owner: false,
            at: Moment(100),
        }],
        turns: vec![WakeTurn {
            turn: id("turn"),
            thread: Some(id("thread")),
            message: Some(id("message")),
        }],
        stop_turn: Some(id("stop")),
    };
    let mut guarded = GuardedWake {
        line: line.clone(),
        binding,
        revision: id("revision"),
        admitted: true,
        active: None,
        last_complete: None,
        last_failure: None,
    };
    for output in [
        WakeOutput::Plain(line.clone()),
        WakeOutput::Guarded(guarded.clone()),
    ] {
        let bytes = raw(&output);
        assert_eq!(decode::<WakeOutput>(&bytes), output);
        assert_eq!(of_json::<WakeOutput>(json!(output)), output);
        assert!(postcard::from_bytes::<WakeOutput>(&bytes[..bytes.len() - 1]).is_err());
    }

    let prefix = raw(&(
        &line.line,
        line.taken,
        line.rows,
        line.takes,
        &line.clock,
        &line.watch_ids,
        &line.entry,
        &line.pings,
    ));
    let bytes = raw(&line);
    let after_turns = prefix.len() + raw(&line.turns).len();
    for end in (prefix.len() + 1..after_turns).chain(after_turns + 1..bytes.len()) {
        assert!(postcard::from_bytes::<WakeLine>(&bytes[..end]).is_err());
        assert!(postcard::from_bytes::<WakeOutput>(&bytes[..end]).is_err());
    }
    guarded.line.turns.clear();
    guarded.line.stop_turn = None;
    let tail = raw(&(
        binding,
        guarded.revision,
        guarded.admitted,
        guarded.active,
        &guarded.last_complete,
        &guarded.last_failure,
    ));
    let old = [prefix, tail].concat();
    assert_eq!(decode::<GuardedWake>(&old), guarded);
    assert_eq!(decode::<WakeOutput>(&old), WakeOutput::Guarded(guarded));
}

/// A take whose expected entry is not the due one's takes nothing and moves nothing. A tag that is no name, or two, reads
/// as the empty entry.
#[test]
fn a_take_names_the_entry_it_expects() {
    let mut lab = Lab::open();
    let (lead, carrier) = (lab.lead("lead"), lab.carrier("carrier"));
    let by = Some(carrier.key);
    let wake = |lab: &mut Lab, verb: Name, entry: Option<&str>| -> WakeLine {
        let args = WakeArgs {
            page: Some(1),
            expect_entry: entry.map(Into::into),
            filter: None,
            ..lab.wake_args(lead.person.0)
        };
        lab.done(by, verb, &args)
    };
    let set = |lab: &mut Lab, title: &str, tags: &[&str]| {
        let tags = [&["wake"], tags].concat();
        lab.note(
            Some(lead.key),
            title,
            &tags,
            "the next wake's reason: check",
        )
    };
    for n in 0..3 {
        lab.post(Some(lead.key), lab.to(&[]), &n.to_string());
    }
    let rows = wake(&mut lab, verbs::WAKE_READ, None).rows;
    wake(&mut lab, verbs::WAKE_TAKE, Some("plan"));
    assert_eq!(
        wake(&mut lab, verbs::WAKE_READ, None).rows,
        rows,
        "no cursor moved"
    );
    wake(&mut lab, verbs::WAKE_TAKE, None);
    assert!(wake(&mut lab, verbs::WAKE_READ, None).rows < rows);

    let cases: [(&[&str], Option<&str>); 5] = [
        (&["wake-entry:plan"], Some("plan")),
        (&["wake-entry:"], Some("")),
        (&["wake-entry:-bad"], Some("")),
        (&["wake-entry:run", "wake-entry:plan"], Some("")),
        (&[], None),
    ];
    for (tags, entry) in cases {
        set(&mut lab, "wake not before 1", tags);
        for wrong in [None, Some(""), Some("PLAN"), Some("plan")] {
            if wrong != entry {
                let miss = wake(&mut lab, verbs::WAKE_TAKE, wrong);
                assert_eq!((miss.taken, miss.entry.as_deref()), (false, entry));
            }
        }
        let hit = wake(&mut lab, verbs::WAKE_TAKE, entry);
        assert_eq!((hit.taken, hit.entry.as_deref()), (true, entry), "{tags:?}");
    }

    // A turn beside a due timer gives the line, and one take spends both; a timer still to come gives no entry.
    set(&mut lab, "wake not before 1", &["wake-entry:plan"]);
    lab.job_end(None, "job ended");
    let both = wake(&mut lab, verbs::WAKE_TAKE, Some("plan"));
    assert_eq!(
        (both.line.as_str(), both.taken),
        ("taken: a job's end in the room", true)
    );
    assert_eq!(wake(&mut lab, verbs::WAKE_READ, None).line, "nothing due");
    set(&mut lab, "wake not before 4102444800", &["wake-entry:plan"]);
    let later = wake(&mut lab, verbs::WAKE_READ, None);
    assert_eq!(
        (later.line.as_str(), later.entry),
        ("not before 4102444800: check", None)
    );
    set(&mut lab, "wake on a turn -", &[]);
    assert_eq!(
        wake(&mut lab, verbs::WAKE_READ, None).line,
        "on a turn in the room: check"
    );
    set(&mut lab, "wake not before 1", &["wake-entry:plan"]);
    lab.say_wakes(None, "paused");
    let paused = wake(&mut lab, verbs::WAKE_READ, None);
    assert_eq!((paused.line.as_str(), paused.entry), ("paused", None));

    // The guarded frame of before the entry is refused as unreadable.
    let old = [
        raw(&(lab.room.id, lead.person.0, None::<u32>)),
        SEAT_TAG.to_vec(),
    ]
    .concat();
    let answer = lab.call_raw(lab.room.place, by, verbs::WAKE_READ, old);
    assert_eq!(word(answer), words::INPUT_UNREADABLE);
}
