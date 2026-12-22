//! The walk: end-to-end tests through `Gate::open`, `call`, `tick` and `receive`. Written by its own builder.
//!
//! One file per item of DESIGN.md's "What a bare node can do", each walking the item's sentences
//! in order through the four entries only; `ga_across_entries.rs` walks GA-1 to GA-10 of step 3,
//! 1.17 where one entry alone cannot show them. A sentence that passes is a passing test; one that
//! does not is a test of its own, `#[ignore]`d with its diagnosis above it. The table of all of
//! them is `crates/gate/NOTES-WALK.md`.

pub(crate) mod bench;

mod ga_across_entries;
mod bytes_on_two_machines;
mod pack_work_on_two_machines;
mod pack_work_about_an_erased_row;
mod hand_over_under_the_policy;
mod hand_over_in_the_list_form;
mod hear_on_two_machines;
mod receipts_judged_on_another_machine;
mod model_read_on_another_machine;
mod held_row_on_two_machines;
mod readers_on_two_machines;
mod servedfloor_copies;
mod root_hand_over_signed;
mod pin_before_binding;
mod model_id_exchange;

mod item_01_made_and_opened;
mod item_02_people_and_grants;
mod item_03_projects;
mod item_04_machines;
mod item_05_memory;
mod item_06_judgement;
mod item_07_secrets_and_money;
mod item_08_settings_and_schedule;
pub(crate) mod crypto_policy;
mod sealed_row;
mod item_09_export_import;
mod item_10_packs;
mod round_6;
mod test_pack;
mod text_door;
mod keeper;
