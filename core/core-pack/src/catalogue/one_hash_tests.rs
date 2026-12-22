//! CF-13 at every door that brings a hash under a name and version (install, replace, upgrade, accept of an upgrade),
//! and the order of the test runs a row owes (card T13, PK-2): the hash in force first.
use crate::declaration::{Declaration};
use core_base::register::Name;

fn changed(d: &Declaration) -> Declaration {
    let mut d = d.clone();
    d.words.receipt_words.push(Name::new("mail.changed"));
    d
}
