//! The constructors of a row and a draft: the one place each is made, so that a part added later
//! is added once. They move no byte.

use super::*;

const P: Purpose = Purpose::new("test.rows.constructors");
const T: Name = Name::new("test.thing");
const K: Name = Name::new("test.kind");

/// A row and a draft made by their constructors are the values their parts name, with the same
/// stored bytes and the same version; a draft stamped is the row a batch's put writes.
#[test]
fn the_constructors_of_a_row_and_a_draft_give_the_same_values_and_bytes_as_their_parts() {
    let x = Id::of(P, &[b"x"]);
    let place = Place::whole_world(x);
    let stamp = Stamp { who: x, when: Moment(7), basis: x, machine: x };
    let key = RowKey::new(T, &b"k"[..]);
    let body = postcard::to_allocvec(&"a body".to_string()).unwrap();

    let row = Row::new(K, place, stamp, body.clone());
    assert_eq!((&row.kind, row.place, row.stamp, &row.body), (&K, place, stamp, &body));
    assert_eq!(Row::from_stored(&row.to_stored()).unwrap(), row);
    assert_eq!(Row::version_of_stored(&row.to_stored()), Row::version_of_stored(&Row::new(K, place, stamp, body.clone()).to_stored()));

    let draft = Draft::new(key.clone(), K, place, body);
    assert_eq!(draft, Draft::of(key.clone(), K, place, &"a body".to_string()));
    assert_eq!(draft.clone().stamped(&stamp), (key.clone(), row.clone()));
    let change = Change::from_batch(Batch::new().put(draft), &stamp);
    assert_eq!(change.ops, vec![Op::Put { key, row }]);
}
