//! The door of a started project (needs SETUP-PROJECT, OFFER-N2): the Owner starts a real project in a rooted vault,
//! a member let in at its place acts there, and a place that names a project nobody started is still refused.

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place};
use proofs_test_client::forms::PutArgs;
use proofs_host::{Build, Vault, refused};
