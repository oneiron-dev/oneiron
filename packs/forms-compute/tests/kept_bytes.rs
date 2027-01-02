//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type the scheduler publishes, and written again to the same bytes. A form with no line is found too.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

use forms_compute as forms;
use forms_compute::{rent, seen};

/// As `matching_forms!`, for enums: the line is a list that holds every case.
macro_rules! every_case {
    ($kept:ident, $source:ident, $publisher:path; $($name:ident),+ $(,)?) => {{
        use $publisher as published_forms;
        $(
            $kept.holds::<Vec<$source::$name>, Vec<published_forms::$name>>(
                concat!(stringify!($name), ", every case"),
            );
        )+
    }};
}

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    matching_forms! { kept, forms, pack_compute_scheduler::forms;
        AttemptKey, BillUnit, Capacity, ComputeSpec, DenialAt, DeviceSlot, MeterLink, OwnerAttests,
        PayerBinding, Revision, SpecExt, VolumeMount, WorkRequest,
    }
    every_case! { kept, forms, pack_compute_scheduler::forms;
        Arch, AttemptPhase, BillUnitClass, CashRisk, CodeTrust, DomainStatus, FillerTrust,
        FundingTier, IsolationTier, MeterSource, MountMode, NetworkEgress, Os, Preemptible,
        SettleBasis, Switch, TerminationMode, WorkloadKind,
    }
    matching_forms! { kept, rent, pack_compute_scheduler::forms::rent;
        Ack, BoxObs, Caps, ComputeOffer, Down, ExecAsk, ExecRead, ExecSeen, ExecTold, FundReading,
        LookUp, LookupReply, MeterAsk, MeterPage, OfferFacts, PostingObs, QuotaReading, QuoteAsk,
        QuoteReply, RequestCtx, ResourceRef, SnapshotAsk, Up, UpTold, VolumeObs, WarmClaim,
    }
    every_case! { kept, rent, pack_compute_scheduler::forms::rent;
        BoxPhase, DownAction, ExecState, RentState, ResourceKind, UpOutcome,
    }
    matching_forms! { kept, seen, pack_compute_scheduler::forms::seen;
        AccountBindArgs, AccountLine, AskExplained, Blocked, BucketEnrollArgs, BucketLine,
        Candidate, CashExplainArgs, CashOption, CashRequest, ComputeAsk, CreditsAsk, CreditsSeen,
        DrawRulePutArgs, ExecReadArgs, LeaseDoneArgs, LeaseExecArgs, LeaseRefArgs, LeaseReleaseArgs,
        LeaseSeen, LeasesAsk, LeasesSeen, OrderCancelArgs, OrderStatusArgs, OrderStatusSeen,
        OrderSubmitArgs, PassSeen, Pick, Plan, PolicyPutArgs, PolicyRevokeArgs, ProviderDrainArgs,
        ProviderLine, ProvidersSeen, RankKey, RentCashArgs, RentCreditArgs, SetupAsk, SetupDraft,
        SetupStep, UnknownLetGoArgs, VolumeDestroyArgs, VolumeLine, VolumesAsk, VolumesSeen, Why,
        Written,
    }
    every_case! { kept, seen, pack_compute_scheduler::forms::seen;
        FundingView, Take, WhyKind,
    }
    kept.all_were_read();
}

/// Every type of this crate that is written has its line: one that is added without a line fails here.
#[test]
fn every_form_has_a_line() {
    let marks: Vec<&str> = include_str!("../kept_bytes.tsv")
        .lines()
        .filter_map(|line| line.split('\t').next())
        .collect();
    let sources = [
        include_str!("../src/lib.rs"),
        include_str!("../src/rent.rs"),
        include_str!("../src/seen.rs"),
    ];
    let mut found = 0;
    for item in sources
        .iter()
        .flat_map(|source| source.split("#[derive(").skip(1))
    {
        let (derived, item) = item.split_once(")]").expect("a derive that ends");
        if !derived.contains("Serialize") {
            continue;
        }
        let mut words = item
            .split_whitespace()
            .skip_while(|word| *word != "pub")
            .skip(1);
        let (sort, name) = (
            words.next().expect("its sort"),
            words.next().expect("its name"),
        );
        let mark = if sort == "enum" {
            format!("{name}, every case")
        } else {
            name.to_owned()
        };
        assert!(marks.contains(&mark.as_str()), "no line {mark}");
        found += 1;
    }
    assert_eq!(found, marks.len());
}

/// A form is its own bytes and nothing after them, in its own version, each number in its one spelling.
#[test]
fn a_form_is_read_whole_or_not_at_all() {
    let ack = rent::Ack {
        v: forms::V1,
        recorded: true,
    };
    let bytes = forms::encode(&ack);
    assert_eq!(forms::read_whole::<rent::Ack>(&bytes), Some(ack));
    let longer = [bytes.as_slice(), &[0]].concat();
    assert_eq!(forms::read_whole::<rent::Ack>(&longer), None);
    assert_eq!(forms::read_whole::<rent::Ack>(&bytes[..1]), None);
    // The version written in two bytes where one will do.
    assert_eq!(forms::read_whole::<rent::Ack>(&[0x81, 0x00, 1]), None);
    let later = forms::encode(&rent::Ack {
        v: 2,
        recorded: true,
    });
    assert_eq!(forms::read_whole::<rent::Ack>(&later), None);
}

/// Each id is made from the one before it, and a change of one field of the offer is another offer.
#[test]
fn the_ids_of_an_attempt_follow_from_its_offer() {
    use forms::kit::idem;
    let text = include_str!("../kept_bytes.tsv")
        .lines()
        .find_map(|line| line.strip_prefix("ComputeOffer\t"))
        .and_then(|line| line.split('\t').nth(1))
        .expect("the kept offer");
    let offer: rent::ComputeOffer = serde_json::from_str(text).expect("an offer");
    let digest = idem::offer_digest(&offer);
    let mut cheaper = offer.clone();
    cheaper.maximum -= 1;
    assert_ne!(digest, idem::offer_digest(&cheaper));
    let place = core_pack_api::rows::scope::Place::whole_world(offer.account);
    let key = forms::AttemptKey {
        place,
        order: offer.project,
        attempt: 1,
    };
    let effect = idem::effect_id(&key, 0, &digest);
    assert_ne!(effect, idem::effect_id(&key, 1, &digest));
    assert_ne!(
        effect,
        idem::effect_id(&forms::AttemptKey { attempt: 2, ..key }, 0, &digest)
    );
    let create = idem::create_key(&effect);
    assert!(![digest, effect].contains(&create));
    let call =
        |input: &[u8]| idem::call_id(&forms::names::verb::LEASE_RENT_CREDIT_USD, &effect, input);
    assert_eq!(call(b"one"), call(b"one"));
    assert_ne!(call(b"one"), call(b"other"));
}
