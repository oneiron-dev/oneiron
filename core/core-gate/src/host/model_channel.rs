//! Gate-only model channel resolution and immutable host registry (CONTRACT §2).
//!
//! Host wiring pins the actual compiled body, installed pin, filled port call and transport
//! object to an expected [`ChannelKind`] and live host attestor. Resolution joins those pinned
//! build identities with live vault, owner and machine facts and authenticated [`Session`]
//! evidence, returning an opaque single-use [`ModelChannel`] witness that can be revalidated
//! and handed off once through [`Registry::with_channel`].

use crate::effect::OutsidePort;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_machine::{MachineClass, MachineId, MachinePart};
use core_pack_api::{CompiledBody, Pin, PortCall};
use core_people::PersonId;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_REGISTRY_ID: AtomicU64 = AtomicU64::new(1);

/// The authenticated channel kind that carries a model call.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum ChannelKind {
    /// Compiled in-process model execution with no outside continuation.
    InProcess,
    /// Authenticated same-machine supervised runtime with no outside continuation.
    Supervised,
    /// Live authenticated peer machine paired as `Yours` for this vault and owner.
    Paired(MachineId),
    /// Exact external transport destination identity.
    External(Id),
}

/// Host runtime transport for in-process, supervised same-machine and paired-peer channels.
pub trait ModelPort: Send + Sync {
    /// Accepts immutable request bytes bound to `generation`.
    fn accept(&self, generation: Id, bytes: &[u8]) -> Option<Vec<u8>>;
}

impl fmt::Debug for dyn ModelPort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("model_channel::ModelPort")
    }
}

/// Actual transport object carrying a model call.
#[derive(Clone)]
pub enum Transport {
    /// Host-provided runtime model port.
    Runtime(Arc<dyn ModelPort>),
    /// Ordinary outside HTTP port (external destinations only).
    Http(Arc<dyn OutsidePort + Send + Sync>),
}

impl fmt::Debug for Transport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Transport::Runtime(_) => f.write_str("Transport::Runtime"),
            Transport::Http(_) => f.write_str("Transport::Http"),
        }
    }
}

/// Selected model fill, installed pin, actual compiled body, transport and reachable outside
/// continuations (including nested ones).
#[derive(Clone)]
pub struct ModelPath {
    pub call: PortCall,
    pub entry: Name,
    pub pin: Pin,
    pub body: Arc<dyn CompiledBody + Send + Sync>,
    pub transport: Transport,
    pub outside: Vec<PortCall>,
}

/// Authenticated live session returned by a host attestor.
#[derive(Clone)]
pub struct Session {
    pub vault: Id,
    pub generation: Id,
    pub kind: ChannelKind,
    pub transport: Transport,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("vault", &self.vault)
            .field("generation", &self.generation)
            .field("kind", &self.kind)
            .field("transport", &self.transport)
            .finish()
    }
}

/// Trusted build registration linking a concrete model path to its expected channel kind and
/// live host attestor.
#[derive(Clone)]
pub struct Link {
    pub path: ModelPath,
    pub expected: ChannelKind,
    pub attest: Option<Arc<dyn Fn() -> Option<Session> + Send + Sync>>,
}

/// Gate snapshot of the current model call path, vault, owner and machine state.
#[derive(Copy, Clone)]
pub struct Facts<'a> {
    pub path: &'a ModelPath,
    pub vault: Id,
    pub owner: PersonId,
    pub machines: &'a MachinePart,
}

/// Opaque single-use host witness proving a resolved model channel for one session generation.
pub struct ModelChannel {
    registry_id: u64,
    link_index: usize,
    vault: Id,
    owner: PersonId,
    kind: ChannelKind,
    generation: Id,
    transport: Transport,
    outside: Vec<PortCall>,
}

impl ModelChannel {
    /// The proved channel kind.
    pub fn kind(&self) -> ChannelKind {
        self.kind
    }
}

impl fmt::Debug for ModelChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelChannel")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Immutable host registry of trusted model channel links.
pub struct Registry {
    id: u64,
    links: Box<[Link]>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl fmt::Debug for Registry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("model_channel::Registry")
    }
}

impl Registry {
    /// Creates an immutable registry holding the host's trusted links.
    pub fn new(links: Vec<Link>) -> Self {
        let id = NEXT_REGISTRY_ID.fetch_add(1, Ordering::Relaxed);
        Self {
            id,
            links: links.into_boxed_slice(),
        }
    }

    /// Resolves `now` against the registered links and live host attestation.
    /// Returns `None` when unclassified, ambiguous, unattested, mismatched or forbidden.
    pub fn resolve(&self, now: &Facts<'_>) -> Option<ModelChannel> {
        let link_index = self.unique_matching_link(now.path)?;
        let link = self.links.get(link_index)?;
        let session = attest_link(link, now)?;
        Some(ModelChannel {
            registry_id: self.id,
            link_index,
            vault: now.vault,
            owner: now.owner,
            kind: session.kind,
            generation: session.generation,
            transport: session.transport,
            outside: now.path.outside.clone(),
        })
    }

    /// Revalidates `bound` against live host attestation, peer standing and session generation.
    pub fn revalidate(&self, bound: &ModelChannel, now: &Facts<'_>) -> bool {
        self.live_session(bound, now).is_some()
    }

    /// Consumes `bound`, revalidates it live against `now`, and hands the live transport and
    /// session generation to `accept` only if revalidation holds.
    pub fn with_channel<T>(
        &self,
        bound: ModelChannel,
        now: &Facts<'_>,
        accept: impl FnOnce(&Transport, Id) -> T,
    ) -> Option<T> {
        let session = self.live_session(&bound, now)?;
        Some(accept(&session.transport, session.generation))
    }

    fn unique_matching_link(&self, current: &ModelPath) -> Option<usize> {
        let mut matches = self
            .links
            .iter()
            .enumerate()
            .filter(|(_, link)| path_matches(&link.path, current))
            .map(|(index, _)| index);
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }

    fn live_session(&self, bound: &ModelChannel, now: &Facts<'_>) -> Option<Session> {
        let link_index = self.unique_matching_link(now.path)?;
        let link = self.links.get(link_index)?;
        let same_binding = bound.registry_id == self.id
            && bound.link_index == link_index
            && bound.vault == now.vault
            && bound.owner == now.owner
            && bound.outside == now.path.outside
            && link.expected == bound.kind;
        if !same_binding {
            return None;
        }
        let session = attest_link(link, now)?;
        let same_session = session.generation == bound.generation
            && session.kind == bound.kind
            && same_transport(&bound.transport, &session.transport);
        same_session.then_some(session)
    }
}

fn attest_link(link: &Link, now: &Facts<'_>) -> Option<Session> {
    let valid = body_matches_pin(now.path)
        && outside_allowed(link.expected, &link.path, now.path)
        && transport_matches_kind(link.expected, &link.path.transport)
        && channel_facts_hold(link.expected, now);
    if !valid {
        return None;
    }
    let attest = link.attest.as_ref()?;
    let session = attest()?;
    session_matches(&session, now.vault, link.expected, &link.path.transport).then_some(session)
}

fn path_matches(linked: &ModelPath, current: &ModelPath) -> bool {
    call_matches(&linked.call, &current.call)
        && linked.entry == current.entry
        && linked.pin == current.pin
        && same_body(&linked.body, &current.body)
        && same_transport(&linked.transport, &current.transport)
}

fn call_matches(linked: &PortCall, current: &PortCall) -> bool {
    linked.port == current.port
        && linked.operation == current.operation
        && linked.filler == current.filler
        && linked
            .at
            .as_ref()
            .is_none_or(|at| current.at.as_ref() == Some(at))
        && linked
            .until
            .as_ref()
            .is_none_or(|until| current.until.as_ref() == Some(until))
}

fn body_matches_pin(path: &ModelPath) -> bool {
    path.body.pin() == path.pin && path.call.filler.as_ref() == Some(&path.pin.name)
}

fn outside_allowed(kind: ChannelKind, linked: &ModelPath, current: &ModelPath) -> bool {
    match kind {
        ChannelKind::InProcess | ChannelKind::Supervised | ChannelKind::Paired(_) => {
            linked.outside.is_empty() && current.outside.is_empty()
        }
        ChannelKind::External(_) => current.outside.iter().all(|call| {
            linked
                .outside
                .iter()
                .any(|allowed| call_matches(allowed, call))
        }),
    }
}

fn transport_matches_kind(kind: ChannelKind, transport: &Transport) -> bool {
    match transport {
        Transport::Runtime(_) => true,
        Transport::Http(_) => matches!(kind, ChannelKind::External(_)),
    }
}

fn channel_facts_hold(kind: ChannelKind, now: &Facts<'_>) -> bool {
    match kind {
        ChannelKind::InProcess | ChannelKind::Supervised | ChannelKind::External(_) => true,
        ChannelKind::Paired(peer) => {
            now.machines.is_in(&peer)
                && now.machines.class_in_force(&peer) == Some(MachineClass::Yours)
                && now.machines.owner_of(&peer) == Some(now.owner)
        }
    }
}

fn session_matches(
    session: &Session,
    vault: Id,
    expected: ChannelKind,
    linked_transport: &Transport,
) -> bool {
    session.vault == vault
        && session.kind == expected
        && transport_matches_kind(session.kind, &session.transport)
        && same_transport(linked_transport, &session.transport)
}

fn same_body(
    left: &Arc<dyn CompiledBody + Send + Sync>,
    right: &Arc<dyn CompiledBody + Send + Sync>,
) -> bool {
    std::ptr::addr_eq(Arc::as_ptr(left), Arc::as_ptr(right))
}

fn same_transport(left: &Transport, right: &Transport) -> bool {
    match (left, right) {
        (Transport::Runtime(a), Transport::Runtime(b)) => {
            std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
        }
        (Transport::Http(a), Transport::Http(b)) => {
            std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_and_witness_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Registry>();
        assert_send_sync::<ModelChannel>();
        assert_send_sync::<Link>();
        assert_send_sync::<ModelPath>();
        assert_send_sync::<Session>();
        assert_send_sync::<Transport>();
        assert_send_sync::<ChannelKind>();
    }

    #[test]
    fn external_channel_validates_exact_target_generation_and_vault_with_no_home_fallback() {
        use core_base::fingerprint::Purpose;
        use core_base::register::Refusal;
        use core_pack_api::{
            ActContext, Answer, ContentHash, CoreCalls, HookOutcome, HookPoint, Version,
        };
        use core_rows::store::View;
        use std::sync::Mutex;

        struct DummyBody(Pin);
        impl CompiledBody for DummyBody {
            fn pin(&self) -> Pin {
                self.0.clone()
            }
            fn call(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &[u8],
                _: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                unreachable!()
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        struct DummyPort;
        impl ModelPort for DummyPort {
            fn accept(&self, _: Id, bytes: &[u8]) -> Option<Vec<u8>> {
                Some(bytes.to_vec())
            }
        }

        let id = |s: &str| Id::of(Purpose::new("test.model_channel.ext"), &[s.as_bytes()]);
        let target_a = id("target-a");
        let target_b = id("target-b");
        let vault_a = id("vault-a");
        let vault_b = id("vault-b");
        let owner = PersonId(id("owner"));
        let machines = MachinePart::default();

        let pack = Name::new("wire_embed");
        let pin = Pin {
            name: pack.clone(),
            version: Version::new(1, 0, 0),
            hash: ContentHash::of(b"dummy-embed-body"),
        };
        let path = ModelPath {
            call: PortCall::new(Name::new("embedder"), Name::new("memory.index.vector"))
                .filled_by(pack),
            entry: Name::new("wire_embed.serve"),
            pin: pin.clone(),
            body: Arc::new(DummyBody(pin)),
            transport: Transport::Runtime(Arc::new(DummyPort)),
            outside: Vec::new(),
        };

        let live_vault = Arc::new(Mutex::new(vault_a));
        let live_gen = Arc::new(Mutex::new(id("gen-1")));
        let live_kind = Arc::new(Mutex::new(ChannelKind::External(target_a)));
        let session_transport = path.transport.clone();

        let link = Link {
            path: path.clone(),
            expected: ChannelKind::External(target_a),
            attest: Some(Arc::new({
                let live_vault = live_vault.clone();
                let live_gen = live_gen.clone();
                let live_kind = live_kind.clone();
                move || {
                    Some(Session {
                        vault: *live_vault.lock().unwrap(),
                        generation: *live_gen.lock().unwrap(),
                        kind: *live_kind.lock().unwrap(),
                        transport: session_transport.clone(),
                    })
                }
            })),
        };
        let registry = Registry::new(vec![link]);
        let facts = Facts {
            path: &path,
            vault: vault_a,
            owner,
            machines: &machines,
        };

        // Exact match resolves and revalidates as External(target_a).
        let channel = registry.resolve(&facts).expect("resolves exact external");
        assert_eq!(channel.kind(), ChannelKind::External(target_a));
        assert!(registry.revalidate(&channel, &facts));

        // Wrong target_id in live session must fail (no fallback).
        *live_kind.lock().unwrap() = ChannelKind::External(target_b);
        assert!(!registry.revalidate(&channel, &facts));
        assert!(registry.resolve(&facts).is_none());

        // Attempting to attest as Supervised / Home must fail (no fallback to Home).
        *live_kind.lock().unwrap() = ChannelKind::Supervised;
        assert!(!registry.revalidate(&channel, &facts));
        assert!(registry.resolve(&facts).is_none());

        // Restore kind, change vault -> must fail.
        *live_kind.lock().unwrap() = ChannelKind::External(target_a);
        *live_vault.lock().unwrap() = vault_b;
        assert!(!registry.revalidate(&channel, &facts));
        assert!(registry.resolve(&facts).is_none());

        // Restore vault, rotate generation -> existing witness must fail revalidation.
        *live_vault.lock().unwrap() = vault_a;
        *live_gen.lock().unwrap() = id("gen-2");
        assert!(!registry.revalidate(&channel, &facts));
        assert!(registry.with_channel(channel, &facts, |_, _| ()).is_none());

        // Fresh resolution picks up the new generation.
        let fresh = registry.resolve(&facts).expect("resolves new gen");
        assert_eq!(
            registry.with_channel(fresh, &facts, |_, generation| generation),
            Some(id("gen-2"))
        );
    }
}
