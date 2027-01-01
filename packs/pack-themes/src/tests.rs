use core_pack_api::CompiledBody;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 768c5814776b77c01cb36c4366f521805ed8b9166e0d92060922d7e9a3e37a5d",
    );
}

#[test]
fn compiled_body_matches_the_validated_declaration() {
    let decl = crate::declaration();
    core_pack::validate(&decl).unwrap();
    assert_eq!(crate::body().pin(), decl.pin());
}
