//! Keep these Gate integrations in one test binary to share the link step.

mod every_read_verb;
mod owner_standing;
mod receipt;
mod removal;

use core_pack_api::rows::scope::{Axis, Place};
use core_secret::Keystore;
use proofs_gate::scene::{Base, ReaderOf, Scene};
use proofs_gate::{Vault, id};

fn one_place() -> (Vault, Keystore, Base, Place) {
    let world = Place::whole_world(id("the home world"));
    let garden = Place { relationship: Axis::One(id("the garden's thread")), ..world };
    let thread = Place { relationship: Axis::One(id("another person's own thread")), ..world };
    let (vault, devices, base) = Scene::base(ReaderOf::OnePlace, garden, thread);
    (vault, devices, base, garden)
}
