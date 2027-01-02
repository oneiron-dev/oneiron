//! Short-lived speculative results. Matching never grants access: the body checks the selected
//! rows against the current view before using them.

use crate::forms::{AskArgs, PrewarmArgs, Reply};
use core_pack_api::ActContext;
use core_pack_api::base::Id;
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::rows::scope::{Moment, ScopeValue};
use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const DEFAULT_TTL_MS: u64 = 25_000;
pub const MIN_DRAFT_CHARS: usize = 12;
pub const DEFAULT_MAX_ENTRIES: usize = 128;
pub const OVERLAP_REUSE_THRESHOLD: f64 = 0.85;
pub const DEFAULT_MAX_READERS: usize = 16;
/// Bounded wall-time ceiling for speculative `recall.prewarm` searches so a cold or large
/// vault never stalls a read worker (or a rare inline fallback) for multiple seconds.
pub const DEFAULT_PREWARM_DEADLINE_MS: u64 = 250;

pub fn max_prewarm_concurrency(max_readers: usize) -> usize {
    (max_readers / 4).max(1)
}

/// Effective speculative prewarm concurrency cap for a pool with `max_readers` live workers:
/// reserves at least one worker for interactive reads (`0` when `max_readers < 2` so a 1-worker
/// pool never starves interactive reads behind speculative prewarm).
pub fn bounded_prewarm_concurrency(max_readers: usize) -> usize {
    if max_readers < 2 {
        0
    } else {
        max_prewarm_concurrency(max_readers).min(max_readers - 1)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizedDraft {
    pub text: String,
    pub hash: [u8; 32],
    pub tokens: BTreeSet<String>,
}

pub fn normalize_draft(raw: &str) -> NormalizedDraft {
    let text = raw
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '?' | '!' | '.'))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let hash = file_hash(text.as_bytes());
    let tokens = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    NormalizedDraft { text, hash, tokens }
}

pub fn token_overlap(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    let common = a.intersection(b).count();
    let union = a.len() + b.len() - common;
    if union == 0 {
        return 0.0;
    }
    common as f64 / union as f64
}

/// There is no queue: only the holder of a permit does speculative work.
/// Packs `(cap: u32, active: u32)` into a single `AtomicU64` so `try_acquire` and `set_cap`
/// linearize in one atomic CAS transaction with zero cap-resize race (P2-3).
pub struct PrewarmGate {
    state: AtomicU64,
}

pub struct PrewarmPermit<'a>(&'a PrewarmGate);

impl PrewarmGate {
    #[inline]
    fn pack(cap: u32, active: u32) -> u64 {
        (u64::from(cap) << 32) | u64::from(active)
    }
    #[inline]
    fn unpack(raw: u64) -> (u32, u32) {
        ((raw >> 32) as u32, raw as u32)
    }

    pub fn new(cap: usize) -> Self {
        let cap = u32::try_from(cap).unwrap_or(u32::MAX);
        Self {
            state: AtomicU64::new(Self::pack(cap, 0)),
        }
    }

    pub fn cap(&self) -> usize {
        Self::unpack(self.state.load(Ordering::Acquire)).0 as usize
    }

    pub fn set_cap(&self, cap: usize) {
        let cap = u32::try_from(cap).unwrap_or(u32::MAX);
        let _ = self
            .state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |raw| {
                let (_, active) = Self::unpack(raw);
                Some(Self::pack(cap, active))
            });
    }

    pub fn try_acquire(&self) -> Option<PrewarmPermit<'_>> {
        self.state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |raw| {
                let (cap, active) = Self::unpack(raw);
                (active < cap).then(|| Self::pack(cap, active + 1))
            })
            .ok()
            .map(|_| PrewarmPermit(self))
    }
}

impl Drop for PrewarmPermit<'_> {
    fn drop(&mut self) {
        let _ = self
            .0
            .state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |raw| {
                let (cap, active) = PrewarmGate::unpack(raw);
                Some(PrewarmGate::pack(cap, active.saturating_sub(1)))
            });
    }
}

pub fn ask_from_prewarm(args: &PrewarmArgs) -> AskArgs {
    AskArgs {
        question: args.draft.clone(),
        inside: args.places.clone(),
        kinds: args.kinds.clone(),
        effort: args.effort.clone(),
        rows: args.rows,
        reader: args.reader.clone(),
        reader_tokens: args.reader_tokens,
        form: args.form.clone(),
        deadline_ms: Some(DEFAULT_PREWARM_DEADLINE_MS),
        ..AskArgs::default()
    }
}

/// The part of the key that must match even for similar questions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeKey {
    reader_scope_digest: [u8; 32],
    room: Option<Id>,
    thread: Option<Id>,
    ask_shape_digest: [u8; 32],
}

pub fn scope_key(
    cx: &ActContext,
    args: &AskArgs,
    room: Option<Id>,
    thread: Option<Id>,
) -> ScopeKey {
    // Exhaustively destructure ScopeValue so any future field must be explicitly handled;
    // `at` is omitted because TTL is enforced separately against `cx.at`.
    let ScopeValue {
        reader: scope_reader,
        at: _,
        sights,
    } = &cx.scope;
    let reader = (
        &cx.actor,
        &cx.for_whom,
        cx.place,
        *scope_reader,
        sights,
        room,
        thread,
    );
    // Settings also determine the effective budget, places and ranking. Run capture alone
    // is decided anew by the live ask and has no bearing on the search.
    let settings: Vec<_> = cx
        .settings
        .iter()
        .filter(|(key, _)| **key != crate::keys::CAPTURE_RUNS)
        .collect();
    let shape = (
        &args.inside,
        &args.kinds,
        &args.effort,
        args.rows,
        &args.reader,
        args.reader_tokens,
        &args.form,
        settings,
    );
    ScopeKey {
        reader_scope_digest: file_hash(
            &postcard::to_allocvec(&reader).expect("reader scope encodes"),
        ),
        room,
        thread,
        ask_shape_digest: file_hash(&postcard::to_allocvec(&shape).expect("ask shape encodes")),
    }
}

#[derive(Debug)]
pub enum WarmHit {
    Exact(Reply),
    Overlap { reply: Reply, overlap: f64 },
}

struct Entry {
    scope: ScopeKey,
    hash: [u8; 32],
    tokens: BTreeSet<String>,
    reply: Reply,
    at: Moment,
    seq: u64,
}

impl Entry {
    fn expired(&self, now: Moment, ttl_ms: u64) -> bool {
        now.0.saturating_sub(self.at.0) > ttl_ms
    }
}

/// Oldest first. The same short list supports scanning for the best overlap and promotion
/// on either kind of hit. Promotion never extends the lifetime of a result.
pub struct PrewarmCache {
    max_entries: usize,
    ttl_ms: u64,
    entries: VecDeque<Arc<Entry>>,
}

impl PrewarmCache {
    pub fn new(max_entries: usize, ttl_ms: u64) -> Self {
        Self {
            max_entries,
            ttl_ms,
            entries: VecDeque::new(),
        }
    }

    pub fn insert(&mut self, scope: ScopeKey, draft: NormalizedDraft, reply: Reply, at: Moment) {
        self.insert_at_seq(scope, draft, reply, at, 0);
    }

    /// Inserts a prewarmed reply captured at store snapshot `seq`. Refuses to overwrite a live
    /// non-expired entry for the same `(scope, draft.hash)` whose `seq` is strictly newer (P2-4),
    /// preventing a slow worker on an older snapshot from regressing cache freshness.
    pub fn insert_at_seq(
        &mut self,
        scope: ScopeKey,
        draft: NormalizedDraft,
        reply: Reply,
        at: Moment,
        seq: u64,
    ) {
        if self.max_entries == 0 {
            return;
        }
        self.entries.retain(|e| !e.expired(at, self.ttl_ms));
        if self
            .entries
            .iter()
            .any(|e| e.scope == scope && e.hash == draft.hash && e.seq > seq)
        {
            return;
        }
        self.entries
            .retain(|e| e.scope != scope || e.hash != draft.hash);
        if self.entries.len() == self.max_entries {
            self.entries.pop_front();
        }
        self.entries.push_back(Arc::new(Entry {
            scope,
            hash: draft.hash,
            tokens: draft.tokens,
            reply,
            at,
            seq,
        }));
    }

    pub fn lookup(
        &mut self,
        scope: &ScopeKey,
        draft: &NormalizedDraft,
        now: Moment,
    ) -> Option<WarmHit> {
        let (entry, overlap) = self.select(scope, draft, now, true)?;
        let reply = entry.reply.clone();
        Some(match overlap {
            None => WarmHit::Exact(reply),
            Some(overlap) => WarmHit::Overlap { reply, overlap },
        })
    }

    fn select(
        &mut self,
        scope: &ScopeKey,
        draft: &NormalizedDraft,
        now: Moment,
        allow_overlap: bool,
    ) -> Option<(Arc<Entry>, Option<f64>)> {
        // A miss on a different vault's clock must not age this reader's entries.
        self.entries
            .retain(|e| &e.scope != scope || !e.expired(now, self.ttl_ms));
        let candidates = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| now >= e.at && &e.scope == scope);
        let exact = candidates.clone().find(|(_, e)| e.hash == draft.hash);
        let (index, overlap) = if let Some((i, _)) = exact {
            (i, None)
        } else if allow_overlap {
            let (i, best) = candidates
                .map(|(i, e)| (i, token_overlap(&e.tokens, &draft.tokens)))
                .filter(|(_, score)| *score >= OVERLAP_REUSE_THRESHOLD)
                .max_by(|a, b| a.1.total_cmp(&b.1))?;
            (i, Some(best))
        } else {
            return None;
        };
        let entry = self.entries.remove(index)?;
        self.entries.push_back(Arc::clone(&entry));
        Some((entry, overlap))
    }
}

static CACHE: OnceLock<Mutex<PrewarmCache>> = OnceLock::new();

pub(crate) fn global_cache() -> &'static Mutex<PrewarmCache> {
    CACHE.get_or_init(|| Mutex::new(PrewarmCache::new(DEFAULT_MAX_ENTRIES, DEFAULT_TTL_MS)))
}

pub(crate) fn global_gate() -> &'static PrewarmGate {
    static GATE: OnceLock<PrewarmGate> = OnceLock::new();
    GATE.get_or_init(|| PrewarmGate::new(bounded_prewarm_concurrency(DEFAULT_MAX_READERS)))
}

/// Aligns the process-wide prewarm concurrency cap with the host read-worker pool size.
pub fn configure_max_readers(max_readers: usize) {
    global_gate().set_cap(bounded_prewarm_concurrency(max_readers));
}

pub(crate) fn has_prewarmed() -> bool {
    CACHE.get().is_some()
}

/// Do not hold the global lock across memory reads. Evict only the selected entry, not
/// a fresh result another pass might have put under the same key in the meantime.
pub(crate) fn lookup_fresh(
    scope: &ScopeKey,
    draft: &NormalizedDraft,
    now: Moment,
    allow_overlap: bool,
    fresh: impl FnOnce(&Reply) -> bool,
) -> Option<Reply> {
    let cache = || global_cache().lock().unwrap_or_else(|e| e.into_inner());
    let (entry, _) = cache().select(scope, draft, now, allow_overlap)?;
    if fresh(&entry.reply) {
        return Some(entry.reply.clone());
    }
    cache().entries.retain(|e| !Arc::ptr_eq(e, &entry));
    None
}

/// Non-blocking cache lookup for speculative `recall.prewarm`: never stalls waiting on a contended
/// cache mutex past its deadline budget (P1-5).
pub(crate) fn try_lookup_fresh(
    scope: &ScopeKey,
    draft: &NormalizedDraft,
    now: Moment,
    view_seq: u64,
    allow_overlap: bool,
    fresh: impl FnOnce(&Reply) -> bool,
) -> Option<Reply> {
    let entry = {
        let mut cache = match global_cache().try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return None,
        };
        cache.select(scope, draft, now, allow_overlap)?.0
    };
    if fresh(&entry.reply) {
        return Some(entry.reply.clone());
    }
    // P2-B: Never let an older snapshot (`view_seq < entry.seq`) evict a newer snapshot's entry.
    if entry.seq <= view_seq
        && let Ok(mut cache) = global_cache().try_lock()
    {
        cache.entries.retain(|e| !Arc::ptr_eq(e, &entry));
    }
    None
}

/// Non-blocking cache insert for speculative `recall.prewarm`: if the mutex is contended, drops
/// the speculative entry rather than blocking past the 250ms budget (P1-5).
pub(crate) fn try_insert_at_seq(
    scope: ScopeKey,
    draft: NormalizedDraft,
    reply: Reply,
    at: Moment,
    seq: u64,
) -> bool {
    let mut cache = match global_cache().try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return false,
    };
    cache.insert_at_seq(scope, draft, reply, at, seq);
    true
}
