//! A yes that stands on two yeses ([`Allowed::merged_with`]): the promise that it never widens.

use crate::judge::{Allowed, Basis, Under};
use crate::{GrantId, Holder};
use core_base::fingerprint::{Id, Purpose};
use core_people::PersonId;
use std::collections::BTreeMap;

fn line(name: &str) -> Id {
    Id::of(Purpose::new("test.line"), &[name.as_bytes()])
}

fn under(holder: &str, grant: &str) -> Under {
    Under { holder: Holder::person(PersonId::of(&[holder.as_bytes()])), basis: Basis::Grant(GrantId::of(&[grant.as_bytes()])) }
}

#[test]
fn a_yes_merged_with_another_cites_every_grant_once_and_holds_the_lowest_maximum_per_line() {
    let (shared, lower_here, lower_there, only_here, only_there) = (under("bob", "shared"), line("a"), line("b"), line("c"), line("d"));
    let own = Allowed { under: vec![under("bob", "own"), shared.clone()], line_maxima: BTreeMap::from([(lower_here, 5), (lower_there, 9), (only_here, 7)]) };
    let way = Allowed { under: vec![shared.clone(), under("carol", "way")], line_maxima: BTreeMap::from([(lower_here, 8), (lower_there, 2), (only_there, 4)]) };
    let both = own.clone().merged_with(way.clone());
    assert_eq!(both.under, vec![under("bob", "own"), shared, under("carol", "way")], "each Grant once, this yes's first");
    assert_eq!(both.line_maxima, BTreeMap::from([(lower_here, 5), (lower_there, 2), (only_here, 7), (only_there, 4)]));
    // The maxima do not depend on which yes is merged into which, and no maximum rose.
    assert_eq!(way.clone().merged_with(own.clone()).line_maxima, both.line_maxima);
    for (line, most) in own.line_maxima.iter().chain(&way.line_maxima) {
        assert!(both.line_maxima[line] <= *most);
    }
}
