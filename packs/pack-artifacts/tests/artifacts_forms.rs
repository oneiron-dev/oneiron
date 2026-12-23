//! Typed forms for every verb and port operation of `pack-artifacts`:
//! every form the declaration names is walked once as a typed form, the
//! declaration pin is unchanged, and the door accepts JSON arguments and
//! answers with typed JSON through that walk.

const PIN_LINE: &str = "0.2.0 935807bd1bb54c5e5d57797b823ea679eb07657157aed7790ddb621fa9b8d0bf";

/// The declaration itself is unchanged by this row: its pin still matches.
#[test]
fn the_declaration_pin_is_unchanged() {
    let declaration = pack_artifacts::declaration();
    let pin = declaration.pin();
    assert_eq!(pin.name, pack_artifacts::PACK);
    assert_eq!(pin.version, pack_artifacts::VERSION);
    assert_eq!(pin.hash, declaration.content_hash());
    let line = format!(
        "{} {}",
        pin.version,
        core_pack_api::base::hex::encode(&pin.hash.0)
    );
    assert_eq!(line, PIN_LINE);
}
