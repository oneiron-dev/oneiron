//! Closed generated-lens wire vocabulary: the atom kit and the generated-ui protocol, as JSON.
//!
//! No type of the wire derives a JSON schema: no verb of this pack answers one, so nothing would read it.
//!
//! - `bounds` — the three bounds as one value, and the one check of them.
//! - `wire_ids` — bounded newtype tokens and the shared collection budgets.
//! - `wire_limits` — generic bounded-collection serde plumbing.
//! - `atom` — the `LensAtom` vocabulary and `LensNode` tree.
//! - `self_ui` — the `self.ui` interactive control family.
//! - `generated_ui` — the Generated-UI card/segment/`$state` protocol.
//! - `validate` — cross-cutting validators and the surface compiler.

pub mod atom;
pub mod bounds;
pub mod generated_ui;
pub mod self_ui;
pub mod validate;
pub mod wire_ids;
pub mod wire_limits;
