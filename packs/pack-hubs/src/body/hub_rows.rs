//! The hub and its followed refs: `hubs.put`, `hubs.remove`, `hubs.ref.set`, `hubs.list`. Old rules: the text
//! checks of a hub's fields and of a ref (`ref_policy`), the URL rule of a hub over HTTP (`hub_index`).

use super::{
    HubsBody, cap, done, draft, encode, exactly, http_index, hub_key, in_reach, invalid,
    no_such_hub, own_row, own_rows, packages_prefix, ref_key, refs_prefix, stored,
    transport_not_built, updates_prefix, writer,
};
use crate::forms::{Discover, HubArgs, HubDone, HubKind, HubListed, HubPut, HubSeen, HubSyncPolicy, HubTrust, ListRequest, Listing, RefRow, RefSet};
use crate::hub_index::{checked_git_endpoint, checked_hub_url, checked_local_endpoint};
use crate::{keys, kinds, ports, words};
use crate::ref_policy::check_hub_text;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityBody, EntityId, MemoryCalls, NewEntity, Source, TABLE_ENTITY, WriterClass, read_entity};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Row, View};
use core_pack_api::{ActContext, Answer, BoundEnvelope, CoreCalls, PortAnswer, PortCall};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The fields of a hub's entity; its label is the name.
mod field {
    pub const KIND: &str = "kind";
    pub const ENDPOINT: &str = "endpoint";
    pub const TRUST: &str = "trust";
    pub const FILLER: &str = "filler";
}

/// The pinned word of a plain enum (its serde name), for an entity's field.
fn word<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value).ok().and_then(|v| v.as_str().map(str::to_owned)).expect("a plain enum writes as its word")
}

fn from_word<T: DeserializeOwned>(word: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(word.to_owned())).ok()
}

/// What a hub's entity says, or none when a field does not read.
fn seen(hub: Id, entity: EntityBody) -> Option<HubSeen> {
    let kind: HubKind = from_word(entity.fields.get(field::KIND)?)?;
    let trust: HubTrust = from_word(entity.fields.get(field::TRUST)?)?;
    let filler = match entity.fields.get(field::FILLER) {
        Some(name) => Some(Name::parse(name).ok()?),
        None => None,
    };
    Some(HubSeen { hub, name: entity.label, kind, endpoint: entity.fields.get(field::ENDPOINT)?.clone(), trust, filler })
}

/// The hub as the call may see it: its row and what it says. A hub out of reach is one that is not there.
pub(super) fn hub_shown(view: &dyn View, cx: &ActContext, hub: &Id) -> Result<(Row, HubSeen), Refusal> {
    let (row, entity) = read_entity(view, &EntityId(*hub)).filter(|(row, _)| row.kind == kinds::HUB && in_reach(cx, &row.place)).ok_or_else(|| no_such_hub(hub))?;
    let seen = seen(*hub, entity).ok_or_else(|| invalid("the hub's row does not read as a hub".to_string()))?;
    Ok((row, seen))
}

/// The followed refs of a hub that the call may see, in key order.
pub(super) fn refs_of(view: &dyn View, cx: &ActContext, hub: &Id) -> Vec<RefRow> {
    own_rows(view, cx, &kinds::REF, &refs_prefix(hub)).iter().filter_map(|(_, row)| stored(row).ok()).collect()
}

impl HubsBody {
    /// `hubs.put`: a new hub at the call's place. Its id is made from the act, so the same call again is the same
    /// hub and a hub erased is never written again at its key.
    pub(super) fn put(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: HubPut) -> Result<Answer, Refusal> {
        check_hub_text(&args.name, "hub name must be non-empty").map_err(invalid)?;
        let name = args.name.trim().to_ascii_lowercase();
        if name == "shipped" || name.starts_with("shipped:") {
            return Err(invalid("the shipped: prefix is reserved for pack members"));
        }
        // The endpoint is a hub text of every kind (the old hub record's bound), then its kind's own location: a
        // location that carries a login is refused here, before any row is written.
        check_hub_text(&args.endpoint, "skill hub endpoint must be non-empty configurable data").map_err(invalid)?;
        let endpoint = match args.kind {
            HubKind::HttpIndex => checked_hub_url(&args.endpoint).map(|_| args.endpoint.clone()),
            HubKind::Git => checked_git_endpoint(&args.endpoint),
            HubKind::LocalDir => checked_local_endpoint(&args.endpoint),
        }
        .map_err(invalid)?;
        let who = writer(cx, memory);
        let mut fields = std::collections::BTreeMap::from([(field::KIND.to_owned(), word(&args.kind)), (field::ENDPOINT.to_owned(), endpoint), (field::TRUST.to_owned(), word(&args.trust))]);
        if let Some(filler) = &args.filler {
            fields.insert(field::FILLER.to_owned(), filler.as_str().to_owned());
        }
        // The source is chosen by the proved writer's class: only a human's own act states; an agent's generates.
        let source = match who.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::Imported,
        };
        let new = NewEntity { origin: cx.act.to_stored().to_vec(), place: cx.place, label: args.name, fields, level: level::PRIVATE, document: None, source, written_from: Vec::new() };
        let (EntityId(hub), batch) = memory.put_entity(view, self.kind(&kinds::HUB), &who, new)?;
        done(&HubDone { hub, refs: 0 }, batch)
    }

    /// `hubs.remove`: the hub is archived and its refs, their update rows and the packages fetched from it and
    /// never taken are deleted. Origins and signals stay: what was taken stays with where it came from.
    pub(super) fn remove(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: HubArgs) -> Result<Answer, Refusal> {
        hub_shown(view, cx, &args.hub)?;
        let mut batch = memory.archive(view, &writer(cx, memory), &hub_key(&args.hub))?;
        for (table, prefix) in [(kinds::REF, refs_prefix(&args.hub)), (kinds::UPDATE, updates_prefix(&args.hub)), (kinds::PACKAGE, packages_prefix(&args.hub))] {
            for (key, _) in own_rows(view, cx, &table, &prefix) {
                batch = batch.delete(key);
            }
        }
        done(&HubDone { hub: args.hub, refs: 0 }, batch)
    }

    /// `hubs.ref.set`: what is followed and how. The pin moves only here; what a fetch saw and what was taken
    /// stay as they were. Written at the hub's own place, so the ref goes where its hub goes.
    pub(super) fn ref_set(&self, cx: &ActContext, view: &dyn View, args: RefSet) -> Result<Answer, Refusal> {
        let (hub_row, hub) = hub_shown(view, cx, &args.hub)?;
        // The old rule of a followed ref, whatever reads the folder.
        if hub.kind == HubKind::LocalDir && args.policy != HubSyncPolicy::PinnedCommit {
            return Err(invalid("a local folder hub reads only a pinned-commit ref at a full commit"));
        }
        let key = ref_key(&args.hub, &args.ref_string);
        let earlier: Option<RefRow> = own_row(view, cx, &key).map(|row| stored(&row)).transpose()?;
        let new_ref = earlier.is_none();
        let (latest_seen, latest_taken) = earlier
            .map(|e| (e.latest_seen, e.latest_taken))
            .unwrap_or_default();
        let row = RefRow { ref_string: args.ref_string, pin: args.pin, policy: args.policy, take_updates: args.take_updates, kind: args.kind, taker: args.taker, latest_seen, latest_taken };
        row.followed().check().map_err(invalid)?;
        let refs = refs_of(view, cx, &args.hub).len() + usize::from(new_ref);
        let batch = Batch::new().put(draft(key, kinds::REF, hub_row.place, &row)?);
        done(&HubDone { hub: args.hub, refs: u32::try_from(refs).unwrap_or(u32::MAX) }, batch)
    }

    /// `hubs.list`: every hub the call may see, with its followed refs.
    pub(super) fn list(&self, cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
        let hubs: Vec<HubListed> = view
            .scan(&TABLE_ENTITY, &[])
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::HUB && in_reach(cx, &row.place))
            .filter_map(|(key, row)| seen(Id::from_stored(&key)?, row.read::<EntityBody>()?))
            .map(|hub| HubListed { refs: refs_of(view, cx, &hub.hub), hub })
            .collect();
        Ok(Answer { output: encode(&hubs), ..Answer::default() })
    }

    /// `hubs.discover` and `hubs.search`: what a hub lists, answered and not kept. `hubs.discover` asks the hub
    /// what it lists and sifts the listing here by its words: nothing a person typed leaves. `hubs.search`
    /// (`sends_words`) hands the words to the pack the hub's row names, which asks its own service: the guarded
    /// effect its declaration names. This pack's own index over HTTP is static, so there the words sift here too.
    pub(super) fn discover(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: Discover, sends_words: bool) -> Result<Answer, Refusal> {
        let (hub_row, hub) = hub_shown(view, cx, &args.hub)?;
        args.query.iter().try_for_each(|query| check_hub_text(query, "search words must be non-empty")).map_err(invalid)?;
        if sends_words && args.query.is_none() {
            return Err(invalid("search words must be non-empty: hubs.discover lists a hub with no words"));
        }
        let max_bytes = cap(cx, &keys::INDEX_MAX_BYTES);
        let listing: Listing = match (hub.filler.clone(), hub.kind) {
            (Some(filler), _) => {
                // The request is made from the hub's row: the fill is bound to it at the version read.
                let bound_to_the_hub = BoundEnvelope::of_row(hub_key(&args.hub), hub_row.version(), cx.actor.id);
                let sent = args.query.clone().filter(|_| sends_words);
                let answer = match core.call_port(&PortCall::new(ports::TRANSPORT, ports::TRANSPORT_LIST).filled_by(filler), &encode(&ListRequest { hub, query: sent }), Some(&bound_to_the_hub)) {
                    PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
                    other => other.answered()?,
                };
                let listing = exactly(&answer).filter(|_| answer.len() <= max_bytes).ok_or_else(|| Refusal::new(words::HUB_ANSWER_UNREADABLE, format!("the transport's listing does not read, or is larger than {} allows ({max_bytes} bytes)", keys::INDEX_MAX_BYTES)))?;
                if sends_words { listing } else { http_index::sifted(listing, args.query.as_deref()) }
            }
            (None, HubKind::HttpIndex) => http_index::list(core, &hub, args.query.as_deref(), max_bytes)?,
            (None, HubKind::Git | HubKind::LocalDir) => return Err(transport_not_built()),
        };
        Ok(Answer { output: encode(&listing), ..Answer::default() })
    }
}
