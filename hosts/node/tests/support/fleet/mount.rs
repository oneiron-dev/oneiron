use core_base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use pack_gpu_jobs::fleet::snapshot::{Mount, Probe, Reading};

pub fn probe(id: Id, role: Name, volume: Id, lane: Place, total: u64, free: u64) -> Probe {
    Probe {
        mount: Mount {
            id,
            role,
            volume,
            lane,
            floor: 0,
            booked: 0,
            quota: None,
        },
        elapsed_ms: 1,
        result: Some(Reading {
            total,
            free,
            used: total - free,
            folders: vec![],
        }),
    }
}
