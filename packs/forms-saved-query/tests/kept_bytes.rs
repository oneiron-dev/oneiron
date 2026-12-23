//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-saved-query` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_saved_query as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::Cause>, Vec<pack_saved_query::forms::Cause>>("Cause, every case");
    kept.holds::<forms::Change, pack_saved_query::forms::Change>("Change");
    kept.holds::<forms::ChangesArgs, pack_saved_query::forms::ChangesArgs>("ChangesArgs");
    kept.holds::<Vec<forms::Transition>, Vec<pack_saved_query::forms::Transition>>(
        "Transition, every case",
    );
    kept.all_were_read();
}
