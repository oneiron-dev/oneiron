//! The packs of the providers of rented machines: how a box is rented, found again and deleted at ONE provider for
//! `gpu-jobs`' port `gpu.rent`, and what a class costs there.
//!
//! The one decision it hides: how a provider's compute interface makes, finds and ends a box under a key. The hold,
//! the box's life, the place and the money's guards are `gpu-jobs`' and the core's.
//!
//! CHOICE[first-provider]: ONE crate, one module tree per provider; the first provider is GCE (the recorded order,
//! "GCE first"). A host adds the GCE pack with [`declaration`] and [`body`]. The second is RunPod's
//! finite public check, [`runpod`]: a host adds it with `runpod::{declaration, body, forms}`.
//!
//! Where to look: [`rent_port`] holds the names of the port this crate fills (spelled again from gpu-jobs' published
//! names) and its forms (the crate `forms-gpu`'s); [`gce`] is the GCE pack: its names, its declaration, its pure wire,
//! its classes and its body.
//! [`runpod`] is the RunPod pack: its names, declaration, forms, pure wire and body.

pub mod gce;
pub mod rent_port;
pub mod runpod;

#[cfg(test)]
mod tests;

use core_pack_api::{Declaration, Version};

/// The version shared by all three providers.
pub const VERSION: Version = Version::new(0, 4, 0);

/// All provider declarations in pin order.
pub fn declarations() -> Vec<Declaration> {
    vec![
        gce::declaration(),
        runpod::declaration(),
        rent_port::nebius::declaration(),
    ]
}

/// The declaration of the GCE pack.
pub fn declaration() -> Declaration {
    gce::declaration::declaration()
}

/// The compiled body of the GCE pack.
pub fn body() -> gce::body::GceBody {
    gce::body::GceBody::new()
}
