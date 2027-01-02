//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-hubs` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_hubs as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::HubPin>, Vec<pack_hubs::forms::HubPin>>("HubPin, every case");
    kept.holds::<forms::Nothing, pack_hubs::forms::Nothing>("Nothing");
    kept.holds::<forms::OriginRow, pack_hubs::forms::OriginRow>("OriginRow");
    kept.holds::<forms::PackageArgs, pack_hubs::forms::PackageArgs>("PackageArgs");
    kept.holds::<Vec<forms::HubKind>, Vec<pack_hubs::forms::HubKind>>("HubKind, every case");
    kept.holds::<Vec<forms::HubSyncPolicy>, Vec<pack_hubs::forms::HubSyncPolicy>>(
        "HubSyncPolicy, every case",
    );
    kept.holds::<forms::PackRef, pack_hubs::forms::PackRef>("PackRef");
    kept.holds::<forms::BundleManifest, pack_hubs::forms::BundleManifest>("BundleManifest");
    kept.holds::<Vec<forms::PackOwnerKind>, Vec<pack_hubs::forms::PackOwnerKind>>(
        "PackOwnerKind, every case",
    );
    kept.holds::<forms::PackOwnerEdge, pack_hubs::forms::PackOwnerEdge>("PackOwnerEdge");
    kept.holds::<Vec<forms::RepoSourceClass>, Vec<pack_hubs::forms::RepoSourceClass>>(
        "RepoSourceClass, every case",
    );
    kept.holds::<forms::RepoRecord, pack_hubs::forms::RepoRecord>("RepoRecord");
    kept.all_were_read();
}
