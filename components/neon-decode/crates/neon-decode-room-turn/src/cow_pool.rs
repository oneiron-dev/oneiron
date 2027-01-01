// SPDX-License-Identifier: Apache-2.0
//! Persistent reverse page table. A root pin protects the entire immutable path;
//! no per-page work on fork. No method publishes a Branch or takes it as a base.
use crate::{
    context_copy::ContextCopy, digest::Anchor, draft_list::DraftList, identity::Digest,
    CacheIdentity, Result,
};
use std::{
    collections::HashMap,
    sync::{
        atomic::{
            AtomicBool, AtomicU64, AtomicUsize,
            Ordering::{AcqRel, Acquire, Relaxed, Release},
        },
        mpsc, Arc, Mutex,
    },
    thread,
};

/// Small deterministic hybrid backend. Both the ring phase and all four GDN
/// cells affect future output. Arithmetic is explicitly modulo 2^32.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Hybrid {
    pub gdn: [u32; 4],
    pub conv: [u32; 4],
    pub phase: u32,
}
impl Hybrid {
    pub const BYTES: usize = 36;
    pub fn step(&mut self, id: u32, position: usize) -> [u8; 8] {
        let i = self.phase as usize;
        let x = id.wrapping_mul(0x9e3779b1) ^ (position as u32).rotate_left(15) ^ self.conv[i];
        let y = self.conv[(i + 3) % 4].rotate_left(7).wrapping_add(x);
        self.conv[i] = y;
        self.phase = (self.phase + 1) % 4;
        let mut z = y;
        for cell in &mut self.gdn {
            z ^= cell.wrapping_mul(0x85ebca6b).rotate_left(11);
            *cell = z.wrapping_add(x);
        }
        (u64::from(z) | (u64::from(y) << 32)).to_le_bytes()
    }
    pub fn from_ids(ids: &[u32]) -> Self {
        let mut s = Self::default();
        for (i, &t) in ids.iter().enumerate() {
            s.step(t, i);
        }
        s
    }
}
#[derive(Clone, Default)]
struct Cursor {
    n: usize,
    hash: Anchor,
    state: Hybrid,
}
impl Cursor {
    fn push(&mut self, id: u32) -> [u8; 8] {
        let kv = self.state.step(id, self.n);
        self.hash.push(id);
        self.n += 1;
        kv
    }
}

#[derive(Default)]
struct Storage {
    ids: Vec<u32>,
    kv: Vec<u8>,
}
struct Inner {
    page_size: usize,
    retain: usize,
    free: Mutex<Vec<Storage>>,
    live: AtomicUsize,
    reused: AtomicUsize,
    partial_copies: AtomicUsize,
}
#[derive(Clone)]
pub struct Pool(Arc<Inner>);
#[derive(Debug, PartialEq, Eq)]
pub struct PoolStats {
    pub live_pages: usize,
    pub retained_free_pages: usize,
    pub reused_pages: usize,
    pub partial_copies: usize,
}
impl Pool {
    pub fn new(page_size: usize, retained_free_pages: usize) -> Result<Self> {
        if !matches!(page_size, 16 | 256) {
            return Err("page size");
        }
        Ok(Self(Arc::new(Inner {
            page_size,
            retain: retained_free_pages,
            free: Mutex::default(),
            live: AtomicUsize::new(0),
            reused: AtomicUsize::new(0),
            partial_copies: AtomicUsize::new(0),
        })))
    }
    pub fn page_size(&self) -> usize {
        self.0.page_size
    }
    pub fn stats(&self) -> PoolStats {
        PoolStats {
            live_pages: self.0.live.load(Acquire),
            retained_free_pages: self.0.free.lock().unwrap().len(),
            reused_pages: self.0.reused.load(Relaxed),
            partial_copies: self.0.partial_copies.load(Relaxed),
        }
    }
    fn page(&self, id: Arc<CacheIdentity>, prev: Option<Arc<Page>>, staging: bool) -> Page {
        // In-flight prepare must not evict a retained slab or warm the free list on cancellation.
        let reused = if staging {
            None
        } else {
            self.0.free.lock().unwrap().pop()
        };
        if reused.is_some() {
            self.0.reused.fetch_add(1, Relaxed);
        }
        let mut data = reused.unwrap_or_default();
        data.ids.reserve_exact(self.page_size());
        let bytes = self.page_size() * id.cache_mode.kv_bytes();
        if data.kv.capacity() != bytes {
            data.kv = Vec::with_capacity(bytes);
        }
        let end = prev.as_ref().map(|p| p.end.clone()).unwrap_or_default();
        self.0.live.fetch_add(1, AcqRel);
        Page {
            pool: self.clone(),
            id,
            prev,
            end,
            data,
            staging,
        }
    }
    pub fn create(&self, id: CacheIdentity, ids: &[u32]) -> Result<Session> {
        id.validate()?;
        let mut chain = Chain {
            pool: self.clone(),
            id: Arc::new(id),
            tip: None,
        };
        chain.extend(ids);
        Ok(Session::new(chain, ids))
    }
    /// Load logical rows into new pages. Reconstruct intermediate safe points and
    /// verify the received KV and terminal recurrent tensor before exposing a pin.
    pub(crate) fn load(
        &self,
        id: &CacheIdentity,
        ids: &[u32],
        kv: &[u8],
        state: Hybrid,
    ) -> Result<Session> {
        let mut c = Chain {
            pool: self.clone(),
            id: Arc::new(id.clone()),
            tip: None,
        };
        for (tokens, data) in ids
            .chunks(self.page_size())
            .zip(kv.chunks(self.page_size() * id.cache_mode.kv_bytes()))
        {
            let mut p = self.page(c.id.clone(), c.tip.take(), false);
            p.data.ids.extend_from_slice(tokens);
            p.data.kv.extend_from_slice(data);
            for (&t, row) in tokens
                .iter()
                .zip(data.chunks_exact(id.cache_mode.kv_bytes()))
            {
                if p.end.push(t)[..row.len()] != *row {
                    return Err("KV tensor");
                }
            }
            c.tip = Some(Arc::new(p));
        }
        if c.state() != state || c.len() != ids.len() {
            return Err("recurrent tensor");
        }
        Ok(Session::new(c, ids))
    }
    /// DONATE pins a verified prefix. Only a cut within a page needs a short replay.
    pub fn donate(&self, cp: &Checkpoint, n: usize) -> Result<Donation> {
        self.check_pool(&cp.chain)?;
        let mut chain = cp.chain.clone();
        chain.rewind(n, None)?;
        Ok(Donation(chain))
    }
    /// ADOPT also checks actual tokens; metadata agreement is insufficient.
    pub fn adopt(&self, head: &Donation, id: &CacheIdentity, ids: &[u32]) -> Result<Session> {
        self.check_pool(&head.0)?;
        if head.0.id.as_ref() != id || !head.0.matches_suffix(0, ids) {
            return Err("incompatible donation");
        }
        Ok(Session::new(head.0.clone(), ids))
    }
    fn check_pool(&self, c: &Chain) -> Result<()> {
        if !Arc::ptr_eq(&self.0, &c.pool.0) {
            return Err("foreign pool");
        }
        Ok(())
    }
    /// One checkpoint per resident room. A physical page appears in exactly one
    /// of the aggregate byte counters. No scratch, free list or Rust metadata.
    pub fn residency(&self, rooms: &[&Checkpoint]) -> Result<SessionResidency> {
        Ok(self.breakdown(rooms)?.0)
    }
    /// The aggregate is the bill. Per-room views each show the full shared
    /// footprint they use, so only their unique columns may be summed.
    pub fn breakdown(
        &self,
        rooms: &[&Checkpoint],
    ) -> Result<(SessionResidency, Vec<SessionResidency>)> {
        let mut counts = HashMap::new();
        let mut seen = std::collections::HashSet::new();
        for cp in rooms {
            self.check_pool(&cp.chain)?;
            if !seen.insert(Arc::as_ptr(&cp.closed)) {
                return Err("duplicate room");
            }
            for p in cp.chain.rev() {
                *counts.entry(std::ptr::from_ref(p)).or_insert(0usize) += 1;
            }
        }
        let mut total = SessionResidency {
            unique_bytes: rooms.len() * Hybrid::BYTES,
            ..Default::default()
        };
        let mut views = Vec::with_capacity(rooms.len());
        for cp in rooms {
            let bytes = self.page_size() * (4 + cp.identity().cache_mode.kv_bytes());
            let mut view = SessionResidency {
                unique_bytes: Hybrid::BYTES,
                ..Default::default()
            };
            for p in cp.chain.rev() {
                let n = counts.get_mut(&std::ptr::from_ref(p)).unwrap();
                let shared = *n != 1;
                view.charge(bytes, shared);
                if *n != 0 {
                    total.charge(bytes, shared);
                    *n = 0;
                }
            }
            views.push(view);
        }
        Ok((total, views))
    }
}
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SessionResidency {
    pub unique_bytes: usize,
    pub shared_bytes: usize,
    pub unique_pages: usize,
    pub shared_pages: usize,
}
impl SessionResidency {
    fn charge(&mut self, bytes: usize, shared: bool) {
        if shared {
            self.shared_pages += 1;
            self.shared_bytes += bytes;
        } else {
            self.unique_pages += 1;
            self.unique_bytes += bytes;
        }
    }
}
pub struct Donation(Chain);

struct Page {
    pool: Pool,
    id: Arc<CacheIdentity>,
    prev: Option<Arc<Page>>,
    // The end cursor contains a streaming, finalizable digest of ALL tokens through this page.
    end: Cursor,
    data: Storage,
    staging: bool,
}
impl Drop for Page {
    fn drop(&mut self) {
        if !self.staging {
            let mut free = self.pool.0.free.lock().unwrap();
            if free.len() < self.pool.0.retain {
                self.data.ids.clear();
                self.data.kv.clear();
                free.push(std::mem::take(&mut self.data));
            }
        }
        self.pool.0.live.fetch_sub(1, AcqRel);
        // Drain a unique suffix iteratively, including when two pins race to drop.
        let mut link = self.prev.take();
        while let Some(mut page) = link.and_then(Arc::into_inner) {
            link = page.prev.take();
        }
    }
}
#[derive(Clone)]
struct Chain {
    pool: Pool,
    id: Arc<CacheIdentity>,
    tip: Option<Arc<Page>>,
}
impl Chain {
    fn len(&self) -> usize {
        self.tip.as_ref().map_or(0, |p| p.end.n)
    }
    fn cursor(&self) -> Cursor {
        self.tip.as_ref().map(|p| p.end.clone()).unwrap_or_default()
    }
    fn state(&self) -> Hybrid {
        self.tip.as_ref().map(|p| p.end.state).unwrap_or_default()
    }
    fn rev(&self) -> impl Iterator<Item = &Page> {
        std::iter::successors(self.tip.as_deref(), |p| p.prev.as_deref())
    }
    /// Pages run newest first. Offsets are relative to the requested suffix.
    fn suffix_chunks(&self, from: usize) -> impl Iterator<Item = (usize, &[u32])> {
        self.rev()
            .take_while(move |p| p.end.n > from)
            .map(move |p| {
                let end = p.end.n - from;
                let n = end.min(p.data.ids.len());
                (end - n, &p.data.ids[p.data.ids.len() - n..])
            })
    }
    fn matches_suffix(&self, from: usize, ids: &[u32]) -> bool {
        ids.len() == self.len() - from
            && self
                .suffix_chunks(from)
                .all(|(start, page)| ids[start..start + page.len()] == *page)
    }
    fn common_prefix(&self, from: usize, ids: &[u32]) -> usize {
        let mut hit = ids.len().min(self.len() - from);
        for (start, page) in self.suffix_chunks(from) {
            if start < hit {
                if let Some(i) = page.iter().zip(&ids[start..]).position(|(a, b)| a != b) {
                    hit = start + i;
                }
            }
        }
        hit
    }
    fn draft_list(&self, prefix: Option<&Checkpoint>) -> DraftList {
        let (from, mut list) = prefix
            .map(|cp| (cp.len(), (*cp.list).clone()))
            .unwrap_or_default();
        for (_, page) in self.suffix_chunks(from) {
            list.extend(page);
        }
        list
    }
    fn suffix(&self, from: usize) -> Vec<u32> {
        let mut v = vec![0; self.len() - from];
        for (start, page) in self.suffix_chunks(from) {
            v[start..start + page.len()].copy_from_slice(page);
        }
        v
    }
    fn push(&mut self, id: u32, staging: bool) {
        if self
            .tip
            .as_ref()
            .is_none_or(|p| p.data.ids.len() == self.pool.page_size())
        {
            self.tip = Some(Arc::new(self.pool.page(
                self.id.clone(),
                self.tip.take(),
                staging,
            )));
        }
        let tip = self.tip.as_mut().unwrap();
        if Arc::get_mut(tip).is_none() {
            // The only payload-copy site. A full tail always took the fresh-page path above.
            assert!(tip.data.ids.len() < self.pool.page_size());
            let mut copy = self.pool.page(self.id.clone(), tip.prev.clone(), staging);
            copy.end = tip.end.clone();
            copy.data.ids.extend_from_slice(&tip.data.ids);
            copy.data.kv.extend_from_slice(&tip.data.kv);
            *tip = Arc::new(copy);
            if !staging {
                self.pool.0.partial_copies.fetch_add(1, Relaxed);
            }
        }
        let p = Arc::get_mut(tip).unwrap();
        let kv = p.end.push(id);
        p.data.ids.push(id);
        p.data
            .kv
            .extend_from_slice(&kv[..self.id.cache_mode.kv_bytes()]);
    }
    fn extend(&mut self, ids: &[u32]) {
        for &id in ids {
            self.push(id, false);
        }
    }
    fn pop(&mut self) {
        self.tip = self.tip.as_ref().unwrap().prev.clone();
    }
    fn rewind(&mut self, n: usize, stop: Option<&AtomicBool>) -> Result<()> {
        if n > self.len() {
            return Err("rewind past frontier");
        }
        while self.len() > n {
            if stop.is_some_and(|flag| flag.load(Acquire)) {
                return Err("cancelled");
            }
            let p = self.tip.as_ref().unwrap();
            let start = p.end.n - p.data.ids.len();
            if n > start {
                if let Some(p) = Arc::get_mut(self.tip.as_mut().unwrap()) {
                    // The prepared tail is private. Preserve its verified KV and
                    // reconstruct only a partial page's streaming cursor.
                    p.data.ids.truncate(n - start);
                    p.data.kv.truncate((n - start) * p.id.cache_mode.kv_bytes());
                    p.end = p
                        .prev
                        .as_ref()
                        .map(|prev| prev.end.clone())
                        .unwrap_or_default();
                    for &id in &p.data.ids {
                        p.end.push(id);
                    }
                } else {
                    let ids = self.tip.as_ref().unwrap().data.ids[..n - start].to_vec();
                    self.pop();
                    for id in ids {
                        self.push(id, stop.is_some());
                    }
                }
                break;
            }
            self.pop();
        }
        Ok(())
    }
    fn check(&self, ids: &[u32]) -> Result<()> {
        if !self.matches_suffix(0, ids) {
            return Err("token mismatch");
        }
        let mut c = Cursor::default();
        let width = self.id.cache_mode.kv_bytes();
        for p in self.rev().collect::<Vec<_>>().into_iter().rev() {
            if p.id != self.id
                || p.data.ids.len() != (ids.len() - c.n).min(self.pool.page_size())
                || p.data.kv.len() != width * p.data.ids.len()
            {
                return Err("page layout");
            }
            for (&id, kv) in p.data.ids.iter().zip(p.data.kv.chunks_exact(width)) {
                if c.push(id)[..width] != *kv {
                    return Err("kv row");
                }
            }
            if p.end.n != c.n || p.end.state != c.state || p.end.hash.digest() != c.hash.digest() {
                return Err("page frontier");
            }
        }
        Ok(())
    }
}

/// Published immutably; clones pin a single root and a version-specific index slot.
#[derive(Clone)]
pub struct Checkpoint {
    chain: Chain,
    epoch: u64,
    closed: Arc<AtomicBool>,
    list: Arc<DraftList>,
    copy: Arc<Mutex<Option<ContextCopy>>>,
}
impl Checkpoint {
    pub fn len(&self) -> usize {
        self.chain.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn identity(&self) -> &CacheIdentity {
        &self.chain.id
    }
    pub fn page_size(&self) -> usize {
        self.chain.pool.page_size()
    }
    pub fn frontier(&self) -> Digest {
        self.chain.cursor().hash.digest()
    }
    pub fn ids(&self) -> Vec<u32> {
        self.chain.suffix(0)
    }
    pub fn state(&self) -> Hybrid {
        self.chain.state()
    }
    /// Read a verified prefix without rewinding a chain or allocating a page.
    /// Only a cut inside a page needs any recurrent steps.
    pub(crate) fn shared_prefix(&self, ids: &[u32]) -> (usize, Hybrid) {
        let n = self.chain.common_prefix(0, ids);
        if n == 0 {
            return (0, Hybrid::default());
        }
        let p = self
            .chain
            .rev()
            .find(|p| p.end.n - p.data.ids.len() < n)
            .expect("prefix within checkpoint");
        if n == p.end.n {
            return (n, p.end.state);
        }
        let base = p.end.n - p.data.ids.len();
        let mut state = p.prev.as_ref().map(|q| q.end.state).unwrap_or_default();
        for (i, &id) in p.data.ids[..n - base].iter().enumerate() {
            state.step(id, base + i);
        }
        (n, state)
    }
    pub fn draft_list(&self) -> &DraftList {
        &self.list
    }
    pub fn audit(&self, ids: &[u32]) -> Result<()> {
        self.chain.check(ids)
    }
    pub fn residency(&self) -> SessionResidency {
        self.chain.pool.residency(&[self]).unwrap()
    }
    pub(crate) fn pages(&self, mut f: impl FnMut(&[u32], &[u8])) {
        for p in self.chain.rev().collect::<Vec<_>>().into_iter().rev() {
            f(&p.data.ids, &p.data.kv);
        }
    }
}
struct Head {
    cp: Checkpoint,
    pending: Option<Pending>,
}
pub struct Session {
    head: Mutex<Head>,
    epoch: AtomicU64,
    closed: Arc<AtomicBool>,
}
/// An append, not a branch, is the only suffix-commit input.
pub struct Append {
    base: Checkpoint,
    ids: Vec<u32>,
}
impl Session {
    fn new(chain: Chain, ids: &[u32]) -> Self {
        // Every checkpoint can serve a copy call. Build the derived index on
        // creation/import, not at fork or on the first interactive toggle.
        let copy = Some(ContextCopy::new(ids));
        let closed = Arc::new(AtomicBool::new(false));
        let cp = Checkpoint {
            list: Arc::new(DraftList::new(ids)),
            copy: Arc::new(Mutex::new(copy)),
            chain,
            epoch: 0,
            closed: closed.clone(),
        };
        Self {
            head: Mutex::new(Head { cp, pending: None }),
            epoch: AtomicU64::new(0),
            closed,
        }
    }
    pub(crate) fn check(&self, cp: &Checkpoint) -> Result<()> {
        if !Arc::ptr_eq(&self.closed, &cp.closed) || self.closed.load(Acquire) {
            return Err("foreign or closed session");
        }
        if self.epoch.load(Acquire) != cp.epoch {
            return Err("stale epoch");
        }
        Ok(())
    }
    pub fn checkpoint(&self) -> Result<Checkpoint> {
        let h = self.head.lock().unwrap();
        self.check(&h.cp)?;
        Ok(h.cp.clone())
    }
    /// An opaque, already verified root pin is required. No hash-only fork API.
    pub fn fork(&self, base: &Checkpoint) -> Result<Branch> {
        let mut h = self.head.lock().unwrap();
        self.check(base)?;
        let prepared = h.pending.take().and_then(|job| job.ready());
        Ok(Branch {
            base: base.clone(),
            work: base.chain.clone(),
            prepared,
        })
    }
    /// For host-provided generation prompts, verify the *actual* canonical part.
    pub fn fork_prompt(
        &self,
        base: &Checkpoint,
        id: &CacheIdentity,
        prompt: &[u32],
    ) -> Result<(Branch, usize)> {
        if base.identity() != id
            || prompt.len() < base.len()
            || !base.chain.matches_suffix(0, &prompt[..base.len()])
        {
            return Err("prompt frontier");
        }
        let mut b = self.fork(base)?;
        let hit = b.prefill(&prompt[base.len()..])?;
        Ok((b, hit))
    }
    pub fn append(&self, base: &Checkpoint, ids: &[u32]) -> Result<Append> {
        self.check(base)?;
        Ok(Append {
            base: base.clone(),
            ids: ids.to_vec(),
        })
    }
    pub fn suffix_commit(&self, s: Append) -> Result<Checkpoint> {
        self.check(&s.base)?;
        let mut chain = s.base.chain.clone();
        chain.extend(&s.ids);
        self.publish(&s.base, chain, s.base.len(), &s.ids)
    }
    pub fn fold(&self, base: &Checkpoint, keep: usize, keyframe: &[u32]) -> Result<Checkpoint> {
        let ready = {
            let mut h = self.head.lock().unwrap();
            self.check(base)?;
            if keep > base.len() {
                return Err("invalid fold");
            }
            h.pending.take().and_then(Pending::ready)
        };
        if let Some((Purpose::Fold(cut), prepared)) = ready {
            if cut == keep && prepared.matches_suffix(keep, keyframe) {
                return self.publish(base, prepared, keep, keyframe);
            }
        }
        let mut chain = base.chain.clone();
        chain.rewind(keep, None)?;
        chain.extend(keyframe);
        self.publish(base, chain, keep, keyframe)
    }
    pub fn restore(&self, base: &Checkpoint, saved: &Checkpoint) -> Result<Checkpoint> {
        if !Arc::ptr_eq(&self.closed, &saved.closed) {
            return Err("foreign checkpoint");
        }
        self.publish(base, saved.chain.clone(), 0, &saved.ids())
    }
    fn publish(
        &self,
        base: &Checkpoint,
        chain: Chain,
        keep: usize,
        ids: &[u32],
    ) -> Result<Checkpoint> {
        let next = base.epoch.checked_add(1).ok_or("epoch overflow")?;
        self.check(base)?;
        let list = chain.draft_list((keep == base.len()).then_some(base));
        let mut h = self.head.lock().unwrap();
        if self.closed.load(Acquire) {
            return Err("session dropped");
        }
        self.epoch
            .compare_exchange(base.epoch, next, AcqRel, Acquire)
            .map_err(|_| "stale epoch")?;
        h.pending = None;
        // Move, don't clone, the trigram index. An older pinned branch can always
        // reconstruct its own verified index if this slot has already moved.
        let copy = base.copy.lock().unwrap().take().map(|mut c| {
            if keep < base.len() {
                c.truncate(keep);
            }
            c.extend(ids);
            c
        });
        h.cp = Checkpoint {
            epoch: next,
            closed: self.closed.clone(),
            list: Arc::new(list),
            copy: Arc::new(Mutex::new(copy)),
            chain,
        };
        Ok(h.cp.clone())
    }
    pub fn prepare(
        &self,
        base: &Checkpoint,
        board: Vec<u32>,
        policy: Background,
    ) -> Result<Prepare> {
        self.prepare_observed(base, board, policy, |_| {})
    }
    /// Per-token observer is for deterministic scheduling tests. Production prepare has none.
    pub fn prepare_observed(
        &self,
        base: &Checkpoint,
        board: Vec<u32>,
        policy: Background,
        observed: impl FnMut(usize) + Send + 'static,
    ) -> Result<Prepare> {
        self.start_prepare(base, Purpose::Board, board, policy, observed)
    }
    /// A state-only keyframe job cannot be attached as a board or vice versa.
    pub fn prepare_fold(
        &self,
        base: &Checkpoint,
        keep: usize,
        keyframe: Vec<u32>,
        policy: Background,
    ) -> Result<Prepare> {
        if keep > base.len() {
            return Err("invalid fold");
        }
        self.start_prepare(base, Purpose::Fold(keep), keyframe, policy, |_| {})
    }
    fn start_prepare(
        &self,
        base: &Checkpoint,
        purpose: Purpose,
        tokens: Vec<u32>,
        policy: Background,
        mut observed: impl FnMut(usize) + Send + 'static,
    ) -> Result<Prepare> {
        if policy.chunk == 0 {
            return Err("zero chunk");
        }
        let mut h = self.head.lock().unwrap();
        self.check(base)?;
        let mut c = base.chain.clone();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let task = thread::Builder::new()
            .name("room-prepare".into())
            .spawn(move || {
                if let Purpose::Fold(keep) = purpose {
                    if c.rewind(keep, Some(&stop)).is_err() {
                        return false;
                    }
                }
                let mut done = 0;
                for (i, chunk) in tokens.chunks(policy.chunk).enumerate() {
                    for &t in chunk {
                        if stop.load(Acquire) {
                            return false;
                        }
                        c.push(t, true);
                        done += 1;
                        observed(done);
                    }
                    if (i + 1) % usize::from(policy.priority.max(1)) == 0 {
                        thread::yield_now();
                    }
                }
                !stop.load(Acquire) && tx.send(c).is_ok()
            })
            .map_err(|_| "prepare thread")?;
        let rx = Arc::new(Mutex::new(rx));
        let handle = Prepare {
            cancel: cancel.clone(),
            task,
            rx: Arc::downgrade(&rx),
        };
        h.pending = Some(Pending {
            purpose,
            cancel,
            rx,
            taken: false,
        });
        Ok(handle)
    }
    /// Signal in-flight work immediately. As with any Arc, outstanding private
    /// pins keep pages alive until the last borrower releases them.
    pub fn close(&self) {
        let mut h = self.head.lock().unwrap();
        self.closed.store(true, Release);
        h.pending = None;
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Clone, Copy)]
pub struct Background {
    pub chunk: usize,
    /// Cooperative scheduling: yield every N chunks (0 also means every chunk).
    pub priority: u8,
}
#[derive(Clone, Copy)]
enum Purpose {
    Board,
    Fold(usize),
}
struct Pending {
    purpose: Purpose,
    cancel: Arc<AtomicBool>,
    rx: Arc<Mutex<mpsc::Receiver<Chain>>>,
    taken: bool,
}
impl Pending {
    fn ready(mut self) -> Option<(Purpose, Chain)> {
        if self.cancel.load(Acquire) {
            return None;
        }
        // A completed, non-cancelled send is the only possible attachment. If
        // still running, Drop signals stop and disconnects without joining.
        let chain = self.rx.lock().unwrap().try_recv().ok()?;
        self.taken = true;
        Some((self.purpose, chain))
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if !self.taken {
            self.cancel.store(true, Release);
        }
    }
}
pub struct Prepare {
    cancel: Arc<AtomicBool>,
    task: thread::JoinHandle<bool>,
    rx: std::sync::Weak<Mutex<mpsc::Receiver<Chain>>>,
}
impl Prepare {
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Release);
    }
    /// Wait for reclamation outside the interactive path. Drain even if the
    /// cancel signal raced the worker's last poll and it managed to enqueue.
    pub fn join(self) -> Result<bool> {
        let sent = self.task.join().map_err(|_| "prepare panic")?;
        if self.cancel.load(Acquire) {
            if let Some(rx) = self.rx.upgrade() {
                let _ = rx.lock().unwrap().try_recv();
            }
            return Ok(false);
        }
        Ok(sent)
    }
}

pub struct Branch {
    base: Checkpoint,
    work: Chain,
    prepared: Option<(Purpose, Chain)>,
}
impl Branch {
    pub fn cancelled(&self) -> bool {
        self.base.closed.load(Acquire)
    }
    pub fn checkpoint(&self) -> &Checkpoint {
        &self.base
    }
    pub fn len(&self) -> usize {
        self.work.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn ids(&self) -> Vec<u32> {
        self.work.suffix(0)
    }
    pub fn audit(&self, ids: &[u32]) -> Result<()> {
        self.work.check(ids)
    }
    pub fn state(&self) -> Hybrid {
        self.work.state()
    }
    pub fn draft_list(&self) -> DraftList {
        self.work.draft_list(Some(&self.base))
    }
    /// Compare only the fresh suffix: the root was pinned and epoch-checked at fork.
    /// Return the number of verified board tokens reused (never count a mismatch).
    pub fn prefill(&mut self, board: &[u32]) -> Result<usize> {
        if self.cancelled() {
            return Err("session dropped");
        }
        let mut hit = 0;
        if let Some((Purpose::Board, mut staged)) = self.prepared.take() {
            let n = self.base.len();
            hit = staged.common_prefix(n, board);
            if hit > 0 {
                staged.rewind(n + hit, None)?;
                self.work = staged;
            }
        }
        self.work.extend(&board[hit..]);
        Ok(hit)
    }
    pub fn discard(self) {}
    pub fn tentative(&mut self, ids: &[u32]) -> Result<Journal<'_>> {
        if self.cancelled() {
            return Err("session dropped");
        }
        self.prepared = None;
        let mut work = self.work.clone();
        let mut at = Vec::with_capacity(ids.len() + 1);
        at.push(work.cursor());
        for &id in ids {
            work.push(id, false);
            at.push(work.cursor());
        }
        Ok(Journal {
            branch: self,
            work,
            at,
        })
    }
    pub(crate) fn matcher(&self) -> ContextCopy {
        let mut c = self
            .base
            .copy
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| ContextCopy::new(&self.base.ids()));
        c.extend(&self.work.suffix(self.base.len()));
        c
    }
    pub(crate) fn recycle(&self, mut c: ContextCopy) {
        c.truncate(self.base.len());
        *self.base.copy.lock().unwrap() = Some(c);
    }
}
/// Rows 0..=W. Dropping without retain aborts the entire speculative window.
pub struct Journal<'a> {
    branch: &'a mut Branch,
    work: Chain,
    at: Vec<Cursor>,
}
impl Journal<'_> {
    pub fn state(&self, step: usize) -> Option<Hybrid> {
        self.at.get(step).map(|c| c.state)
    }
    pub fn retain(mut self, accepted: usize) -> Result<()> {
        let c = self.at.get(accepted).ok_or("invalid acceptance")?;
        if accepted == 0 {
            return Ok(());
        }
        if self.branch.cancelled() {
            return Err("session dropped");
        }
        while self.work.len() > c.n {
            let p = self.work.tip.as_mut().unwrap();
            let start = p.end.n - p.data.ids.len();
            if c.n <= start {
                self.work.pop();
                continue;
            }
            // Private since the first speculative write. Only lower the length; no KV move.
            let p = Arc::get_mut(p).unwrap();
            p.data.ids.truncate(c.n - start);
            p.data
                .kv
                .truncate((c.n - start) * p.id.cache_mode.kv_bytes());
            p.end = c.clone();
        }
        self.branch.work = self.work;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CacheMode, DraftKind};
    fn id() -> CacheIdentity {
        CacheIdentity::fixture(CacheMode::Fp16, DraftKind::NgramCopy)
    }
    #[test]
    fn only_root_refcount_changes_and_only_partial_tail_is_copied() -> Result<()> {
        for size in [16, 256] {
            for rem in [0, 1, size - 1] {
                let pool = Pool::new(size, 4)?;
                let ids: Vec<_> = (0..(size * 3 + rem) as u32).collect();
                let room = pool.create(id(), &ids)?;
                let cp = room.checkpoint()?;
                let top = cp.chain.tip.as_ref().unwrap();
                let older = top.prev.as_ref().unwrap();
                assert_eq!(Arc::strong_count(top), 2);
                assert_eq!(Arc::strong_count(older), 1);
                let before = pool.stats();
                let mut forks = (0..32)
                    .map(|_| room.fork(&cp))
                    .collect::<Result<Vec<_>>>()?;
                assert_eq!(Arc::strong_count(top), 66); // two root pins per branch (base and work)
                assert_eq!(Arc::strong_count(older), 1);
                assert_eq!(before, pool.stats());
                forks[0].prefill(&[54000])?;
                let written = forks[0].work.tip.as_ref().unwrap();
                let shared = if rem == 0 { top } else { older };
                assert!(Arc::ptr_eq(written.prev.as_ref().unwrap(), shared));
                assert_eq!(pool.stats().partial_copies, usize::from(rem != 0));
                assert_eq!(pool.stats().live_pages, before.live_pages + 1);
                assert!(forks[0].draft_list().contains(54000));
                assert!(!cp.draft_list().contains(54000));
                drop(forks);
                assert_eq!(Arc::strong_count(top), 2);
                cp.audit(&ids)?;
                let mut b = room.fork(&cp)?;
                b.prefill(&[0])?;
                assert_eq!(pool.stats().reused_pages, 1);
                drop((room, b, cp));
                assert_eq!(pool.stats().live_pages, 0);
                assert_eq!(pool.stats().retained_free_pages, 4);
            }
        }
        Ok(())
    }
    #[test]
    fn journal_all_cursors_across_pages_retain_exact_state_and_only_lower_kv_lengths() -> Result<()>
    {
        for size in [16, 256] {
            for mode in [CacheMode::Fp16, CacheMode::Q8_0] {
                let p = Pool::new(size, 32)?;
                let ids = vec![9; size - 3];
                let s = p.create(CacheIdentity::fixture(mode, DraftKind::Plain), &ids)?;
                let cp = s.checkpoint()?;
                let proposed: Vec<_> = (2..45).collect();
                for n in 0..=proposed.len() {
                    let mut branch = s.fork(&cp)?;
                    let window = branch.tentative(&proposed)?;
                    let mut correct = ids.clone();
                    correct.extend(&proposed[..n]);
                    assert_eq!(window.state(n), Some(Hybrid::from_ids(&correct)));
                    let page = window
                        .work
                        .rev()
                        .find(|p| p.end.n - p.data.ids.len() < correct.len())
                        .unwrap();
                    let kv_ptr = page.data.kv.as_ptr();
                    window.retain(n)?;
                    branch.audit(&correct)?;
                    if n > 0 {
                        assert_eq!(branch.work.tip.as_ref().unwrap().data.kv.as_ptr(), kv_ptr);
                    }
                    branch.prefill(&[60001])?;
                    correct.push(60001);
                    branch.audit(&correct)?;
                }
                let mut b = s.fork(&cp)?;
                drop(b.tentative(&proposed)?);
                assert!(b.tentative(&proposed)?.retain(44).is_err());
                b.audit(&ids)?;
                assert_eq!(p.stats().live_pages, 1);
            }
        }
        Ok(())
    }
    #[test]
    fn competing_commits_pin_old_generation_and_cannot_aba() -> Result<()> {
        let p = Pool::new(16, 8)?;
        let s = Arc::new(p.create(id(), &[1; 33])?);
        let zero = s.checkpoint()?;
        let guard = Arc::new(std::sync::Barrier::new(8));
        let mut jobs = Vec::new();
        for i in 0..8 {
            let stage = s.append(&zero, &[50000 + i])?;
            let room = s.clone();
            let start = guard.clone();
            jobs.push(thread::spawn(move || {
                start.wait();
                room.suffix_commit(stage)
            }));
        }
        let staged = s.append(&zero, &[0])?;
        assert_eq!(
            jobs.into_iter()
                .map(|j| j.join().unwrap())
                .filter(Result::is_ok)
                .count(),
            1
        );
        let one = s.checkpoint()?;
        assert_eq!(one.epoch(), 1);
        assert_eq!(one.draft_list().rare().len(), 1);
        let mut pinned = s.fork(&one)?;
        let two = s.restore(&one, &zero)?;
        assert_eq!(two.frontier(), zero.frontier());
        assert!(two.draft_list().rare().is_empty());
        assert!(s.suffix_commit(staged).is_err());
        assert!(s.fork(&zero).is_err());
        assert_eq!(pinned.state(), one.state());
        pinned.prefill(&[42])?;
        assert_eq!(s.checkpoint()?.epoch(), 2);
        assert_eq!(two.ids(), vec![1; 33]);
        drop(s);
        assert!(pinned.cancelled());
        assert!(pinned.prefill(&[9]).is_err());
        drop((one, two, zero, pinned));
        assert_eq!(p.stats().live_pages, 0);
        Ok(())
    }
    #[test]
    fn same_metadata_never_bypasses_tokens_or_lineage() -> Result<()> {
        assert!(Pool::new(32, 0).is_err());
        let p = Pool::new(16, 0)?;
        let ids = vec![4; 33];
        let a = p.create(id(), &ids)?;
        let cp = a.checkpoint()?;
        let donation = p.donate(&cp, 33)?;
        let b = p.adopt(&donation, &id(), &ids)?;
        assert!(b.fork(&cp).is_err());
        assert!(b.restore(&b.checkpoint()?, &cp).is_err());
        let mut bad = ids.clone();
        bad[3] = 1;
        assert!(p.adopt(&donation, &id(), &bad).is_err());
        assert!(a.fork_prompt(&cp, &id(), &bad).is_err());
        assert!(Pool::new(16, 0)?.adopt(&donation, &id(), &ids).is_err());
        let plain = CacheIdentity::fixture(CacheMode::Fp16, DraftKind::Plain);
        p.adopt(&donation, &plain, &ids)?;
        a.fork_prompt(&cp, &plain, &ids)?;
        for wrong in [
            CacheIdentity::fixture(CacheMode::Q8_0, DraftKind::NgramCopy),
            CacheIdentity::fixture(CacheMode::Fp16, DraftKind::Mtp),
        ] {
            assert!(p.adopt(&donation, &wrong, &ids).is_err());
            assert!(a.fork_prompt(&cp, &wrong, &ids).is_err());
        }
        let folded = b.fold(&b.checkpoint()?, 19, &[55555, 5])?;
        let mut expected = ids[..19].to_vec();
        expected.extend([55555, 5]);
        folded.audit(&expected)?;
        cp.audit(&ids)?;
        assert!(b.fold(&folded, 22, &[]).is_err());
        Ok(())
    }
    #[test]
    fn prepared_keyframe_cannot_cross_cut_board_or_token_frontier() -> Result<()> {
        let p = Pool::new(16, 2)?;
        let s = p.create(id(), &[11; 80])?;
        let cp = s.checkpoint()?;
        let policy = Background {
            chunk: 8,
            priority: 1,
        };
        let key = vec![44; 40];
        assert!(s.prepare_fold(&cp, 19, key.clone(), policy)?.join()?);
        assert_eq!(s.fork(&cp)?.prefill(&key)?, 0);
        assert!(s.prepare_fold(&cp, 19, key.clone(), policy)?.join()?);
        let mut other = key.clone();
        other[39] = 59;
        let next = s.fold(&cp, 19, &other)?;
        next.audit(&[vec![11; 19], other].concat())?;
        assert!(s.prepare_fold(&next, 19, key.clone(), policy)?.join()?);
        let cut = s.fold(&next, 17, &key)?;
        cut.audit(&[vec![11; 17], key.clone()].concat())?;
        assert!(s.prepare_fold(&cut, 11, key.clone(), policy)?.join()?);
        let before = p.stats();
        let ready = s.fold(&cut, 11, &key)?;
        assert_eq!(p.stats(), before);
        ready.audit(&[vec![11; 11], key].concat())?;
        Ok(())
    }

    #[test]
    fn prepared_lcp_is_exact_at_every_cut_and_stale_jobs_are_detached() -> Result<()> {
        let p = Pool::new(16, 4)?;
        let ids = vec![9; 29];
        let s = p.create(id(), &ids)?;
        let cp = s.checkpoint()?;
        let policy = Background {
            chunk: 15,
            priority: 1,
        };
        let board: Vec<_> = (0..36).collect();
        for hit in 0..=board.len() {
            assert!(s.prepare(&cp, board.clone(), policy)?.join()?);
            let mut prompt = ids.clone();
            prompt.extend(&board[..hit]);
            prompt.push(60000);
            let (b, n) = s.fork_prompt(&cp, &id(), &prompt)?;
            assert_eq!(n, hit);
            b.audit(&prompt)?;
            assert!(b.draft_list().contains(60000));
            assert!(!cp.draft_list().contains(60000));
            assert_eq!(b.matcher().len(), prompt.len());
            drop(b);
            assert_eq!(p.stats().live_pages, 2);
        }
        let (tx, rx) = mpsc::channel();
        let (go, pause) = mpsc::channel();
        let job = s.prepare_observed(&cp, board.clone(), policy, move |n| {
            if n == 18 {
                tx.send(()).unwrap();
                pause.recv().unwrap();
            }
        })?;
        rx.recv().unwrap();
        job.cancel_flag().store(true, Release);
        go.send(()).unwrap();
        assert!(!job.join()?);
        assert_eq!(p.stats().live_pages, 2);
        assert_eq!(s.fork(&cp)?.prefill(&board)?, 0);
        assert!(s.prepare(&cp, board.clone(), policy)?.join()?);
        let next = s.suffix_commit(s.append(&cp, &[77])?)?;
        assert_eq!(s.fork(&next)?.prefill(&board)?, 0);
        Ok(())
    }
}
