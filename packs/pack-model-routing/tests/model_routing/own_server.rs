//! The free route to a model server of the owner's own (old `llm/run_admission/host.rs`: a keyless offer, its route
//! and origin bound by the host, no payer): a provider's row that names the server's host and NO login, a free offer
//! of it, and the Setting `model.roles` that binds the role to that offer. `model.generate` reaches the server
//! through one wire (`openai.chat`), costs nothing, and no row holds a key.

use core_pack_api::base::register::Name;
use pack_model_routing::forms::{CacheWindows, CallKind, Locality, Provider};

/// The filler that speaks the one wire to the server.
const WIRE: &str = "own-wire";
/// Where the owner's own server answers: a bare host and a port.
const OWN_HOST: &str = "127.0.0.1:8080";
const OWN_PROVIDER: &str = "own-server";

fn own_server() -> Provider {
    Provider {
        name: OWN_PROVIDER.to_string(),
        filler: Name::new(WIRE),
        locality: Locality::OwnServer,
        host: Some(OWN_HOST.to_string()),
        base_path: "/v1".to_string(),
        login: None,
        codecs: [(CallKind::Generate, "openai.chat".to_string())].into(),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    }
}
