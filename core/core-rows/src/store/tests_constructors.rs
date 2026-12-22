//! The constructors of a row and a draft: the one place each is made, so that a part added later
//! is added once. They move no byte.

use super::*;

const P: Purpose = Purpose::new("test.rows.constructors");
const T: Name = Name::new("test.thing");
const K: Name = Name::new("test.kind");
