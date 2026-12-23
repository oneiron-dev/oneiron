//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-channel-identity` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_channel_identity as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::AddressSeen, pack_channel_identity::forms::AddressSeen>("AddressSeen");
    kept.holds::<Vec<forms::AddressShape>, Vec<pack_channel_identity::address_life::AddressShape>>(
        "AddressShape, every case",
    );
    kept.holds::<forms::Described, pack_channel_identity::forms::Described>("Described");
    kept.holds::<Vec<forms::Face>, Vec<pack_channel_identity::selection::Face>>("Face, every case");
    kept.holds::<forms::MakeTold, pack_channel_identity::forms::MakeTold>("MakeTold");
    kept.holds::<forms::PassportSeen, pack_channel_identity::forms::PassportSeen>("PassportSeen");
    kept.holds::<forms::ProveRequest, pack_channel_identity::forms::ProveRequest>("ProveRequest");
    kept.holds::<Vec<forms::Proved>, Vec<pack_channel_identity::forms::Proved>>(
        "Proved, every case",
    );
    kept.holds::<forms::ProvisionRequest, pack_channel_identity::forms::ProvisionRequest>(
        "ProvisionRequest",
    );
    kept.holds::<Vec<forms::Provisioned>, Vec<pack_channel_identity::forms::Provisioned>>(
        "Provisioned, every case",
    );
    kept.holds::<Vec<forms::ReadAnswer>, Vec<pack_channel_identity::forms::ReadAnswer>>(
        "ReadAnswer, every case",
    );
    kept.holds::<Vec<forms::ReadArgs>, Vec<pack_channel_identity::forms::ReadArgs>>(
        "ReadArgs, every case",
    );
    kept.holds::<Vec<forms::Relationship>, Vec<pack_channel_identity::selection::Relationship>>(
        "Relationship, every case",
    );
    kept.holds::<forms::ReleaseRequest, pack_channel_identity::forms::ReleaseRequest>(
        "ReleaseRequest",
    );
    kept.holds::<Vec<forms::Released>, Vec<pack_channel_identity::forms::Released>>(
        "Released, every case",
    );
    kept.holds::<forms::SelectArgs, pack_channel_identity::forms::SelectArgs>("SelectArgs");
    kept.holds::<forms::Selected, pack_channel_identity::forms::Selected>("Selected");
    kept.holds::<forms::SignalIn, pack_channel_identity::forms::SignalIn>("SignalIn");
    kept.holds::<forms::SignalSeen, pack_channel_identity::forms::SignalSeen>("SignalSeen");
    kept.holds::<Vec<forms::SignalSort>, Vec<pack_channel_identity::forms::SignalSort>>(
        "SignalSort, every case",
    );
    kept.holds::<forms::SignalsRequest, pack_channel_identity::forms::SignalsRequest>(
        "SignalsRequest",
    );
    kept.holds::<forms::SignalsSeen, pack_channel_identity::forms::SignalsSeen>("SignalsSeen");
    kept.holds::<Vec<forms::Standing>, Vec<pack_channel_identity::standing::Standing>>(
        "Standing, every case",
    );
    kept.holds::<Vec<forms::StateSeen>, Vec<pack_channel_identity::forms::StateSeen>>(
        "StateSeen, every case",
    );
    kept.all_were_read();
}
