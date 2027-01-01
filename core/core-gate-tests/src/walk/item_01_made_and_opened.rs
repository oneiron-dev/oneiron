use super::bench::*;
use crate::open::Start;

#[test]
#[ignore = "DESIGN step 1 vs step 2 4.5: starts B and C are made with no way back in"]
fn item_1_starts_b_and_c_are_made_with_a_way_back_in() {
    let b = Folders::new();
    let gate = opened(open_in(&b, Start::HostedFor { account: id("account") }, at(1_000)));
    assert!(gate.folded.people.recovery_root_of(&first_person(&gate)).is_some(), "start B");
    let c = Folders::new();
    let gate = opened(open_in(&c, Start::NoRootYet, at(1_000)));
    assert!(gate.folded.people.recovery_root_of(&first_person(&gate)).is_some(), "start C");
}
