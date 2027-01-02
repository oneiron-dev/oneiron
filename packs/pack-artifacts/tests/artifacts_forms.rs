//! Typed forms for every verb and port operation of `pack-artifacts`:
//! every form the declaration names is walked once as a typed form, the
//! declaration pin is unchanged, and the door accepts JSON arguments and
//! answers with typed JSON through that walk.

const PIN_LINE: &str = "0.11.0 78f0a1ed96dd6dbb47313d28408eaca2557969b393102a51eb1764dc03465216";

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
