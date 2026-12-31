//! Short-lived speculative results. Matching never grants access: the body checks the selected
//! rows against the current view before using them.

use crate::forms::{AskArgs, PrewarmArgs, Reply};
use core_pack_api::ActContext;
use core_pack_api::base::Id;
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::rows::scope::Moment;
use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const DEFAULT_TTL_MS: u64 = 25_000;
pub const MIN_DRAFT_CHARS: usize = 12;
pub const DEFAULT_MAX_ENTRIES: usize = 128;
pub const OVERLAP_REUSE_THRESHOLD: f64 = 0.85;
pub const DEFAULT_MAX_READERS: usize = 16;

pub fn max_prewarm_concurrency(max_readers: usize) -> usize {
    (max_readers / 4).max(1)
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
pub struct PrewarmGate {
    cap: usize,
    active: AtomicUsize,
}

pub struct PrewarmPermit<'a>(&'a PrewarmGate);

impl PrewarmGate {
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            active: AtomicUsize::new(0),
        }
    }

    pub fn try_acquire(&self) -> Option<PrewarmPermit<'_>> {
        // The count publishes no other data. Cache contents have their own lock.
        self.active
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < self.cap).then(|| n + 1)
            })
            .ok()
            .map(|_| PrewarmPermit(self))
    }
}

impl Drop for PrewarmPermit<'_> {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::Relaxed);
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
    let reader = (&cx.actor, &cx.for_whom, cx.place, &cx.scope, room, thread);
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
        if self.max_entries == 0 {
            return;
        }
        self.entries
            .retain(|e| !e.expired(at, self.ttl_ms) && (e.scope != scope || e.hash != draft.hash));
        if self.entries.len() == self.max_entries {
            self.entries.pop_front();
        }
        self.entries.push_back(Arc::new(Entry {
            scope,
            hash: draft.hash,
            tokens: draft.tokens,
            reply,
            at,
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
    GATE.get_or_init(|| PrewarmGate::new(max_prewarm_concurrency(DEFAULT_MAX_READERS)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b17_prewarm_normalizes_draft_and_computes_token_overlap() {
        let plain = normalize_draft("find heron notes");
        assert_eq!(normalize_draft("  Find Heron Notes?!. "), plain);
        assert_eq!(normalize_draft("FIND\tHeron\u{2003} notes ? ! "), plain);
        assert_eq!(plain.text, "find heron notes");
        assert_eq!(plain.hash, file_hash(plain.text.as_bytes()));
        let tokens = |s| normalize_draft(s).tokens;
        assert_eq!(
            tokens("Été-42,été"),
            BTreeSet::from([String::from("été"), String::from("42")])
        );
        assert_eq!(token_overlap(&tokens(""), &tokens("!")), 0.0);
        let base = tokens("find heron notes along the river");
        let close = tokens("find heron notes along the river today");
        assert_eq!(token_overlap(&base, &close), 6.0 / 7.0);
        assert!(token_overlap(&base, &close) >= OVERLAP_REUSE_THRESHOLD);
        assert!(token_overlap(&plain.tokens, &base) < OVERLAP_REUSE_THRESHOLD);
    }

    #[test]
    fn b17_prewarm_lru_ttl_eviction_and_concurrency_cap() {
        let scope = ScopeKey {
            reader_scope_digest: [1; 32],
            room: None,
            thread: None,
            ask_shape_digest: [2; 32],
        };
        let mut cache = PrewarmCache::new(2, DEFAULT_TTL_MS);
        let a = normalize_draft("find heron notes along the river today");
        let b = normalize_draft("find heron notes along the river");
        let c = normalize_draft("summer in the mountains");
        let at = Moment(10);
        for draft in [&a, &b] {
            cache.insert(scope.clone(), draft.clone(), Reply::default(), at);
        }
        let reordered = normalize_draft("today find heron notes along the river");
        assert!(matches!(
            cache.lookup(&scope, &reordered, at),
            Some(WarmHit::Overlap { overlap: 1.0, .. })
        ));
        cache.insert(scope.clone(), c, Reply::default(), at);
        // The best overlap promoted a. The evicted b can now hit only by overlap.
        assert!(matches!(
            cache.lookup(&scope, &b, at),
            Some(WarmHit::Overlap { .. })
        ));
        let mut other = scope.clone();
        other.reader_scope_digest = [3; 32];
        assert!(cache.lookup(&other, &a, Moment(25_011)).is_none());
        assert!(cache.lookup(&scope, &a, Moment(9)).is_none());
        assert!(matches!(
            cache.lookup(&scope, &a, Moment(25_010)),
            Some(WarmHit::Exact(_))
        ));
        assert!(cache.lookup(&scope, &a, Moment(25_011)).is_none());

        assert_eq!(max_prewarm_concurrency(3), 1);
        let gate = PrewarmGate::new(max_prewarm_concurrency(DEFAULT_MAX_READERS));
        let mut held: Vec<_> = (0..4).map(|_| gate.try_acquire().unwrap()).collect();
        assert!(gate.try_acquire().is_none());
        drop(held.pop());
        assert!(gate.try_acquire().is_some());
    }
}
