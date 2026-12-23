//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-channels` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_channels as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::AfterSend>, Vec<pack_channels::forms::AfterSend>>(
        "AfterSend, every case",
    );
    kept.holds::<forms::DecodeRequest, pack_channels::forms::DecodeRequest>("DecodeRequest");
    kept.holds::<forms::Decoded, pack_channels::forms::Decoded>("Decoded");
    kept.holds::<forms::Delivery, pack_channels::forms::Delivery>("Delivery");
    kept.holds::<Vec<forms::DeliveryState>, Vec<pack_channels::forms::DeliveryState>>(
        "DeliveryState, every case",
    );
    kept.holds::<forms::Described, pack_channels::forms::Described>("Described");
    kept.holds::<forms::EncodeRequest, pack_channels::forms::EncodeRequest>("EncodeRequest");
    kept.holds::<Vec<forms::Encoded>, Vec<pack_channels::forms::Encoded>>("Encoded, every case");
    kept.holds::<forms::EventIn, pack_channels::forms::EventIn>("EventIn");
    kept.holds::<Vec<forms::EventSort>, Vec<pack_channels::forms::EventSort>>(
        "EventSort, every case",
    );
    kept.holds::<Vec<forms::LookedUp>, Vec<pack_channels::forms::LookedUp>>("LookedUp, every case");
    kept.holds::<forms::LookupRequest, pack_channels::forms::LookupRequest>("LookupRequest");
    kept.holds::<forms::PullRequest, pack_channels::forms::PullRequest>("PullRequest");
    kept.holds::<forms::Pulled, pack_channels::forms::Pulled>("Pulled");
    kept.holds::<Vec<forms::Repeat>, Vec<pack_channels::forms::Repeat>>("Repeat, every case");
    kept.holds::<forms::Route, pack_channels::forms::Route>("Route");
    kept.holds::<forms::WordCarried, pack_channels::forms::WordCarried>("WordCarried");
    kept.all_were_read();
}
