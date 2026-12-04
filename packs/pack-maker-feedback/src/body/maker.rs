//! Where a maker is reached: `feedback.maker.bind`, `feedback.maker.unbind`, and the read a send makes.
//!
//! The binding is an entity of Memory's (no document): the address is a row an erase reaches. It holds the HANDLE
//! of the maker's token, never a value; the broker places the value at the bound host and nowhere else.

use super::{FeedbackBody, done, id_of_text, id_text, write_context};
use crate::forms::{MakerBind, MakerMoved, MakerRef};
use crate::declaration::CODE_HOST;
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, Filter, NewEntity, Source, TABLE_ENTITY, WriterClass};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{Batch, RowKey, View};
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

/// The bindings that stand for a maker in the act's view. A bind puts a new entity each time (a key a delete
/// or an erase closed is never written again), so a maker's binding is found by the maker's id in its fields.
fn standing(view: &dyn View, core: &dyn CoreCalls, maker: Id) -> Vec<(RowKey, Moment, EntityBody)> {
    let named = id_text(maker);
    let seen = core.memory().read_rows(view, &TABLE_ENTITY, &Filter { kinds: vec![kinds::MAKER], ..Filter::default() }, 0);
    seen.into_iter().filter_map(|seen| Some((seen.key, seen.row.stamp.when, seen.row.read::<EntityBody>()?))).filter(|(_, _, entity)| entity.fields.get("maker") == Some(&named)).collect()
}

/// The binding the act's view gives for a maker; none: not bound, bound where this act does not reach, or bound
/// at an address `address_taken` refuses. Where
/// two stand (two machines bound the same maker apart), the later write is read, and of two at one moment the
/// greater key: the same rows give the same address.
pub(super) fn binding_of(view: &dyn View, core: &dyn CoreCalls, maker: Id) -> Option<Binding> {
    let (_, _, entity) = standing(view, core, maker).into_iter().max_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)))?;
    let login = match entity.fields.get("login") {
        Some(text) => Some(id_of_text(text)?),
        None => None,
    };
    let binding = Binding { host: entity.fields.get("host")?.clone(), path: entity.fields.get("path")?.clone(), login, encrypted: entity.fields.get("encrypted").map(String::as_str) == Some("true") };
    // A binding that stands from before the rule of `address_taken` (or was written by another hand) is no
    // address: nothing is sent to it.
    address_taken(&binding.host, &binding.path).then_some(binding)
}

/// The deletes of every binding that stands for a maker, as one batch.
fn unbound(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, maker: Id) -> Result<(usize, Batch), Refusal> {
    let writer = write_context(cx, core, WriterClass::Human);
    let keys: Vec<RowKey> = standing(view, core, maker).into_iter().map(|(key, _, _)| key).collect();
    let mut batch = Batch::new();
    for key in &keys {
        batch = batch.and(core.memory().delete_own_kind(view, &writer, key)?);
    }
    Ok((keys.len(), batch))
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

/// Whether a host is the code host's, however it is spelled: the broker and the request table compare hosts
/// without case, and a port does not make another host of it.
fn names_code_host(host: &str) -> bool {
    host.rsplit_once(':').map_or(host, |(name, _)| name).eq_ignore_ascii_case(CODE_HOST)
}

/// Whether a maker may be bound at this host and path, and a send may leave to them. The request table's row
/// at the destination of a maker's kept login covers ANY POST to the bound host, so the code host is held to
/// its one shape here: the code host is named exactly, with no port, and its path is
/// `/repos/{owner}/{repo}/issues`, one segment each. The maker's login then reaches the filing of an issue and
/// no other path of the code host (not `/user/repos`, not a comment). A maker's own host takes any plain path.
fn address_taken(host: &str, path: &str) -> bool {
    let issues = || matches!(path.split('/').collect::<Vec<_>>().as_slice(), ["", "repos", _, _, "issues"]);
    bare_host(host) && plain_path(path) && (!names_code_host(host) || (host == CODE_HOST && issues()))
}

/// `feedback.maker.bind`: the address and the token's handle for one maker. A bind over a binding that stands
/// replaces it: the earlier entity is deleted in the same batch. An address that is not taken is refused before
/// anything is read or written.
pub(super) fn bind(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: MakerBind) -> Result<Answer, Refusal> {
    if !address_taken(&args.host, &args.path) {
        return Err(Refusal::new(words::BAD_ADDRESS, "a maker's address is a bare host with an optional port, and a plain path that starts with a slash; at the code host it is api.github.com with no port and the path /repos/{owner}/{repo}/issues, and no other path there"));
    }
    let mut fields = BTreeMap::from([("maker".to_string(), id_text(args.maker)), ("host".to_string(), args.host), ("path".to_string(), args.path), ("encrypted".to_string(), args.encrypted.to_string())]);
    if let Some(login) = args.login {
        fields.insert("login".to_string(), id_text(login));
    }
    let writer = write_context(cx, core, WriterClass::Human);
    let source = if writer.writer.class == WriterClass::Human { Source::UserStated } else { Source::Generated };
    let (_, earlier) = unbound(cx, view, core, args.maker)?;
    // The origin names the maker and the act that bound it: a new key for each bind.
    let origin = Id::of(purposes::MAKER, &[&args.maker.to_stored(), &cx.act.to_stored()]).to_stored().to_vec();
    let new = NewEntity { origin, place: cx.place, label: "maker".to_string(), fields, level: level::PRIVATE, document: None, source, written_from: Vec::new() };
    let (_, put) = core.memory().put_entity(view, body.kind(&kinds::MAKER), &writer, new)?;
    done(&MakerMoved { maker: args.maker, bound: true }, earlier.and(put))
}

/// `feedback.maker.unbind`: the binding is deleted; a send to that maker is refused until it is bound again.
pub(super) fn unbind(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: MakerRef) -> Result<Answer, Refusal> {
    let (stood, batch) = unbound(cx, view, core, args.maker)?;
    if stood == 0 {
        return Err(Refusal::new(words::MAKER_NOT_BOUND, "no address stands for that maker here"));
    }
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

    /// The maker's login reaches the filing of an issue and no other path of the code host, however the host is
    /// spelled (the broker compares hosts without case); a maker's own host takes any plain path.
    #[test]
    fn at_the_code_host_only_the_path_of_a_repositorys_issues_is_an_address() {
        for (host, path) in [("api.github.com", "/repos/acme/skills/issues"), ("api.github.com", "/repos/a/b/issues"), ("maker.example", "/user/repos"), ("github.com.maker.example", "/user/repos"), ("maker.example:443", "/v1/feedback")] {
            assert!(address_taken(host, path), "{host}{path}");
        }
        for (host, path) in [("api.github.com", "/user/repos"), ("api.github.com", "/repos/acme/issues"), ("api.github.com", "/repos/acme/skills/issues/1/comments"), ("api.github.com", "/repos/acme/skills/pulls"), ("api.github.com", "/Repos/acme/skills/issues"), ("API.GITHUB.COM", "/repos/acme/skills/issues"), ("Api.GitHub.com", "/user/repos"), ("api.github.com:443", "/repos/acme/skills/issues"), ("api.github.com:8080", "/user/repos"), ("maker.example", "/v1/../x"), ("maker.example/x", "/v1")] {
            assert!(!address_taken(host, path), "{host}{path}");
        }
    }

    proptest::proptest! {
        /// Whatever text is handed in: a host that is taken holds no character that could move the request to
        /// another host (a user, a path, a query, a scheme, a blank), and a path that is taken has no dot
        /// segment, no escape, no query and no fragment. The address of a taken pair reads back to that pair.
        #[test]
        fn a_taken_address_names_exactly_one_host_and_one_plain_path(host in "[a-zA-Z0-9.:@/?#%\\- ]{0,40}", path in "[a-zA-Z0-9._~/?#%\\- ]{0,60}") {
            if bare_host(&host) {
                proptest::prop_assert!(!host.contains(['@', '/', '?', '#', '%', ' ', '\\']));
                proptest::prop_assert!(host.len() <= HOST_MAX_BYTES && !host.starts_with('.') && !host.ends_with('.'));
            }
            if plain_path(&path) {
                proptest::prop_assert!(path.starts_with('/') && !path.contains(['?', '#', '%', ' ', '\\']) && !path.contains("//"));
                proptest::prop_assert!(path.split('/').all(|part| part != "." && part != ".."));
            }
            if bare_host(&host) && plain_path(&path) {
                let address = Binding { host: host.clone(), path: path.clone(), login: None, encrypted: true }.address();
                let rest = address.strip_prefix("https://").expect("the scheme");
                let (read_host, read_path) = rest.split_at(rest.find('/').expect("a path"));
                proptest::prop_assert_eq!((read_host, read_path), (host.as_str(), path.as_str()));
            }
        }
    }
}
