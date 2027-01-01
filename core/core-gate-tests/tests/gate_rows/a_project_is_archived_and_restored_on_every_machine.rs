//! Project status travels with its entity. Concurrent writes use LaterStamp, even
//! when one side only renamed the project and left its archived status unchanged.

use crate::laboratory::*;
use core_base::register::Name;
use core_gate::core_body::part_a::project::{
    ARCHIVE, READ, READ_CHILDREN, RENAME, RESTORE, RenameInput,
};
use core_gate::{Gate, Ports};
use core_project::read::{Child, ProjectSeen};
use core_project::{
    ProjectId,
    ProjectStatus::{self, Active, Archived},
};
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::Place;
use core_rows::store::RowKey;
use serde::Serialize;

#[derive(Clone, Copy, Debug)]
enum Machine {
    Laptop,
    Mac,
}
use Machine::*;

struct Two {
    laptop: Lab,
    mac: Gate,
    owner: Device,
    root: ProjectId,
    project: ProjectId,
    place: Place,
}

impl Two {
    fn new() -> Self {
        let mut laptop = Lab::rooted();
        let owner = laptop.next_owner_device();
        let root = laptop.root_project();
        let (project, place) = laptop.start_project("Garden", None);
        let mut mac = laptop.pair_in_full_with_ports(Ports::default());
        laptop.exchange(&mut mac);
        Self {
            laptop,
            mac,
            owner,
            root,
            project,
            place,
        }
    }

    fn check(&mut self, on: Machine, expected: ProjectStatus) {
        let mut read = |verb, id: ProjectId| match on {
            Laptop => self.laptop.call(OWNER, verb, &id),
            Mac => call_on(
                &mut self.mac,
                &self.owner,
                verb,
                &id,
                self.laptop.next().recording.0,
            ),
        };
        let kids: Vec<Child> = done_as(read(READ_CHILDREN, self.root));
        let child = kids
            .into_iter()
            .find(|c| c.project == self.project)
            .expect("project listed");
        let seen: Option<ProjectSeen> = done_as(read(READ, self.project));
        assert_eq!(child.status, expected, "{on:?} children");
        assert_eq!(
            seen.expect("project readable").status,
            expected,
            "{on:?} project"
        );

        let gate = match on {
            Laptop => &self.laptop.gate,
            Mac => &self.mac,
        };
        let key = RowKey::by_id(TABLE_ENTITY, self.project.0);
        assert!(
            !core_memory::is_archived(&gate.store.snapshot(), &key),
            "{on:?} has a local archive mark"
        );
    }

    fn write(&mut self, on: Machine, verb: Name, args: &impl Serialize, ms: u64) {
        let gate = match on {
            Laptop => &mut self.laptop.gate,
            Mac => &mut self.mac,
        };
        let returned: ProjectId =
            done_as(call_on_at(gate, &self.owner, verb, args, self.place, ms));
        assert_eq!(returned, self.project);
    }

    fn sync(&mut self, expected: ProjectStatus) {
        self.laptop.exchange(&mut self.mac);
        self.check(Laptop, expected);
        self.check(Mac, expected);
    }
}

#[test]
fn an_archive_on_one_machine_reads_archived_on_the_other_after_a_sync() {
    let mut two = Two::new();
    let project = two.project;
    two.check(Laptop, Active);
    two.check(Mac, Active);

    let archived: ProjectId = two.laptop.read_at(OWNER, ARCHIVE, &project, two.place);
    assert_eq!(archived, project);
    two.check(Laptop, Archived);
    two.check(Mac, Active);
    two.sync(Archived);

    let ms = two.laptop.next().recording.0;
    two.write(Mac, RESTORE, &project, ms);
    two.check(Mac, Active);
    two.check(Laptop, Archived);
    two.sync(Active);

    let ms = two.laptop.next().recording.0;
    two.write(Laptop, ARCHIVE, &project, ms);
    two.sync(Archived);

    // The laptop restores. The Mac restores then archives. Only their relative times change.
    for ([restore, reopen, archive], expected) in
        [([100, 200, 300], Archived), ([400, 100, 200], Active)]
    {
        let base = two.laptop.next().recording.0;
        two.write(Laptop, RESTORE, &project, base + restore);
        two.write(Mac, RESTORE, &project, base + reopen);
        two.write(Mac, ARCHIVE, &project, base + archive);
        two.laptop.later(600);
        two.sync(expected);
    }

    let ms = two.laptop.next().recording.0;
    two.write(Laptop, ARCHIVE, &project, ms);
    two.sync(Archived);
    let tie = two.laptop.next().recording.0 + 500;
    let rename = RenameInput {
        project,
        name: "Garden Renamed Apart".into(),
    };
    two.write(Laptop, RESTORE, &project, tie);
    two.write(Mac, RENAME, &rename, tie);
    two.laptop.later(1_000);
    two.sync(if two.laptop.gate.machine() > two.mac.machine() {
        Active
    } else {
        Archived
    });
}
