//! A task given to a builder, checked over the seats' door before and after its claim: the very task, place,
//! builder, revision and brief, and nothing claimed by looking.
#[path = "../src/native/assignment.rs"]
mod assignment;

use assignment::{DoorReader, Stop, Target, Verified, brief_digest, verify};
use core_pack_api::base::hex;
use core_pack_api::rows::scope::Axis;
use pack_tasks::forms::{Brief, DispatchSeen, TaskSeen, TaskState};
use proofs_host::program::{Home, Seat, read, task, text, with, world};
use proofs_host::seats::{at_a_door, id, passed_on};
use serde_json::{Value, json};

struct Table {
    home: Home,
    builder: Seat,
    brief: Value,
}

impl Table {
    fn new() -> Self {
        let home = Home::with(&["tasks"]);
        let builder = home.seat("builder");
        home.give(
            builder.holder(),
            &["memory.read", "tasks.get", "tasks.brief", "tasks.accept"],
        );
        let brief = with(
            &task("")["brief"],
            json!({"objective": "Bind", "limits": ["no glue"], "done_means": ["bound"]}),
        );
        Table {
            home,
            builder,
            brief,
        }
    }

    fn given(&self, more: Value) -> Value {
        let args = with(
            &with(&task("Bind the book"), json!({"brief": self.brief})),
            more,
        );
        let task = self.home.owner("tasks.create", args)["task"].take();
        self.home.owner(
            "tasks.dispatch",
            json!({"gives": [{"task": task, "to": self.builder.id}]}),
        );
        task
    }

    fn target(&self, task: &Value) -> Target {
        let brief: Brief = read(&self.brief);
        Target {
            table: read(&self.home.place),
            task: read(task),
            builder: read(&self.builder.id),
            revision: 1,
            digest: brief_digest(&brief).unwrap().0,
            claimed_try: None,
        }
    }

    fn check(&self, target: &Target) -> Result<Verified, Stop> {
        verify(
            &mut DoorReader::new(&self.home.seats, &self.builder.key()),
            target,
        )
    }
}

#[test]
fn native_assignment() {
    let table = Table::new();
    let (home, builder) = (&table.home, &table.builder);
    let task = table.given(json!({}));
    let target = table.target(&task);

    let seen = table.check(&target).unwrap();
    assert_eq!(json!(seen.brief), table.brief);
    assert_eq!(seen.key.key.len(), 33);
    assert!(table.check(&target).is_ok(), "looking claims nothing");
    let wrong: [(fn(&mut Target), fn(&Stop) -> bool); 5] = [
        (
            |t| t.digest[31] ^= 1,
            |stop| matches!(stop, Stop::DigestMismatch { .. }),
        ),
        (
            |t| t.revision = 2,
            |stop| matches!(stop, Stop::RevisionMismatch { .. }),
        ),
        (
            |t| t.builder = t.task,
            |stop| matches!(stop, Stop::WrongAssignee { .. }),
        ),
        (
            |t| t.claimed_try = Some(t.task),
            |stop| {
                matches!(
                    stop,
                    Stop::WrongState {
                        expected: TaskState::Taken,
                        ..
                    }
                )
            },
        ),
        (|t| t.task = t.builder, |stop| matches!(stop, Stop::Door(_))),
    ];
    for (change, expected) in wrong {
        let mut target = target.clone();
        change(&mut target);
        let stop = table.check(&target).unwrap_err();
        assert!(expected(&stop), "{stop}");
    }
    let elsewhere = Target {
        table: read(&world()),
        ..target.clone()
    };
    assert!(table.check(&elsewhere).is_err());

    let waiting = table.given(json!({ "waits_on": [task] }));
    let stop = table.check(&table.target(&waiting)).unwrap_err();
    assert!(
        matches!(stop, Stop::NotReady | Stop::WrongState { .. }),
        "{stop}"
    );

    // Once claimed, it is the claimant's own try alone.
    let taken = home.by(builder, "tasks.accept", json!({ "task": task }));
    assert_eq!(taken["state"], "Taken", "{taken}");
    let stop = table.check(&target).unwrap_err();
    assert!(matches!(
        stop,
        Stop::WrongState {
            expected: TaskState::Assigned,
            ..
        }
    ));
    let claimed = home.by(builder, "tasks.get", json!({ "task": task }));
    let own = Target {
        claimed_try: Some(read(&claimed["attempt"])),
        ..target.clone()
    };
    assert!(table.check(&own).is_ok());
    let foreign = Target {
        claimed_try: Some(target.task),
        ..target
    };
    assert!(matches!(
        table.check(&foreign),
        Err(Stop::TryMismatch { .. })
    ));
}

#[test]
fn a_wrong_place_dispatch_does_not_verify_at_the_requested_table() {
    let table = Table::new();
    let target = table.target(&table.given(json!({})));
    table.check(&target).unwrap();

    // Keep the real task, receipt and brief intact. Change only the place in the dispatch projection.
    let mut changed = false;
    let answer = |request: &Value| {
        let mut reply = passed_on(&table.home.seats, request);
        if request["params"]["verb"] == "tasks.get" {
            let output = &mut reply["result"]["output_raw"];
            let bytes = hex::decode_vec(text(output)).unwrap();
            let (_, suffix) = postcard::take_from_bytes::<TaskSeen>(&bytes).unwrap();
            let (view, length) = suffix.split_last_chunk::<4>().unwrap();
            assert_eq!(u32::from_le_bytes(*length) as usize, view.len());
            let mut dispatch = postcard::from_bytes::<Option<DispatchSeen>>(view)
                .unwrap()
                .unwrap();
            assert_eq!(dispatch.place, target.table);
            dispatch.place.facet = Axis::One(id("sub-facet"));
            assert_ne!(dispatch.place, target.table);
            let view = postcard::to_allocvec(&Some(dispatch)).unwrap();
            let mut body = bytes[..bytes.len() - suffix.len()].to_vec();
            body.extend(&view);
            body.extend(u32::try_from(view.len()).unwrap().to_le_bytes());
            *output = json!(hex::encode(&body));
            changed = true;
        }
        Some(reply)
    };
    let stop = at_a_door(table.home.machine.folder(), answer, |door| {
        let key = table.builder.key();
        verify(&mut DoorReader::new(door, &key), &target).unwrap_err()
    });
    assert!(changed);
    assert!(matches!(stop, Stop::WrongPlace(_)), "{stop}");
}
