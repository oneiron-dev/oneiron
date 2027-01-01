//! The body: one entry per verb. It writes nothing itself: it answers output bytes and a batch of the rows it wants
//! changed. Every power was judged before it runs; it asks nobody.

mod artifacts;
mod cards;
mod default_view;
mod refs;
mod render;
#[cfg(test)]
mod stand_in_tests;
mod take;
mod versions;
#[cfg(test)]
pub(crate) use versions::page_slots;

use crate::declaration::declaration;
use crate::forms::{CardPhase, LensFile, ThemeProjection};
use crate::wire::bounds::LensLimits;
use crate::wire::generated_ui::{ExecutionAuthority, GeneratedUiCard, PrivateTheme};
use crate::{fills, keys, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, BlobHash, KindDecl, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    SettingsInForce, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

const CACHE_CAP: usize = 64;

pub(super) struct CachedTheme {
    pub public: ThemeProjection,
    pub private: Option<PrivateTheme>,
    pub digest: BlobHash,
}

pub(super) struct CachedLens {
    pub card: GeneratedUiCard,
    pub fingerprint: Id,
    pub has_execution: bool,
}

#[derive(Clone)]
pub(super) struct CachedRender {
    pub lowered: u32,
    pub render: String,
    pub render_hash: BlobHash,
}

pub(super) struct CachedCardRead {
    pub phase: CardPhase,
    pub render: String,
    pub fingerprint: Option<Id>,
    pub lowered: u32,
    pub etag: String,
}

pub(super) fn etag_matches(header: &str, etag: &str) -> bool {
    header.split(',').any(|raw| {
        let token = raw.trim();
        let token = token.strip_prefix("W/").unwrap_or(token);
        token == "*" || token == etag
    })
}

pub(super) fn limits_digest(limits: &LensLimits) -> BlobHash {
    let fields: [u64; 16] = [
        limits.wire.text_max as u64,
        limits.wire.token_max as u64,
        limits.wire.prop_expression_depth as u64,
        limits.card_rows_max as u64,
        limits.card_bytes_max as u64,
        limits.file_bytes_max as u64,
        limits.file_reads_max as u64,
        limits.surface_primitives_max as u64,
        limits.surface_components_max as u64,
        limits.stream_text_bytes_max as u64,
        limits.patch_copied_values_max as u64,
        limits.patch_ops_max as u64,
        limits.drawing_nodes_max as u64,
        limits.drawing_path_bytes_max as u64,
        limits.drawing_filters_max as u64,
        limits.expression_work_max as u64,
    ];
    let mut bytes = [0u8; 16 * 8];
    for (slot, value) in fields.iter().enumerate() {
        bytes[slot * 8..(slot + 1) * 8].copy_from_slice(&value.to_le_bytes());
    }
    BlobHash::of(&bytes)
}

fn cache_get<V>(cache: &RwLock<HashMap<BlobHash, Arc<V>>>, key: &BlobHash) -> Option<Arc<V>> {
    cache.read().ok()?.get(key).cloned()
}

fn cache_put<V>(cache: &RwLock<HashMap<BlobHash, Arc<V>>>, key: BlobHash, value: V) -> Arc<V> {
    let arc = Arc::new(value);
    if let Ok(mut guard) = cache.write() {
        if guard.len() >= CACHE_CAP && !guard.contains_key(&key) {
            guard.clear();
        }
        guard.insert(key, Arc::clone(&arc));
    }
    arc
}

/// The compiled body of the lens pack.
pub struct LensBody {
    decl: Declaration,
    pin: Pin,
    authority: Box<dyn Fn(&ActContext) -> ExecutionAuthority + Send + Sync>,
    themes: crate::wire::generated_ui::ThemeProvider,
    file_cache: RwLock<HashMap<BlobHash, Arc<LensFile>>>,
    theme_cache: RwLock<HashMap<BlobHash, Arc<CachedTheme>>>,
    checked_cache: RwLock<HashMap<BlobHash, Arc<CachedLens>>>,
    render_cache: RwLock<HashMap<BlobHash, Arc<CachedRender>>>,
    card_cache: RwLock<HashMap<BlobHash, Arc<CachedCardRead>>>,
}

impl LensBody {
    pub fn new() -> LensBody {
        let decl = declaration();
        LensBody {
            pin: decl.pin(),
            decl,
            authority: Box::new(|_| ExecutionAuthority::default()),
            themes: Default::default(),
            file_cache: RwLock::new(HashMap::new()),
            theme_cache: RwLock::new(HashMap::new()),
            checked_cache: RwLock::new(HashMap::new()),
            render_cache: RwLock::new(HashMap::new()),
            card_cache: RwLock::new(HashMap::new()),
        }
    }

    pub fn with_theme_provider(mut self, provider: crate::wire::generated_ui::ThemeProvider) -> Self {
        self.themes = provider;
        self.theme_cache = RwLock::new(HashMap::new());
        self.render_cache = RwLock::new(HashMap::new());
        self.card_cache = RwLock::new(HashMap::new());
        self
    }

    pub(super) fn cached_file(&self, hash: &BlobHash) -> Option<Arc<LensFile>> {
        cache_get(&self.file_cache, hash)
    }

    pub(super) fn cache_file(&self, hash: BlobHash, file: LensFile) -> Arc<LensFile> {
        cache_put(&self.file_cache, hash, file)
    }

    pub(super) fn cached_lens(&self, key: &BlobHash) -> Option<Arc<CachedLens>> {
        cache_get(&self.checked_cache, key)
    }

    pub(super) fn cache_lens(&self, key: BlobHash, checked: CachedLens) -> Arc<CachedLens> {
        cache_put(&self.checked_cache, key, checked)
    }

    pub(super) fn cached_render(&self, key: &BlobHash) -> Option<Arc<CachedRender>> {
        cache_get(&self.render_cache, key)
    }

    pub(super) fn cache_render(&self, key: BlobHash, rendered: CachedRender) -> Arc<CachedRender> {
        cache_put(&self.render_cache, key, rendered)
    }

    pub(super) fn cached_card_read(&self, key: &BlobHash) -> Option<Arc<CachedCardRead>> {
        cache_get(&self.card_cache, key)
    }

    pub(super) fn cache_card_read(
        &self,
        key: BlobHash,
        read: CachedCardRead,
    ) -> Arc<CachedCardRead> {
        cache_put(&self.card_cache, key, read)
    }

    pub(super) fn resolve_theme_cached(
        &self,
        settings: &SettingsInForce,
        at: Moment,
        viewer: Option<Id>,
    ) -> Result<Arc<CachedTheme>, Refusal> {
        let key = self
            .themes
            .cache_key(settings, at, viewer)
            .map_err(render::tree_refused)?;
        if let Some(cached) = cache_get(&self.theme_cache, &key) {
            return Ok(cached);
        }
        let (public, private) = self
            .themes
            .resolve_parts(settings, at, viewer)
            .map_err(render::tree_refused)?;
        let pub_bytes = serde_json::to_vec(&public).map_err(render::tree_refused)?;
        let priv_bytes = match &private {
            Some(p) => serde_json::to_vec(p).map_err(render::tree_refused)?,
            None => Vec::new(),
        };
        let mut digest_in = Vec::with_capacity(pub_bytes.len() + priv_bytes.len() + 1);
        digest_in.extend_from_slice(&pub_bytes);
        digest_in.push(u8::from(private.is_some()));
        digest_in.extend_from_slice(&priv_bytes);
        let digest = BlobHash::of(&digest_in);
        Ok(cache_put(
            &self.theme_cache,
            key,
            CachedTheme {
                public,
                private,
                digest,
            },
        ))
    }

    /// The host supplies current installed Grants and byte provenance for the
    /// proved place and reader. Neither a surface nor an emitter contributes.
    pub fn with_execution_authority(
        mut self,
        authority: impl Fn(&ActContext) -> ExecutionAuthority + Send + Sync + 'static,
    ) -> Self {
        self.authority = Box::new(authority);
        self
    }

    /// The verb's own form: the frame read as the verb's declaration says, then its `args` as the form.
    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.decl.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        match postcard::take_from_bytes(&frame.args) {
            // The hub's form is mirrored by hand: a request with a field more is refused, never read in part.
            Ok((args, rest)) if rest.is_empty() || verb != &fills::TAKE_FETCHED => Ok(args),
            _ => Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the arguments of {verb} do not read as its input form"),
            )),
        }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.decl.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    /// The value in force of one of the pack's keys; the key's default when the act carries none.
    fn value<'a>(&'a self, cx: &'a ActContext, key: &Name) -> &'a Value {
        cx.settings.get(key).unwrap_or_else(|| &self.decl.keys.iter().find(|k| &k.name == key).expect("a key this pack declares").default)
    }

    /// A number in force. A value that is no number, or is below nought, reads as nought: the strictest.
    fn number(&self, cx: &ActContext, key: &Name) -> usize {
        self.value(cx, key).as_int().and_then(|n| usize::try_from(n).ok()).unwrap_or(0)
    }

    /// A bound in force: none for a key that is not set.
    fn most(&self, cx: &ActContext, key: &Name) -> usize {
        match self.value(cx, key) {
            Value::Absent => usize::MAX,
            value => value.as_int().and_then(|n| usize::try_from(n).ok()).unwrap_or(0),
        }
    }

    fn bounds(&self, cx: &ActContext) -> LensLimits {
        LensLimits::resolve(&cx.settings)
    }

    /// The guard before a secret leaving: on unless the value in force is a plain "off".
    fn refuses_addresses(&self, cx: &ActContext) -> bool {
        self.value(cx, &keys::REFUSE_ADDRESSES_IN_LEAVES).as_bool() != Some(false)
    }
}

impl Default for LensBody {
    fn default() -> LensBody {
        LensBody::new()
    }
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), batch, ..Answer::default() })
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("an output form encodes: every field is plain data")
}

/// Who writes a row, as Memory's content trust reads it: the act's PROVED writer, as the core gives it (a human, an
/// agent, or outside). Where the core gives none, a person's row is written as an agent's, the lower trust, and a
/// machine's or a pack's as a writer outside the vault's people: never a human's on this body's own word.
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let unproved = || match cx.actor.kind {
        HolderKind::Person => WriterClass::Agent,
        HolderKind::Machine | HolderKind::Pack => WriterClass::Outside,
    };
    WriteContext { writer: core.memory().writer().unwrap_or_else(|| Writer { id: cx.actor.id, class: unproved() }), at: cx.at }
}

/// Where the words of a version come from, by the class of its proved writer (Memory refuses a label that is not
/// the writer's: `memory.source_not_the_writers`): a human states a tree, an agent generates one, and what a
/// machine or a pack writes is brought in.
fn source(writer: &Writer) -> Source {
    match writer.class {
        WriterClass::Human => Source::UserStated,
        WriterClass::Agent => Source::Generated,
        _ => Source::Imported,
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the lens pack has no verb {name}"))
}

fn no_such(what: &str) -> Refusal {
    Refusal::new(words::NO_SUCH, format!("no such {what} at this place"))
}

impl CompiledBody for LensBody {
    fn select_power(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        Ok(if name == &verbs::RENDER {
            PowerRequirement::optional_act_power()
        } else {
            PowerRequirement::ordinary()
        })
    }

    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::RENDER {
            self.render(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::ACTION_RESOLVE {
            self.action_resolve(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::REF_MAKE {
            self.ref_make(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::REF_RESOLVE {
            self.ref_resolve(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::CHECK {
            self.check(cx, self.args(name, cx, input)?)
        } else if name == &verbs::LIST {
            self.list(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::SLOTS {
            self.slots(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::EXPORT {
            self.export(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::PROPOSE {
            self.propose(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::WITHDRAW {
            self.withdraw(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::CARD_EMIT {
            self.card_emit(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::CARD_PATCH {
            self.card_patch(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::CARD_RESPOND {
            self.card_respond(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::CARD_ARCHIVE {
            self.card_archive(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::CARD_READ {
            self.card_read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &fills::TAKE_FETCHED {
            self.take_fetched(cx, view, core, self.args(name, cx, input)?)
        } else {
            self.fill_artifact(name, cx, view, input, core)
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{hook} is no hook of this pack")))
    }
}
