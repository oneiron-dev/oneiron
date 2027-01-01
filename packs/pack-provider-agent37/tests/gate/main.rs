//! The pack in a vault, through the Gate, in ONE test binary.

use core_pack_api::ActInput;
use core_pack_api::rows::scope::Place;
use pack_provider_agent37::{body, declaration, verbs, words};
use proofs_host::models::id;
use proofs_host::{Build, Vault, refused};

/// Installed beside the scheduler whose port it fills, it says that it is not built, and a person reaches no entry of
/// the port by hand.
#[test]
fn a_pack_that_is_not_built_says_so_and_its_entries_are_the_cores() {
    let scheduler = pack_compute_scheduler::declaration();
    let build = Build::default()
        .with_pack(scheduler.clone(), pack_compute_scheduler::body())
        .with_pack(declaration(), body());
    let mut v = Vault::open(build);
    v.install(&scheduler);
    v.install(&declaration());
    let home = Place::whole_world(id("home"));
    let list = v.owner_frame(verbs::ACCOUNT_LIST, ActInput::default(), home);
    assert_eq!(refused(list).word, words::NOT_BUILT);
    let quote = v.owner_frame(verbs::QUOTE, ActInput::default(), home);
    assert_ne!(refused(quote).word, words::NOT_BUILT);
}
