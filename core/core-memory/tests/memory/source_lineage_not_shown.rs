//! A row written from a row of the pack's own plain table that STANDS: the lineage of that source is read from the
//! whole view, and the lineage draft the body is answered with would carry every key it names. The body is handed
//! none that its act's view does not give: the move is refused, and of what is not shown it is answered a count.

use core_base::register::Name;
use core_rows::store::{KindDecl, ReaderRule, Shape};

fn triage_kind() -> KindDecl {
    KindDecl::new(Name::new("test.triage"), Name::new("test.triage"), Shape::Table).read_by(ReaderRule::ReadersOfSources)
}
fn own(kind: &Name) -> bool {
    kind.is_under(&Name::new("test"))
}
