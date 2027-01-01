//! `day.py`, the host's entry of the jobs-and-grants skill, against a served vault: one walk through the fixed
//! operations a day, under the Owner's profile, in the lead's own name; stand-in stages say what they were handed.
use proofs_host::output_of;
use proofs_host::program::{Home, Seat, fed, program, script, tagged, with};
use serde_json::{Value, json};
use std::fs;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const TOOLS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/house/jobs_grants");
/// 08:30 in Tokyo on 19 June 2028, the profile's opening, and one day, in seconds.
const OPENING: u64 = 1_844_983_800;
const DAY: u64 = 86_400;

/// Every stage: it logs its operation and limits, hands research on, and runs the file named like its operation.
const PEER: &str = r#"
import json, os, subprocess
KIT = os.path.dirname(os.path.abspath(__file__))

def run(op, args, port):
    ctx = port.context()
    with open(KIT + '/log', 'a') as log:
        log.write(json.dumps({'op': op, 'limits': ctx['limits']}) + '\n')
    data = {'assignments': ['a', 'b']} if op == 'listings.build' else {}
    if op == 'research.assign':
        data = {'assigned': args['inputs']['missing']}
        for item in data['assigned']:
            port.handoff('research.supervisor', ctx['event_id'] + '-' + item, {'assignment': item})
    if os.path.exists(f'{KIT}/{op}'):
        subprocess.run([f'{KIT}/{op}'], check=True)
        os.remove(f'{KIT}/{op}')
    return {'status': 'done', 'reason': op, 'outputs': [op], 'data': data}
"#;

struct Desk {
    home: Home,
    room: Value,
    lead: Seat,
}

impl Desk {
    fn new() -> Desk {
        let home = Home::with(&["notes", "talk", "agentdef"]);
        let lead = home.seat("lead");
        home.member(&lead);
        home.give(lead.holder(), &["talk.wake.read"]);
        let kit = home.file("kit");
        fs::create_dir(&kit).unwrap();
        for name in ["day.py", "defaults.json"] {
            fs::copy(Path::new(TOOLS).join(name), kit.join(name)).unwrap();
        }
        for stage in [
            "index", "listings", "research", "digest", "feedback", "desk",
        ] {
            fs::write(kit.join(format!("{stage}.py")), PEER).unwrap();
        }
        let room = home.room(&[&lead]);
        Desk { home, room, lead }
    }

    /// The Owner's profile: the shipped defaults, enabled, with these changes by path.
    fn profile(&self, changes: Value) {
        let shipped = fs::read(Path::new(TOOLS).join("defaults.json")).unwrap();
        let mut profile: Value = serde_json::from_slice(&shipped).unwrap();
        profile["enabled"] = json!(true);
        for (path, value) in changes.as_object().unwrap() {
            let (group, field) = path.rsplit_once('/').unwrap();
            profile.pointer_mut(group).unwrap()[field] = value.clone();
        }
        self.entry(&self.home.place, &profile);
    }

    fn entry(&self, place: &Value, profile: &Value) {
        let places = json!({(place.to_string()): {"listings": profile}});
        self.home.set("agentdef.skill_limits", tagged(&places));
    }

    /// `day.py` in a seat's name at a second of the launch clock: its exit code and its answer.
    fn day(
        &self,
        seat: &Seat,
        args: &str,
        at: u64,
        request: &Value,
        more: &[(&str, &str)],
    ) -> (i32, Value) {
        read(fed(
            self.command(seat, args, at).envs(more.iter().copied()),
            request.to_string().as_bytes(),
        ))
    }

    fn command(&self, seat: &Seat, args: &str, at: u64) -> Command {
        let mut command = Command::new("sh");
        let text = |value: &Value| value.as_str().unwrap().to_string();
        command
            .args(["-c", &format!("exec python3 -I kit/day.py {args} 3>&2")])
            .current_dir(self.home.machine.folder())
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("ONEIRON_PROGRAM", program())
            .env("ONEIRON_DOOR", &self.home.seats)
            .env("ONEIRON_AS", &seat.folder)
            .env("ONEIRON_PLACE", self.home.place.to_string())
            .env("ONEIRON_ROOM", text(&self.room))
            .env("ONEIRON_LEAD", text(&self.lead.id))
            .env("ONEIRON_VAULT", text(&self.home.status["vault"]))
            .env("JG_STATE_DIR", self.home.file("state"))
            .env("JG_NOW_MS", (at * 1000).to_string());
        command
    }

    /// The lead's own call: how it ends (its reason) and the operations the stages saw meanwhile.
    fn lead(&self, args: &str, at: u64) -> (Value, Vec<Value>) {
        let (_, mut reply) = self.day(&self.lead, args, at, &json!({}), &[]);
        (
            reply["reason"].take(),
            self.log().iter().map(|seen| seen["op"].clone()).collect(),
        )
    }

    /// What the stages logged since the last look.
    fn log(&self) -> Vec<Value> {
        let log = self.home.file("kit/log");
        let text = fs::read_to_string(&log).unwrap_or_default();
        let _ = fs::remove_file(log);
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// How many handoffs the place's state holds.
    fn handoffs(&self) -> usize {
        let place = fs::read_dir(self.home.file("state"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        let kept = fs::read(place.path().join("handoffs.json")).unwrap();
        serde_json::from_slice::<Value>(&kept)
            .unwrap()
            .as_object()
            .unwrap()
            .len()
    }
}

fn read(output: Output) -> (i32, Value) {
    let reply =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|why| panic!("{why}: {output:?}"));
    (output.status.code().unwrap(), reply)
}

/// Whatever is not the Owner's whole profile for this very place, the lead's own key, room and plain body, holds or
/// is refused: no stage is called and nothing is written.
#[test]
fn holds_or_refuses_without_consuming() {
    let desk = Desk::new();
    let ends = |args: &str, starts: &str| {
        let (reason, seen) = desk.lead(args, OPENING);
        assert!(
            reason.as_str().unwrap().starts_with(starts),
            "{starts}: {reason}"
        );
        assert!(seen.is_empty(), "{seen:?}");
    };
    ends("run", "not installed");
    for (change, reason) in [
        (json!({"/enabled": false}), "inactive"),
        (json!({"/extra": true}), "unknown, incomplete or wrong type"),
        (
            json!({"/daily_at": 830}),
            "unknown, incomplete or wrong type",
        ),
        (json!({"/daily_at": "8.30"}), "wrong type: daily_at"),
        (json!({"/limits/source/spend": true}), "spend stays off"),
        (
            json!({"/limits/source/model_pass": 0}),
            "wrong type: a limit",
        ),
    ] {
        desk.profile(change);
        ends("run", reason);
        ends("plan", reason);
    }
    desk.entry(&proofs_host::program::world(), &json!({}));
    ends("run", "no matching place");
    desk.profile(json!({}));

    for forged in [
        json!({"place": desk.home.place}),
        json!({"principal": "ResidentA"}),
        json!({"now_ms": 1}),
        json!({"odd": "secret-word"}),
        json!({"body": "text"}),
    ] {
        let (code, reply) = desk.day(&desk.lead, "run", OPENING, &forged, &[]);
        assert_eq!(code, 4, "{reply}");
        assert!(!reply.to_string().contains("secret-word"));
    }
    let other = desk.home.seat("other");
    assert_eq!(desk.day(&other, "run", OPENING, &json!({}), &[]).0, 4);
    let unbound = desk.day(
        &desk.lead,
        "run",
        OPENING,
        &json!({}),
        &[("ONEIRON_ROOM", "")],
    );
    assert_eq!(
        (unbound.0, &unbound.1["reason"]),
        (3, &json!("missing launch binding: ONEIRON_ROOM"))
    );
    ends("run --mode interactive", "unknown mode");
    ends("resume", "stale read: no checkpoint");
    assert_eq!(
        desk.lead("run", OPENING - 60),
        (
            json!("not due: the opening of this day has not come"),
            vec![]
        )
    );

    let leaves = json!({"room": desk.room, "who": desk.lead.id});
    desk.home.owner("scope.remove_from_room", leaves.clone());
    ends("run", "changed scope");
    desk.home.owner(
        "scope.add_to_room",
        with(&leaves, json!({"history": "Full", "role": null})),
    );
    fs::remove_file(desk.home.file("kit/index.py")).unwrap();
    ends("run --mode one-off", "missing peer: index.py");
}

/// A day runs once, whatever the Owner changes afterwards; one that stopped in the middle goes on where it stopped,
/// and only under the profile it began with.
#[test]
fn held_day_profile_change_does_not_repeat_accepted_ops() {
    let desk = Desk::new();
    desk.profile(json!({"/limits/assignments/pages_per_person_day": 9}));
    let (_, planned) = desk.day(&desk.lead, "plan", OPENING - 9 * 3600, &json!({}), &[]);
    assert_eq!(planned["data"]["at_s"], OPENING, "{planned}");
    let (reason, seen) = desk.lead("run --mode preview", OPENING);
    assert_eq!((reason, seen.len()), (json!("preview"), 16));

    let (code, done) = desk.day(&desk.lead, "run", OPENING, &json!({}), &[]);
    assert_eq!(
        (code, &done["data"]["plan"]["at_s"]),
        (0, &json!(OPENING + DAY)),
        "{done}"
    );
    let log = desk.log();
    let all: Vec<Value> = log.iter().map(|seen| seen["op"].clone()).collect();
    assert_eq!(
        (json!(all), all.len()),
        (done["data"]["executed"].clone(), 17)
    );
    assert_eq!(
        (&log[8]["op"], &log[8]["limits"]["pages_per_person_day"]),
        (&json!("research.assign"), &json!(9))
    );
    desk.profile(json!({"/daily_at": "08:35"}));
    for args in ["run", "run --mode no-sync"] {
        assert_eq!(
            desk.lead(args, OPENING + 600),
            (json!("not due: already consumed"), vec![])
        );
    }
    assert_eq!(desk.handoffs(), 2);

    // The Owner pauses the lead while the ninth operation works: the tenth is not called.
    desk.profile(json!({}));
    let pause = |title: &str| {
        proofs_host::program::note("observation", title, "the Owner's word", &["wake-pause"])
    };
    let paused = format!(
        "#!/bin/sh\nunset ONEIRON_AS\nONEIRON_DOOR='{}' '{}' call notes.create --place '{}' --args-stdin >/dev/null <<'END'\n{}\nEND\n",
        desk.home.door.display(),
        program().display(),
        desk.home.place,
        pause("paused")
    );
    script(&desk.home.file("kit"), "research.assign", &paused);
    let next = OPENING + DAY;
    assert_eq!(desk.lead("run", next), (json!("paused"), all[..9].to_vec()));
    assert_eq!(desk.lead("run", next + 60), (json!("paused"), vec![]));
    desk.home.owner("notes.create", pause("resumed"));
    desk.profile(json!({"/limits/assignments/pages_per_person_day": 8}));
    let (reason, seen) = desk.lead("run", next + 120);
    assert!(
        reason
            .as_str()
            .unwrap()
            .starts_with("stale read: accepted operations"),
        "{reason}"
    );
    assert!(seen.is_empty());
    desk.profile(json!({}));
    assert_eq!(
        desk.lead("resume", next + 180),
        (json!("day complete"), all[9..].to_vec())
    );
    assert_eq!(desk.handoffs(), 4);
}

/// One operation from outside runs once an event, when the kit at the inherited socket permits it by name.
#[test]
fn serve_once_asks_the_kit_and_repeats_no_event() {
    let desk = Desk::new();
    desk.profile(json!({}));
    let serve = |permit: &str| {
        let (kit, child) = UnixStream::pair().unwrap();
        let request = desk.home.file("request");
        fs::write(
            &request,
            json!({"op": "desk.table", "body": {}}).to_string(),
        )
        .unwrap();
        let mut command = desk.command(&desk.lead, "serve-once", OPENING);
        command
            .env("ONEIRON_CONTROL_FD", "3")
            .stdin(fs::File::open(request).unwrap());
        command.stdout(Stdio::piped()).stderr(OwnedFd::from(child));
        std::io::Write::write_all(&mut &kit, permit.as_bytes()).unwrap();
        let (code, reply) = read(command.spawn().unwrap().wait_with_output().unwrap());
        (code, reply["reason"].clone(), desk.log().len())
    };
    if cfg!(target_os = "macos") {
        // day.py currently requires Linux SO_PEERCRED. None of the requests
        // may reach a stage when the peer cannot be authenticated.
        for permit in ["{\"word\": \"no\"}\n", "\"event-1\"\n", "\"event-1\"\n"] {
            assert_eq!(serve(permit), (3, json!("the host failed unexpectedly"), 0));
        }
    } else {
        assert_eq!(
            serve("{\"word\": \"no\"}\n"),
            (4, json!("the kit withheld the operation"), 0)
        );
        assert_eq!(serve("\"event-1\"\n"), (0, json!("desk.table"), 1));
        assert_eq!(serve("\"event-1\"\n"), (0, json!("desk.table"), 0));
    }
    let alone = read(output_of(&mut desk.command(
        &desk.lead,
        "serve-once",
        OPENING,
    )));
    assert_eq!(
        alone.1["reason"],
        "serve-once needs the authenticated kit channel"
    );
}
