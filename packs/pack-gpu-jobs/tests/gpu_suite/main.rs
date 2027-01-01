#[path = "../laboratory/mod.rs"]
mod laboratory;
#[path = "../laboratory/meter.rs"]
mod meter;
#[path = "../laboratory/seats.rs"]
pub mod seats;

#[path = "../laboratory/results.rs"]
mod results;

mod a_member_pages_reports;
mod another_pack_asks_the_same;
mod catalogue;
mod fleet_box_state_and_loss;
mod fleet_cache_list_and_make_room;
mod fleet_change_who_takes_work;
mod fleet_estimate_and_job_window;
mod fleet_which_box_would_fit;
mod gpu_load_closes_admission;
mod lane_job_kind_at_a_place;
mod lead_order_by_ticket;
mod seat_rent_as_its_lead_bound;

use core_pack_api::Declaration;
use laboratory::{Backend, StandIn};
use proofs_host::{Build, Vault};

fn without_talk<B: Backend + Send + Sync + 'static>(
    (scope, body): (Declaration, StandIn<B>),
) -> Build {
    Build::default()
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .with_pack(scope, body)
}

fn installed(build: Build) -> Vault {
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    for pack in packs {
        vault.install(&pack);
    }
    vault
}
