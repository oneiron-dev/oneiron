//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-task-types` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_task_types as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::Axis>, Vec<pack_task_types::forms::Axis>>("Axis, every case");
    kept.holds::<forms::Placed, pack_task_types::forms::Placed>("Placed");
    kept.holds::<Vec<forms::PlacedBy>, Vec<pack_task_types::forms::PlacedBy>>(
        "PlacedBy, every case",
    );
    kept.holds::<forms::PlacedRef, pack_task_types::forms::PlacedRef>("PlacedRef");
    kept.holds::<forms::TypeOf, pack_task_types::forms::TypeOf>("TypeOf");
    kept.holds::<forms::TypeRef, pack_task_types::forms::TypeRef>("TypeRef");
    kept.holds::<forms::Version, pack_task_types::forms::Version>("Version");
    kept.all_were_read();
}
