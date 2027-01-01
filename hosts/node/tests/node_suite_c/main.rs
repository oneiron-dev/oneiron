#[path = "../support/clock_profile.rs"]
mod clock_profile;
mod definition;
#[path = "../support/door.rs"]
mod door_support;

#[path = "../support/tls.rs"]
mod tls;

mod a_vault_is_made_with_the_stock_packs_in_force;
#[cfg(target_os = "linux")]
mod company_clock;
mod handover;
mod library_verify_a_copy;
mod two_machines_link_over_a_network_at_the_outside_door;
mod update_pin_transition;
#[cfg(target_os = "linux")]
mod wake_definition;

#[path = "../update/mod.rs"]
mod update;
