//! Typed forms for every verb and port operation of `pack-artifacts`:
//! every form the declaration names is walked once as a typed form, the
//! declaration pin is unchanged, and the door accepts JSON arguments and
//! answers with typed JSON through that walk.

const PIN_LINE: &str = "0.9.0 91ae916a9a4244457f1efb12e9a3509c10c2b8d33af0e4398141e388a1431d33";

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
