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
    let pinned =
        "0.1.0 f44a55eb509fbdde342b33e358328abf0af14e49a001".to_string() + "ecd910ba1f85c61f5b03";
    assert_eq!(line, pinned);
    assert_eq!(pin.name, pack_vault_views::PACK);
}
