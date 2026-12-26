//! Row a-project-is-archived-and-restored: a Project's archived/active status rides on its
//! travelling entity (`memory.entity`), never Memory's local archive mark, so after a sync every
//! machine reads the same status and two machines that set it apart converge by `LaterStamp`
//! (`(stamp.when, stamp.machine, version)`).

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::Reach;
use core_gate::core_body::part_a::project::{
    ARCHIVE, READ, READ_CHILDREN, RENAME, RESTORE, RenameInput,
};
use core_gate::core_body::part_b::machine::{ResidenceArgs, SET_RESIDENCE};
use core_gate::open::vault_place;
use core_gate::{Gate, Ports};
use core_machine::{MachineId, ResidenceLevel};
use core_project::read::{Child, ProjectSeen};
use core_project::{ProjectId, ProjectStatus};
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::Place;
use core_rows::store::RowKey;
use laboratory::*;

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
        let mut laptop = Lab::with_packs(Vec::new());
        let owner = laptop.next_owner_device();
        let root = laptop.root_project();
        let (project, place) = laptop.start_project("Garden", None);
        let mac = laptop.pair_shallow(Reach::Vault, Ports::default());
        let (machine, level) = (MachineId(mac.machine()), ResidenceLevel::FullCopy);
        laptop.owner(SET_RESIDENCE, &ResidenceArgs { machine, level });
        let mut two = Two {
            laptop,
            mac,
            owner,
            root,
            project,
            place,
        };
        two.sync();
        two
    }

    fn sync(&mut self) {
        self.laptop.exchange(&mut self.mac);
    }

    fn status_on_laptop(&mut self) -> (ProjectStatus, ProjectStatus) {
        let kids: Vec<Child> = decode(
            &done(
                self.laptop
                    .call_at(OWNER, READ_CHILDREN, &self.root, vault_place()),
            )
            .0,
        );
        let child_status = kids
            .into_iter()
            .find(|c| c.project == self.project)
            .expect("project listed on laptop")
            .status;
        let seen: Option<ProjectSeen> = decode(
            &done(
                self.laptop
                    .call_at(OWNER, READ, &self.project, vault_place()),
            )
            .0,
        );
        let one_status = seen.expect("project readable on laptop").status;
        (child_status, one_status)
    }

    fn status_on_mac(&mut self) -> (ProjectStatus, ProjectStatus) {
        let ms_kids = self.laptop.next().recording.0;
        let kids: Vec<Child> = decode(
            &done(call_on_at(
                &mut self.mac,
                &self.owner,
                READ_CHILDREN,
                &self.root,
                vault_place(),
                ms_kids,
            ))
            .0,
        );
        let child_status = kids
            .into_iter()
            .find(|c| c.project == self.project)
            .expect("project listed on mac")
            .status;
        let ms_one = self.laptop.next().recording.0;
        let seen: Option<ProjectSeen> = decode(
            &done(call_on_at(
                &mut self.mac,
                &self.owner,
                READ,
                &self.project,
                vault_place(),
                ms_one,
            ))
            .0,
        );
        let one_status = seen.expect("project readable on mac").status;
        (child_status, one_status)
    }

    fn on_laptop_at<T: serde::Serialize>(
        &mut self,
        verb: core_base::register::Name,
        args: &T,
        ms: u64,
    ) {
        let returned: ProjectId = decode(
            &done(call_on_at(
                &mut self.laptop.gate,
                &self.owner,
                verb,
                args,
                self.place,
                ms,
            ))
            .0,
        );
        assert_eq!(returned, self.project);
    }

    fn on_mac_at<T: serde::Serialize>(
        &mut self,
        verb: core_base::register::Name,
        args: &T,
        ms: u64,
    ) {
        let returned: ProjectId = decode(
            &done(call_on_at(
                &mut self.mac,
                &self.owner,
                verb,
                args,
                self.place,
                ms,
            ))
            .0,
        );
        assert_eq!(returned, self.project);
    }
}

#[test]
fn an_archive_on_one_machine_reads_archived_on_the_other_after_a_sync() {
    let mut two = Two::new();
    let project = two.project;
    let entity_key = RowKey::by_id(TABLE_ENTITY, project.0);

    // 1. Both machines start active before any status write.
    assert_eq!(
        two.status_on_laptop(),
        (ProjectStatus::Active, ProjectStatus::Active)
    );
    assert_eq!(
        two.status_on_mac(),
        (ProjectStatus::Active, ProjectStatus::Active)
    );

    // 2. Archive on the laptop: carries no Memory local archive mark, travels to the mac on sync.
    let returned: ProjectId =
        decode(&done(two.laptop.call_at(OWNER, ARCHIVE, &project, two.place)).0);
    assert_eq!(returned, two.project);
    assert!(
        !core_memory::is_archived(&two.laptop.rows(), &entity_key),
        "Memory's local archive mark must not be the carrier",
    );
    assert_eq!(
        two.status_on_laptop(),
        (ProjectStatus::Archived, ProjectStatus::Archived)
    );

    two.sync();
    assert_eq!(
        two.status_on_mac(),
        (ProjectStatus::Archived, ProjectStatus::Archived)
    );
    assert!(!core_memory::is_archived(
        &two.mac.store.snapshot(),
        &entity_key
    ));

    // 3. Restore on the mac: travels back to the laptop on sync.
    let ms = two.laptop.next().recording.0;
    two.on_mac_at(RESTORE, &project, ms);
    assert_eq!(
        two.status_on_mac(),
        (ProjectStatus::Active, ProjectStatus::Active)
    );

    two.sync();
    assert_eq!(
        two.status_on_laptop(),
        (ProjectStatus::Active, ProjectStatus::Active)
    );

    // 4. Two machines set status apart: Replica's `LaterStamp` rule settles both to the later
    //    `(stamp.when, stamp.machine, version)` regardless of which side made which change.
    // 4a. Start both from Archived, then laptop restores at t+100 while mac restores-then-archives
    //     at t+300: later archive wins on both.
    let ms = two.laptop.next().recording.0;
    two.on_laptop_at(ARCHIVE, &project, ms);
    two.sync();
    assert_eq!(
        two.status_on_laptop(),
        (ProjectStatus::Archived, ProjectStatus::Archived)
    );
    assert_eq!(
        two.status_on_mac(),
        (ProjectStatus::Archived, ProjectStatus::Archived)
    );

    let base = two.laptop.next().recording.0;
    two.on_laptop_at(RESTORE, &project, base + 100);
    two.on_mac_at(RESTORE, &project, base + 200);
    two.on_mac_at(ARCHIVE, &project, base + 300);
    two.laptop.later(500);
    two.sync();
    assert_eq!(
        two.status_on_laptop(),
        (ProjectStatus::Archived, ProjectStatus::Archived)
    );
    assert_eq!(
        two.status_on_mac(),
        (ProjectStatus::Archived, ProjectStatus::Archived)
    );

    // 4b. Reversed: mac restores-then-archives at t+100..t+200 while laptop restores at t+400:
    //     later restore wins on both.
    let base = two.laptop.next().recording.0;
    two.on_mac_at(RESTORE, &project, base + 100);
    two.on_mac_at(ARCHIVE, &project, base + 200);
    two.on_laptop_at(RESTORE, &project, base + 400);
    two.laptop.later(600);
    two.sync();
    assert_eq!(
        two.status_on_laptop(),
        (ProjectStatus::Active, ProjectStatus::Active)
    );
    assert_eq!(
        two.status_on_mac(),
        (ProjectStatus::Active, ProjectStatus::Active)
    );

    // 4c. Exact same-millisecond tie: both start Archived; laptop restores at `tie` (Active) while
    //     mac renames at the exact same `tie` (staying Archived). Both converge to the same status
    //     broken deterministically by greater `stamp.machine`.
    let ms = two.laptop.next().recording.0;
    two.on_laptop_at(ARCHIVE, &project, ms);
    two.sync();
    let tie = two.laptop.next().recording.0 + 500;
    let rename = RenameInput {
        project: two.project,
        name: "Garden Renamed Apart".into(),
    };
    two.on_laptop_at(RESTORE, &project, tie);
    two.on_mac_at(RENAME, &rename, tie);
    two.laptop.later(1_000);
    two.sync();
    let expected = if two.laptop.gate.machine() > two.mac.machine() {
        ProjectStatus::Active
    } else {
        ProjectStatus::Archived
    };
    assert_eq!(two.status_on_laptop(), (expected, expected));
    assert_eq!(two.status_on_mac(), (expected, expected));
}
