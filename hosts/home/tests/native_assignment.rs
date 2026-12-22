//! A task given to a builder, checked over the seats' door before and after its claim: the very task, place,
//! builder, revision and brief, and nothing claimed by looking.
#[path = "../src/native/assignment.rs"]
mod assignment;

use assignment::{DoorReader, Stop, Target, Verified, brief_digest, verify};
use pack_tasks::forms::{Brief, TaskState};
use proofs_host::program::{Home, Seat, read, task, with, world};
use serde_json::{Value, json};

struct Table {
    home: Home,
    builder: Seat,
    brief: Value,
}

impl Table {
    /// A task of the brief, given to the builder; what else its creation says.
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

    fn check(&self, by: &Seat, target: &Target) -> Result<Verified, Stop> {
        verify(&mut DoorReader::new(&self.home.seats, &by.key()), target)
    }
}

#[test]
fn native_assignment() {
    let home = Home::with(&["tasks"]);
    let (builder, other) = (home.seat("builder"), home.seat("other"));
    let powers = ["memory.read", "tasks.get", "tasks.brief"];
    home.give(builder.holder(), &[&powers[..], &["tasks.accept"]].concat());
    home.give(other.holder(), &powers);
    let brief = with(
        &task("")["brief"],
        json!({"objective": "Bind", "limits": ["no glue"], "done_means": ["bound"]}),
    );
    let table = Table {
        home,
        builder,
        brief,
    };
    let (home, builder) = (&table.home, &table.builder);
    let task = table.given(json!({}));
    let target = table.target(&task);

    let seen = table.check(builder, &target).unwrap();
    assert_eq!(
        (json!(seen.brief), json!(seen.key.key.len())),
        (table.brief.clone(), json!(33))
    );
    assert!(
        table.check(builder, &target).is_ok(),
        "looking claims nothing"
    );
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
        let stop = table.check(builder, &target).unwrap_err();
        assert!(expected(&stop), "{stop}");
    }
    let elsewhere = Target {
        table: read(&world()),
        ..target.clone()
    };
    assert!(table.check(builder, &elsewhere).is_err());

    // A change of the brief ends the old revision, and a task that waits on another is not ready.
    let waiting = table.given(json!({ "waits_on": [task] }));
    let stop = table.check(builder, &table.target(&waiting)).unwrap_err();
    assert!(
        matches!(stop, Stop::NotReady | Stop::WrongState { .. }),
        "{stop}"
    );

    // Once claimed, it is the claimant's own try alone.
    let taken = home.by(builder, "tasks.accept", json!({ "task": task }));
    assert_eq!(taken["state"], "Taken", "{taken}");
    let stop = table.check(builder, &target).unwrap_err();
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
    assert!(table.check(builder, &own).is_ok());
    let foreign = Target {
        claimed_try: Some(target.task),
        ..target
    };
    assert!(matches!(
        table.check(builder, &foreign),
        Err(Stop::TryMismatch { .. })
    ));
}
