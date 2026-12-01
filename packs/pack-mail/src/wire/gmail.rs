// PORTED FROM crates/oneiron/src/mail_pack/gmail.rs @ fc850abbb26
//! The Gmail wire: the requests the pack makes of Gmail's REST interface and the reading of its answers. Pure.
//! The shapes are the old wire's (`crates/oneiron/src/mail_pack/gmail.rs` for the profile, the listing, the
//! message and the history; `crates/oneiron/src/channel_identity_provider/gmail/http.rs` for the send and the
//! search of a sent message by its Message-ID).

use core_pack_api::RequestFrame;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

/// The host every request of this wire goes to.
pub const HOST: &str = "gmail.googleapis.com";

const USER: &str = "/gmail/v1/users/me";

/// The table of request classes of this wire: one unambiguous row per request it shapes.
pub fn requests() -> RequestTable {
    let shape = |method: &str, path: &str, class: RequestClass| RequestShape { host: HOST.into(), method: method.into(), path: format!("{USER}{path}"), class };
    RequestTable {
        shapes: vec![
            shape("GET", "/profile", RequestClass::Read),
            shape("GET", "/messages", RequestClass::Read),
            shape("GET", "/messages/*", RequestClass::Read),
            shape("GET", "/history", RequestClass::Read),
            shape("POST", "/messages/send", RequestClass::Send),
        ],
    }
}

/// A request of this wire with no login placed yet: the body names the login when it calls the port.
fn request(method: &str, path: &str, query: &[(&str, String)], body: Vec<u8>) -> RequestFrame {
    let headers = if body.is_empty() { Vec::new() } else { vec![("content-type".to_string(), "application/json".to_string())] };
    RequestFrame { host: HOST.into(), method: method.into(), path: format!("{USER}{path}"), query: query.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(), headers, body, login: None }
}

/// The account's profile: its address and the anchor of its change feed (`historyId`).
pub fn profile() -> RequestFrame {
    request("GET", "/profile", &[], Vec::new())
}
