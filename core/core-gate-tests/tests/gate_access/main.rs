//! The Gate's access tests in ONE test binary (`cargo test -p core-gate-tests --test gate_access`):
//! one link where there were twelve. Each file is a module with a laboratory of its own, and a
//! test's name is `<file>::<test>`.

mod a_person_reads_its_own_id_with_no_grant;
mod app_catalogue_pack_holder_id;
mod app_read_own_held_acts_json;
mod caller_program_grant;
mod checkin_own_ask;
mod export_with_secrets_setting;
mod grant_hosted_guests;
mod grant_pact_disconnect;
mod grant_pact_resign;
mod grant_pact_scoped;
mod grant_show_ended_at_and_ending_actor;
mod list_verbs_class_and_spends;
mod private_thread_and_memory_redact;
