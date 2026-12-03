//! Where a maker is reached: `feedback.maker.bind`, `feedback.maker.unbind`, and the read a send makes.
//!
//! The binding is an entity of Memory's (no document): the address is a row an erase reaches. It holds the HANDLE
//! of the maker's token, never a value; the broker places the value at the bound host and nowhere else.

use super::{FeedbackBody, done, id_of_text, id_text, write_context};
use crate::forms::{MakerBind, MakerMoved, MakerRef};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, EntityId, NewEntity, Source, TABLE_ENTITY, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// The longest host and path a binding takes: ceilings of the code (a name of the DNS; a path of the wire).
pub(super) const HOST_MAX_BYTES: usize = 253;
pub(super) const PATH_MAX_BYTES: usize = 1024;

/// A maker's bound address, as a send reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Binding {
    pub host: String,
    pub path: String,
    pub login: Option<Id>,
    pub encrypted: bool,
}

impl Binding {
    /// The address as the frame of a send names it: the one recipient.
    pub fn address(&self) -> String {
        format!("{}://{}{}", if self.encrypted { "https" } else { "http" }, self.host, self.path)
    }
}

/// The key of a maker's binding: Memory's id of the entity whose origin is the maker's id.
pub(super) fn maker_key(maker: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, EntityId::of(&[kinds::MAKER.as_str().as_bytes(), &maker.to_stored()]).0)
}

/// The binding the act's view gives for a maker; none: not bound, or bound where this act does not reach.
pub(super) fn binding_of(view: &dyn View, core: &dyn CoreCalls, maker: Id) -> Option<Binding> {
    let entity: EntityBody = core.memory().read_row(view, &maker_key(maker)).filter(|row| row.kind == kinds::MAKER)?.read()?;
    let login = match entity.fields.get("login") {
        Some(text) => Some(id_of_text(text)?),
        None => None,
    };
    Some(Binding { host: entity.fields.get("host")?.clone(), path: entity.fields.get("path")?.clone(), login, encrypted: entity.fields.get("encrypted").map(String::as_str) == Some("true") })
}

/// A bare host with an optional port: letters, digits, dots and hyphens, then `:` and digits. No scheme, no
/// user, no path: the request leaves to exactly this host (the old client followed no redirect and carried the
/// maker's token only to the maker's bound address).
fn bare_host(host: &str) -> bool {
    let (name, port) = host.rsplit_once(':').map_or((host, None), |(name, port)| (name, Some(port)));
    let labels = !name.is_empty() && name.split('.').all(|label| !label.is_empty() && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    labels && host.len() <= HOST_MAX_BYTES && port.is_none_or(|port| !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()))
}

/// A plain path: it starts with `/`, has no empty and no dot segment, no query, no fragment and no escape.
fn plain_path(path: &str) -> bool {
    let segment = |part: &str| !part.is_empty() && part != "." && part != ".." && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b));
    path.len() <= PATH_MAX_BYTES && path.strip_prefix('/').is_some_and(|rest| rest.split('/').all(segment))
}

/// `feedback.maker.bind`: the address and the token's handle for one maker. A second bind replaces the first.
pub(super) fn bind(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: MakerBind) -> Result<Answer, Refusal> {
    if !bare_host(&args.host) || !plain_path(&args.path) {
        return Err(Refusal::new(words::BAD_ADDRESS, "a maker's address is a bare host with an optional port, and a plain path that starts with a slash"));
    }
    let mut fields = BTreeMap::from([("host".to_string(), args.host), ("path".to_string(), args.path), ("encrypted".to_string(), args.encrypted.to_string())]);
    if let Some(login) = args.login {
        fields.insert("login".to_string(), id_text(login));
    }
    let writer = write_context(cx, core, WriterClass::Human);
    let source = if writer.writer.class == WriterClass::Human { Source::UserStated } else { Source::Generated };
    let new = NewEntity { origin: args.maker.to_stored().to_vec(), place: cx.place, label: "maker".to_string(), fields, level: level::PRIVATE, document: None, source, written_from: Vec::new() };
    let (_, batch) = core.memory().put_entity(view, body.kind(&kinds::MAKER), &writer, new)?;
    done(&MakerMoved { maker: args.maker, bound: true }, batch)
}

/// `feedback.maker.unbind`: the binding is deleted; a send to that maker is refused until it is bound again.
pub(super) fn unbind(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: MakerRef) -> Result<Answer, Refusal> {
    if binding_of(view, core, args.maker).is_none() {
        return Err(Refusal::new(words::MAKER_NOT_BOUND, "no address stands for that maker here"));
    }
    let batch = core.memory().delete_own_kind(view, &write_context(cx, core, WriterClass::Human), &maker_key(args.maker))?;
    done(&MakerMoved { maker: args.maker, bound: false }, batch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bound_address_is_a_bare_host_and_a_plain_path() {
        for host in ["maker.example", "maker.example:8443", "127.0.0.1:9", "a-b.example"] {
            assert!(bare_host(host), "{host}");
        }
        for host in ["", "https://maker.example", "user@maker.example", "maker.example/in", "maker..example", "maker.example:", "maker.example:port", "maker.example:123456", "maker.example?x"] {
            assert!(!bare_host(host), "{host}");
        }
        for path in ["/v1/feedback", "/repos/acme/skills/issues", "/a.b/c_d~e"] {
            assert!(plain_path(path), "{path}");
        }
        for path in ["", "v1", "/", "/v1//feedback", "/v1/../feedback", "/v1/./x", "/v1?x=1", "/v1#x", "/v1/%2e%2e", "/v1/a b"] {
            assert!(!plain_path(path), "{path}");
        }
        let binding = Binding { host: "maker.example".into(), path: "/v1/feedback".into(), login: None, encrypted: true };
        assert_eq!(binding.address(), "https://maker.example/v1/feedback");
        assert_eq!(Binding { encrypted: false, ..binding }.address(), "http://maker.example/v1/feedback");
    }
}
