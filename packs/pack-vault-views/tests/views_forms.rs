//! Typed forms at the door: every form the declaration names is
//! walked once, and a read verb called with JSON at the door
//! answers as its output form.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;

const TEST: Purpose = Purpose::new("views.forms_test");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

#[test]
fn the_declaration_pin_is_unchanged() {
    let pin = pack_vault_views::declaration().pin();
    let hex = core_pack_api::base::hex::encode(&pin.hash.0);
    let line = format!("{} {hex}", pin.version);
    const PIN_LINE: &str = "0.2.0 bee66abf8ce4505edb9b12c34f825f71b22f4c4ccd36037ea9046d6ea4a053d0";
    assert_eq!(line, PIN_LINE);
    assert_eq!(pin.name, pack_vault_views::PACK);
}
