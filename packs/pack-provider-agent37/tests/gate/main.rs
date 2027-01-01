//! The pack in a vault, through the Gate, in ONE test binary.

use core_pack_api::ActInput;
use core_pack_api::rows::scope::Place;
use pack_provider_agent37::{body, declaration, verbs, words};
use proofs_host::models::id;
use proofs_host::{Build, Vault, done, refused};

/// Installed beside the scheduler whose port it fills, it holds no account yet, and a person reaches no entry of the port
/// by hand.
#[test]
fn a_person_lists_the_accounts_and_reaches_no_entry_of_the_port() {
    let scheduler = pack_compute_scheduler::declaration();
    let build = Build::default()
        .with_pack(scheduler.clone(), pack_compute_scheduler::body())
        .with_pack(declaration(), body());
    let mut v = Vault::open(build);
    v.install(&scheduler);
    v.install(&declaration());
    let home = Place::whole_world(id("home"));
    let list = v.owner_frame(verbs::ACCOUNT_LIST, ActInput::default(), home);
    let (list, _) = done(list, &verbs::ACCOUNT_LIST);
    let none: Vec<pack_provider_agent37::forms::AccountSeen> = postcard::from_bytes(&list).unwrap();
    assert!(none.is_empty());
    let quote = v.owner_frame(verbs::QUOTE, ActInput::default(), home);
    assert!(!words::ALL.contains(&refused(quote).word));
}
