//! A login the Owner keeps for a pack's account: what a test of a request that leaves under one needs first.

use crate::Vault;
use core_gate::core_body::part_b::secret::{self as secret_verbs, PutArgs, PutDone};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_secret::broker::{Binding, Destination, Placement};

impl Vault {
    /// The Owner keeps `value` with the core's own verb as the bearer login of `account`: it leaves to `host` alone,
    /// and only for the verbs and jobs of `purposes`. Its id, which a pack's own verb takes as the account's login.
    pub fn keep_login(&mut self, account: Id, host: &str, purposes: &[Name], value: &[u8]) -> Id {
        let binding = |purpose: &Name| Binding {
            account,
            destination: Destination {
                host: host.into(),
                subdomains: false,
            },
            purpose: purpose.clone(),
        };
        let put = PutArgs {
            bindings: purposes.iter().map(binding).collect(),
            placement: Placement::BearerHeader,
            paid: false,
            value: value.to_vec(),
        };
        let kept: PutDone = self.owner(secret_verbs::PUT, &put, core_vault::log::log_place());
        kept.secret.0
    }
}
