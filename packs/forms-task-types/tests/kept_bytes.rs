//! Check the local type against both columns of each kept fixture. The first type checks
//! JSON ↔ Postcard; the second reads and re-encodes the Postcard bytes exactly.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_task_types::*;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds_postcard_of_publisher::<Vec<Axis>, Vec<Axis>>("Axis, every case");
    kept.holds_postcard_of_publisher::<Placed, Placed>("Placed");
    kept.holds_postcard_of_publisher::<Vec<PlacedBy>, Vec<PlacedBy>>("PlacedBy, every case");
    kept.holds_postcard_of_publisher::<PlacedRef, PlacedRef>("PlacedRef");
    kept.holds_postcard_of_publisher::<TypeOf, TypeOf>("TypeOf");
    kept.holds_postcard_of_publisher::<TypeRef, TypeRef>("TypeRef");
    kept.holds_postcard_of_publisher::<Version, Version>("Version");
    kept.all_were_read();
}
