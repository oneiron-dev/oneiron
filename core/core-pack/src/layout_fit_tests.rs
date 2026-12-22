//! Need G48, the install's side: ONE layout per kind, and only on an entity whose document is text.

use core_base::register::Name;
use core_pack_api::{Declaration, Version};
use core_rows::store::{KindDecl};

fn with(kind: KindDecl) -> Declaration {
    let mut d = Declaration::new(Name::new("office"), Version::new(1, 0, 0));
    d.kinds = vec![kind];
    d
}
