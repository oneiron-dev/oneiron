//! What the Gate hands a body of its own act (the packs' needs HEALTH-RANDOM, ESIGN-LINK, RANK-N2,
//! TASKS-CALLER-PACK, CRIT-RUN-ACTOR), from a pack's seat: the example pack `usher`.

use super::home;
use super::usher::{ACT_FACTS, ActFacts, vault};

/// The promise of `CoreCalls::act_spent_micros` (need RANK-N2): the time is handed in whole
/// milliseconds, so a body can not time a read of a row it is not shown against a read of a row that is absent.
#[test]
fn a_body_reads_the_time_its_run_has_taken_in_whole_milliseconds() {
    let mut vault = vault();
    for _ in 0..3 {
        let facts: ActFacts = vault.owner(ACT_FACTS, &(), home());
        let (first, second) = facts
            .spent
            .expect("the base host hands a steady clock: the time is measured");
        assert_eq!((first % 1_000, second % 1_000), (0, 0), "{first} then {second}");
    }
}
