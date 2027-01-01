//! What the reads answer, and to whom.

use crate::bench::{Bench, RUN_MS, home};
use crate::service::{Fault, On};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use forms_compute::names::{op, words as said};
use forms_compute::rent::{OfferFacts, QuoteReply};
use forms_compute::{CashRisk, IsolationTier, NetworkEgress, TerminationMode};
use pack_provider_standin::{verbs, words};
use proofs_host::models::id;
use proofs_host::refused;

/// An offer's maximum holds its start, its run, its disk and its end, each rounded up by itself.
#[test]
fn a_quote_is_exact_to_the_end_of_the_box_and_says_what_it_cannot_do() {
    let mut b = Bench::new();
    let mut ask = b.quote_ask();
    let reply = b.quote(&ask);
    let small = &reply.offers[0];
    assert_eq!((small.class.as_str(), reply.offers.len()), ("small", 2));
    let OfferFacts {
        run_max,
        startup_max,
        storage_max,
        teardown_max,
        ..
    } = small.facts;
    // 90,000 an hour: 10 minutes, 30 seconds and one minute; the disk at 1,000 an hour for all of it.
    assert_eq!(
        (run_max, startup_max, teardown_max, storage_max),
        (15_000, 750, 1_500, 192)
    );
    assert_eq!(small.maximum, 17_442);
    assert_eq!(
        small.termination,
        TerminationMode::ProviderHardEnd { run_ms: RUN_MS }
    );
    assert_eq!(small.cash, CashRisk::Impossible);
    let span = RUN_MS + 90_000;
    assert_eq!(small.latest_accept, Moment(ask.spec.ext.deadline.0 - span));
    assert_eq!(small.ends_at, ask.spec.ext.deadline);

    // Each thing it has not is said, and then the service is not even asked.
    let asked = b.far.asked(On::Quote);
    ask.spec.ext.isolation_tier = IsolationTier::Container;
    ask.spec.ext.network_egress = NetworkEgress::Direct;
    let reply = b.quote(&ask);
    let denied: Vec<_> = reply.denials.iter().map(|no| no.word.clone()).collect();
    assert!(reply.offers.is_empty());
    assert_eq!(denied, [said::ISOLATION, said::EGRESS]);
    assert_eq!(b.far.asked(On::Quote), asked);

    let mut ask = b.quote_ask();
    ask.spec.resources.memory_mib = 8_192;
    let reply = b.quote(&ask);
    assert_eq!(
        (reply.offers.len(), &reply.denials[0].word),
        (1, &said::TOO_LARGE)
    );
    ask.spec.ext.deadline = Moment(b.v.now() + span);
    assert!(
        b.quote(&ask)
            .denials
            .iter()
            .any(|no| no.word == said::DEADLINE)
    );
}

/// The port is the scheduler's, and a request names the account exactly as it is enrolled.
#[test]
fn another_pack_another_account_and_another_enrolment_are_refused() {
    let mut b = Bench::new();
    let ask = b.quote_ask();
    let other = b.ask_as::<QuoteReply>(&Name::new("another"), op::QUOTE, &ask);
    assert_eq!(other, Err(words::NOT_THE_SCHEDULER));
    let by_hand = b.v.owner_frame(verbs::QUOTE, ActInput::default(), home());
    assert_ne!(refused(by_hand).word, words::UNREADABLE);

    let mut wrong = ask.clone();
    wrong.ctx.account = id("nobody's");
    let wrong = b.ask::<QuoteReply>(op::QUOTE, &wrong);
    assert_eq!(wrong, Err(words::NO_SUCH_ACCOUNT));
    let mut wrong = ask.clone();
    wrong.ctx.binding_commit = id("an older enrolment");
    assert_eq!(
        b.ask::<QuoteReply>(op::QUOTE, &wrong),
        Err(words::WRONG_ACCOUNT)
    );
    let mut wrong = ask;
    wrong.ctx.v = 2;
    assert_eq!(
        b.ask::<QuoteReply>(op::QUOTE, &wrong),
        Err(words::WRONG_ACCOUNT)
    );
    assert_eq!(b.far.service.seen().len(), 0);
}

/// A page is as the service states it: its watermark, and whether it is whole.
#[test]
fn the_meter_is_read_a_page_at_a_time_with_its_watermark() {
    let mut b = Bench::new();
    for one in ["one", "two", "three"] {
        b.a_box(one);
    }
    let names = ["one", "two", "three"].map(|one| b.label_of(one));
    let first = b.meter("");
    assert_eq!((first.boxes.len(), first.postings.len()), (3, 0));
    assert_eq!(first.funds[0].remaining, Some(5_000_000));

    // Every box ends by itself, at the time it was made with.
    b.later(RUN_MS);
    let first = b.meter("");
    assert!(first.whole && first.boxes.is_empty());
    let second = b.meter(first.next.as_deref().expect("another page"));
    assert_eq!(
        (first.postings.len(), second.postings.len(), second.next),
        (2, 1, None)
    );
    let billed = first.postings.iter().chain(&second.postings);
    for posting in billed {
        assert!(names.contains(&posting.lease_tag) && posting.settled);
        assert_eq!(posting.amount, 15_000);
    }

    b.far.far().lay(On::Meter, Fault::Behind(RUN_MS));
    let behind = b.meter("");
    assert!(behind.through < behind.as_of && behind.postings.is_empty());
    b.far.far().lay(On::Meter, Fault::Partial);
    assert!(!b.meter("").whole);
}
