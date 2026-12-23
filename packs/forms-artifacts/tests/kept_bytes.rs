//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-artifacts` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_artifacts as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::Admission, pack_artifacts::forms::Admission>("Admission");
    kept.holds::<forms::ArtifactAsked, pack_artifacts::forms::ArtifactAsked>("ArtifactAsked");
    kept.holds::<Vec<forms::Carried>, Vec<pack_artifacts::forms::Carried>>("Carried, every case");
    kept.holds::<forms::CarryAsked, pack_artifacts::forms::CarryAsked>("CarryAsked");
    kept.holds::<forms::EntryRead, pack_artifacts::forms::EntryRead>("EntryRead");
    kept.holds::<forms::FileMade, pack_artifacts::forms::FileMade>("FileMade");
    kept.holds::<Vec<forms::Pinned>, Vec<pack_artifacts::forms::Pinned>>("Pinned, every case");
    kept.holds::<Vec<forms::Pointer>, Vec<pack_artifacts::forms::Pointer>>("Pointer, every case");
    kept.holds::<forms::PointerNamed, pack_artifacts::forms::PointerNamed>("PointerNamed");
    kept.holds::<forms::TextSpan, pack_artifacts::forms::TextSpan>("TextSpan");
    kept.holds::<Vec<forms::TreeAt>, Vec<pack_artifacts::forms::TreeAt>>("TreeAt, every case");
    kept.holds::<forms::TreeEntry, pack_artifacts::forms::TreeEntry>("TreeEntry");
    kept.holds::<forms::TreeReadAsked, pack_artifacts::forms::TreeReadAsked>("TreeReadAsked");
    kept.holds::<forms::Unit, pack_artifacts::forms::Unit>("Unit");
    kept.holds::<forms::VersionAsked, pack_artifacts::forms::VersionAsked>("VersionAsked");
    kept.holds::<forms::VersionSeen, pack_artifacts::forms::VersionSeen>("VersionSeen");
    kept.all_were_read();
}
