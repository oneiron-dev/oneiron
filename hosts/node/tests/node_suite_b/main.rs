#[path = "../support/clock_profile.rs"]
mod clock_profile;
mod clock_profiles;
mod code_weave;
mod corpus_watch;
#[cfg(target_os = "linux")]
mod house_clock_one;
#[cfg(target_os = "linux")]
mod house_clock_rooms;
#[cfg(target_os = "linux")]
mod house_clock_slow_door;
mod import_folder;
#[path = "../../../../packs/pack-gpu-jobs/tests/laboratory/mod.rs"]
mod laboratory;
mod library_jobs_within_the_grant;
#[path = "../support/limit.rs"]
mod limit;
mod named_http;
mod program_commands;
mod raw_door_answer;
mod rental_claim;
#[path = "../support/rentals.rs"]
mod rentals;
#[path = "../../../../packs/pack-gpu-jobs/tests/laboratory/seats.rs"]
#[allow(dead_code)]
mod seats;
mod update_swap_door;

const SCOPE_OPS: &[&str] = &[
    "describe", "look_up", "output", "launch", "signal", "stop", "forget",
];
