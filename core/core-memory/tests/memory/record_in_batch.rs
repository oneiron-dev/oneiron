//! A Record of a pack's kind written FROM a row the same batch puts (need CAL-N4: a calendar keeps an event's text as
//! a Record, put in one batch with the event): the record lands with a lineage that reads the event as the batch
//! writes it, so the readers of the event read it and an erase of the event finds it by that lineage.

use core_base::register::Name;

fn own(kind: &Name) -> bool {
    kind.is_under(&Name::new("test"))
}
