//! Lab packs for a personal table with file uses and jobs that run by a civil clock.
use super::laboratory::*;
use core_base::register::Name;
use core_checkin::classes::{REVERSIBLE_WORK, WIDEN_OTHERS_GRANT};
use core_checkin::{Mode, Subject, Whom};
use core_decls::grant::powers;
use core_decls::schedule::{JobDecl, Trigger, When};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_gate::core_body::part_b::machine::{MachineArgs, PICK_HOME};
use core_gate::core_body::part_b::replica::EXPORT;
use core_gate::open::vault_place;
use core_gate::{Gate, Ports};
use core_pack_api::Answer;
use core_people::PersonId;
use core_replica::copies::{Fullness, Missing, VaultArchive, verify_archive};
use core_rows::scope::{Axis, Place};
use core_rows::store::{Batch, Draft, RowKey, View};
use core_schedule::{DueKey, DueRow, KnownZones, ZoneOffsets};
use std::sync::Arc;

pub const MAIL: Name = Name::new("post.mail");
pub const INCLUDE: Name = Name::new("post.include_members");
const KEEP: Name = Name::new("post.keep");

fn switch(key: Name) -> KeyDecl {
    KeyDecl::new(
        key,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
}

pub fn mailboxes() -> Lab {
    let mut pack = declared(Name::new("post"), &[]);
    pack.keys.push(switch(INCLUDE).risky());
    pack.kinds
        .push(table(&MAIL).personal_rows_exported_under(INCLUDE));
    pack.verbs.push(writes(&pack.name, &KEEP));
    let mail = pack_of(pack, |run| {
        let file: Vec<u8> = run.args();
        let hash = run.core.stage_blob(&file)?;
        let key = RowKey::by_id(MAIL, run.cx.act);
        let draft = Draft::of(key.clone(), MAIL, run.cx.place, &hash);
        Ok(Answer {
            batch: Batch::new().put(draft).use_blob(key, hash),
            ..Answer::default()
        })
    });
    Lab::with_packs(vec![mail])
}

pub fn mailbox(person: PersonId) -> Place {
    Place {
        facet: Axis::One(person.0),
        ..vault_place()
    }
}

impl Lab {
    pub fn post(&mut self, to: PersonId, bytes: &[u8]) {
        done(self.call_at(OWNER, KEEP, &bytes, mailbox(to)));
    }

    pub fn peer_with_home(&mut self) -> Lab {
        self.owner(
            PICK_HOME,
            &MachineArgs {
                machine: self.machine(),
            },
        );
        self.pair_in_folder()
    }

    pub fn peer_export(&mut self, peer: &mut Gate) -> VaultArchive {
        let answer = self.call_on_peer_at(peer, OWNER, EXPORT, &(), vault_place());
        VaultArchive::from_files(decode(&done(answer).0))
    }
}

#[derive(serde::Deserialize)]
pub struct Manifest {
    pub full_copy: bool,
    pub full_as_of: Option<serde_json::Value>,
    pub missing: Vec<Missing>,
}

impl Manifest {
    /// The archive writes just the home point of a signed comparison, not the whole record.
    pub fn assert_fullness(&self, expected: Fullness) {
        let not_proved = self.missing.iter().find_map(|m| match m {
            Missing::NotProvedFull { why } => Some(why),
            _ => None,
        });
        let (full, as_of, why) = match expected {
            Fullness::NotProved(why) => (false, None, Some(why)),
            Fullness::ProvedFull => (true, None, None),
            Fullness::FullAsOf(point) => (
                true,
                Some(serde_json::json!({
                    "home": point.home.0.to_hex(), "seq": point.seq, "at": point.at.0,
                })),
                None,
            ),
        };
        assert_eq!(self.full_copy, full);
        assert_eq!(self.full_as_of, as_of);
        assert_eq!(not_proved, why.as_ref());
    }
}

pub fn manifest(archive: &VaultArchive) -> Manifest {
    verify_archive(archive).unwrap();
    serde_json::from_slice(&archive.files()["manifest.json"]).unwrap()
}

pub fn places(archive: &VaultArchive, kind: Name) -> Vec<Place> {
    #[derive(serde::Deserialize)]
    struct Line {
        place: Place,
    }
    let bytes = &archive.files()[&format!("kinds/{kind}.jsonl")];
    serde_json::Deserializer::from_slice(bytes)
        .into_iter::<Line>()
        .map(|line| line.unwrap().place)
        .collect()
}

pub const MANUAL: Name = Name::new("clock.manual");
pub const AUTO: Name = Name::new("clock.auto");
pub const HOME_SIBLING: Name = Name::new("clock.home_sibling");
pub const SIBLING: Name = Name::new("clock.sibling");
pub const ON: Name = Name::new("clock.on");
pub const CADENCE: Name = Name::new("clock.cadence");
const RANG: Name = Name::new("clock.rang");
const ZONE: &str = "Asia/Tokyo";

pub fn tokyo() -> Ports {
    Ports::default().with_known_zones(KnownZones(
        [(ZONE.to_string(), ZoneOffsets::fixed(9 * 3600))].into(),
    ))
}

pub fn morning(minute: u8) -> Trigger {
    Trigger::Civil {
        hour: 9,
        minute,
        zone: ZONE.into(),
        days: vec![],
    }
}

pub fn civil_clock() -> Lab {
    let mut pack = declared(Name::new("clock"), &[]);
    pack.grant_asked.powers.insert(powers::WORK);
    pack.kinds.push(table(&RANG));
    let mut cadence = KeyDecl::new(
        CADENCE,
        morning(2).to_value(),
        morning(2).to_value(),
        CompareRule::NotComparable,
    );
    cadence.on_change.jobs_armed_again.push(AUTO);
    pack.keys = vec![switch(ON), cadence];
    pack.jobs = vec![
        JobDecl::new(MANUAL, When::PerArming)
            .under_power(powers::WORK)
            .armed_under(powers::WORK),
        JobDecl::new(AUTO, When::Setting(CADENCE))
            .under_power(powers::WORK)
            .switched_by(ON),
    ];
    pack.verbs = vec![writes(&pack.name, &MANUAL), writes(&pack.name, &AUTO)];
    let clock = pack_of(pack, |run| {
        let key = ring(run.verb);
        let draft = Draft::of(key, RANG, run.cx.place, &run.cx.at);
        Ok(Answer {
            batch: Batch::new().put(draft),
            ..Answer::default()
        })
    });
    Lab::open_on(Rooting::Rooted, vec![clock], Arc::new(tokyo))
}

pub fn civil_clock_with_siblings(ports: Arc<dyn Fn() -> Ports>) -> Lab {
    let mut pack = declared(Name::new("clock"), &[]);
    pack.grant_asked.powers.insert(powers::WORK);
    pack.kinds.push(table(&RANG));
    let mut cadence = KeyDecl::new(
        CADENCE,
        morning(2).to_value(),
        morning(2).to_value(),
        CompareRule::NotComparable,
    );
    cadence.on_change.jobs_armed_again.push(AUTO);
    pack.keys = vec![switch(ON), cadence];
    pack.jobs = vec![
        JobDecl::new(MANUAL, When::PerArming)
            .under_power(powers::WORK)
            .armed_under(powers::WORK),
        JobDecl::new(AUTO, When::Setting(CADENCE))
            .under_power(powers::WORK)
            .switched_by(ON),
        JobDecl::new(HOME_SIBLING, When::Every { period_ms: 60_000 })
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(powers::WORK)
            .armed_under(powers::WORK),
        JobDecl::new(SIBLING, When::Every { period_ms: 60_000 })
            .under_power(powers::WORK)
            .armed_under(powers::WORK),
    ];
    pack.verbs = vec![
        writes(&pack.name, &MANUAL),
        writes(&pack.name, &AUTO),
        writes(&pack.name, &HOME_SIBLING),
        writes(&pack.name, &SIBLING),
    ];
    let clock = pack_of(pack, |run| {
        let key = ring(run.verb);
        let draft = Draft::of(key, RANG, run.cx.place, &run.cx.at);
        Ok(Answer {
            batch: Batch::new().put(draft),
            ..Answer::default()
        })
    });
    let mut lab = Lab::bare_on(Rooting::Rooted, vec![clock.clone(), probe()], ports);
    for class in [REVERSIBLE_WORK, WIDEN_OTHERS_GRANT] {
        lab.mode(Whom::Everyone, Subject::Class(class), Mode::NeverAsk);
    }
    lab.install(&clock.0);
    lab
}

pub fn ring(job: &Name) -> RowKey {
    RowKey::new(RANG, job.as_str().as_bytes().to_vec())
}

pub fn due(gate: &Gate, job: Name) -> Option<DueRow> {
    let row = gate
        .store
        .snapshot()
        .get(&DueKey::new(job, None).row_key())?;
    DueRow::from_row(&row)
}
