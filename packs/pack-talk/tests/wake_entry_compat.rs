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
    let finish = Action::Finish(Finish {
        win: win("finish"),
        outcome: Outcome::Unknown,
    });
    let seat = [old.as_slice(), SEAT_TAG].concat();
    assert!(decode_read_args(&seat).is_err());
    assert!(decode_take_args(&[seat, raw(&finish)].concat()).is_err());

    let claim = Action::Claim(Claim {
        place: world("clock"),
        prior: 7,
        token: id("due").to_hex(),
        entry: None,
        control: id("control").to_hex(),
        revision: id("revision"),
        win: win("claim"),
    });
    let rejects = |bytes: &[u8]| {
        assert!(decode_read_args(bytes).is_err());
        assert!(decode_take_args(bytes).is_err());
        assert!(postcard::from_bytes::<WakeInput>(bytes).is_err());
    };
    let mut args = args(None);
    let base = raw(&args);
    for tail in [b"sea".as_slice(), b"next", b"gat"] {
        rejects(&[&base, tail].concat());
    }
    let gate = filter(WakeGate::MentionsAndOwner, &[id("one"), id("two")]);
    let cases = [
        (Some(64), None, None, claim),
        (Some(64), None, None, finish.clone()),
        (Some(64), Some(""), None, finish.clone()),
        (Some(64), Some("plan"), None, finish.clone()),
        (Some(64), Some("plan"), Some(gate.clone()), finish.clone()),
        (None, None, Some(gate), finish),
    ];
    for (page, entry, gate, action) in cases {
        args.page = page;
        args.expect_entry = entry.map(Into::into);
        args.filter = gate;
        let mut bytes = raw(&(room, lead, page, entry));
        assert_eq!(raw(&args), bytes);
        if let Some(gate) = &args.filter {
            bytes.extend(b"gate");
            bytes.extend(raw(gate));
            rejects(&bytes[..bytes.len() - 1]);
            rejects(&[bytes.as_slice(), &[7]].concat());
        }
        let plain = WakeInput::Plain(args.clone());
        assert_eq!(encode_plain_args(&args), bytes);
        assert_eq!(decode_read_args(&bytes), Ok(plain.clone()));
        assert_eq!(decode_take_args(&bytes), Ok(plain.clone()));
        if args.filter.is_some() {
            assert_eq!(json!(plain)["filter"]["gate"], "mentions_and_owner");
        }

        let seat = [bytes.as_slice(), b"seat"].concat();
        let read = WakeInput::SeatRead(args.clone());
        assert_eq!(encode_read_args(&args), seat);
        assert_eq!(decode_read_args(&seat), Ok(read.clone()));
        assert!(decode_take_args(&seat).is_err());

        let request = [seat.as_slice(), &raw(&action)].concat();
        assert_eq!(encode_take_args(&args, &action), request);
        let take = WakeInput::SeatTake {
            args: args.clone(),
            action,
        };
        assert_eq!(decode_take_args(&request), Ok(take.clone()));
        assert!(decode_read_args(&request).is_err());
        rejects(&[request.as_slice(), &[0]].concat());
        for (input, frame) in [(plain, bytes), (read, seat), (take, request)] {
            assert_eq!(raw(&input), frame);
            assert_eq!(decode::<WakeInput>(&frame), input);
            assert_eq!(of_json::<WakeInput>(json!(input)), input);
        }
    }
    let overflow: Vec<_> = (0..=WAKE_ADMIT_MAX).map(|i| id(&format!("t{i}"))).collect();
    args.filter = Some(filter(WakeGate::Mentions, &overflow));
    rejects(&encode_plain_args(&args));

    // Append each optional field in wire order. All earlier generations must still read.
    let mut line = WakeLine {
        line: "due now".into(),
        taken: true,
        rows: 7,
        takes: 2,
        clock: None,
        watch_ids: Vec::new(),
        entry: None,
        pings: Vec::new(),
        turns: Vec::new(),
        stop_turn: None,
    };
    assert!(json!(line).as_object().unwrap().contains_key("entry"));
    let mut bytes = Vec::new();
    let mut check = |line: &WakeLine, field: Vec<u8>| {
        let start = bytes.len();
        bytes.extend(field);
        if start > 0 {
            assert!(postcard::from_bytes::<WakeLine>(&bytes[..start + 1]).is_err());
        }
        assert_eq!(&decode::<WakeLine>(&bytes), line);
        assert_eq!(
            decode::<WakeOutput>(&bytes),
            WakeOutput::Plain(line.clone())
        );
        assert!(raw(line).starts_with(&bytes));
        bytes.len()
    };
    check(&line, raw(&("due now", true, 7u64, 2u64)));
    line.clock = Some(WakeClock {
        gap_s: 30,
        per_hour: 6,
        deadline_s: 120,
        stop_revision: "revision".into(),
        due_token: Some("token".into()),
    });
    check(&line, raw(&line.clock));
    line.watch_ids.push(room);
    check(&line, raw(&line.watch_ids));
    line.entry = Some("plan".into());
    let end = check(&line, raw(&line.entry));
    let whole = raw(&line);
    line.pings.push(WakePing {
        turn: id("turn"),
        author: lead,
        owner: false,
        at: Moment(12),
    });
    check(&line, raw(&line.pings));
    let before_ping = &bytes[..end];
    assert_eq!(whole, [before_ping, &[0, 0, 0]].concat());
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
    let mut active = guarded.clone();
    active.line.pings.clear();
    active.line.turns.clear();
    active.line.stop_turn = None;
    active.line.clock = Some(WakeClock {
        gap_s: 60,
        per_hour: 5,
        deadline_s: 300,
        stop_revision: id("control").to_hex(),
        due_token: Some(id("due").to_hex()),
    });
    active.active = Some(win("active"));

    let mut ping = guarded.clone();
    ping.line.line = "quiet".into();
    ping.line.turns.clear();
    ping.line.stop_turn = None;
    ping.line.pings[0].owner = true;
    ping.line.pings[0].at = Moment(1_700_000_000_000);
    for sample in [guarded.clone(), active, ping] {
        let plain = WakeOutput::Plain(sample.line.clone());
        assert_eq!(raw(&plain), raw(&sample.line));
        let prefix = raw(&(
            &sample.line,
            binding,
            sample.revision,
            sample.admitted,
            sample.active,
        ));
        let guarded = WakeOutput::Guarded(sample.clone());
        let bytes = raw(&guarded);
        assert!(bytes.starts_with(&prefix));
        assert!(postcard::from_bytes::<WakeOutput>(&[bytes.as_slice(), &[1]].concat()).is_err());
        for output in [plain, guarded] {
            let bytes = raw(&output);
            assert_eq!(decode::<WakeOutput>(&bytes), output);
            assert_eq!(of_json::<WakeOutput>(json!(output)), output);
            if sample.line.stop_turn.is_some() {
                assert!(postcard::from_bytes::<WakeOutput>(&bytes[..bytes.len() - 1]).is_err());
            }
        }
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
        lab.say(Some(lead.key), &n.to_string());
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
