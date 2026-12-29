#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 c0ae4ea968ae8916db4270a1890878cb3a21bd08a79c565c317eb74a0f6361d0",
    );
}
