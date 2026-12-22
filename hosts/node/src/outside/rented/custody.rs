//! The private record outlives the authorization slot and the provider session.
//! An intent spends the request before the effect leaves. Only its confirmation
//! answers a receipt. Neither one is a receipt for bytes committed at home.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize)]
struct Intent {
    payload: BlobHash,
    confirmed: bool,
}

type EffectKey = (String, Id, u16);

fn effect_key(op: &str, request: &WireRequest) -> EffectKey {
    (op.into(), request.act, request.number)
}

#[derive(Serialize, Deserialize)]
pub(super) struct Journal {
    pub(super) assignment: Assignment,
    released: u64,
    declared: BTreeSet<String>,
    effects: BTreeMap<EffectKey, Intent>,
    stopping: bool,
    end: Option<Exit>,
    staged: BTreeMap<String, Vec<Chunk>>,
    verified: BTreeMap<String, Vec<u8>>,
    proofs: BTreeMap<String, Id>,
}

fn plain_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', ':', '\0'])
}

impl Journal {
    fn save(&self, home: &dyn Custody) {
        home.save(&encode(self));
    }

    fn prepare(&mut self, home: &dyn Custody, op: &str, request: &WireRequest) {
        self.effects.insert(
            effect_key(op, request),
            Intent {
                payload: BlobHash::of(&request.payload),
                confirmed: false,
            },
        );
        self.save(home);
    }

    fn confirm(&mut self, home: &dyn Custody, op: &str, request: &WireRequest) -> Option<Vec<u8>> {
        self.effects.get_mut(&effect_key(op, request))?.confirmed = true;
        self.save(home);
        Some(encode(&self.state()))
    }

    pub(super) fn confirmed(&self, op: &str, request: &WireRequest) -> bool {
        self.effects
            .get(&effect_key(op, request))
            .is_some_and(|i| i.confirmed)
    }

    fn replay(&self, op: &str, request: &WireRequest) -> Option<Vec<u8>> {
        let intent = self.effects.get(&effect_key(op, request))?;
        if intent.payload != BlobHash::of(&request.payload) {
            return None;
        }
        Some(encode(&if intent.confirmed {
            self.state()
        } else {
            ScopeState::CannotTell
        }))
    }

    pub(super) fn forgotten(&self) -> bool {
        self.effects.keys().any(|(op, _, _)| op == "forget")
    }

    pub(super) fn state(&self) -> ScopeState<'_> {
        if let Some(exit) = &self.end {
            let end = End {
                cause: &exit.cause,
                occupied_ms: exit.at.saturating_sub(self.released),
                exit: exit.code,
                checkpoint: None,
            };
            let outputs = exit
                .outputs
                .iter()
                .map(|o| ScopeOutput {
                    name: &o.name,
                    hash: o.hash,
                    bytes: o.bytes,
                })
                .collect();
            return ScopeState::Ended { end, outputs };
        }
        if self.stopping {
            return ScopeState::Stopping;
        }
        let a = &self.assignment;
        if !self.effects[&("launch".into(), a.act, a.number)].confirmed {
            return ScopeState::CannotTell;
        }
        ScopeState::Running {
            cutoff_at: Some(Moment(a.until)),
        }
    }

    fn manifest(&self) -> Option<&[Object]> {
        let outputs = &self.end.as_ref()?.outputs;
        let mut seen = BTreeSet::new();
        outputs
            .iter()
            .all(|o| !o.link && self.declared.contains(&o.name) && seen.insert(&o.name))
            .then_some(outputs)
    }

    fn object(&self, name: &str) -> Option<&Object> {
        self.manifest()?.iter().find(|o| o.name == name)
    }

    fn all_home(&self) -> bool {
        self.manifest().is_some() && self.declared.iter().all(|n| self.proofs.contains_key(n))
    }

    fn disposable(&self, now: u64) -> bool {
        self.assignment.disposable
            && now >= self.assignment.until
            && self.end.as_ref().is_some_and(|e| e.stream_complete)
            && self.manifest().is_some()
    }
}

impl RentedScope {
    // A missing record is vacant; a record we cannot read or which belongs to
    // another key or signer must never offer a fresh launch.
    pub(super) fn load(&self) -> Option<Option<Journal>> {
        let Some(bytes) = self.home.load() else {
            return Some(None);
        };
        let job: Journal = decode(&bytes)?;
        let a = &job.assignment;
        if a.asset.key != self.key
            || a.machine != self.home.signer().public().id()
            || !job
                .effects
                .contains_key(&("launch".into(), a.act, a.number))
        {
            return None;
        }
        Some(Some(job))
    }

    pub(super) fn authorized(&self) -> Option<Assignment> {
        let (a, signature) = self.home.assignment()?;
        let signer = self.home.signer();
        let issuer = self.home.issuer();
        if a.asset.key != self.key
            || signer.purpose() != OBSERVE
            || signer.public() == issuer
            || a.machine != signer.public().id()
            || !core_secret::verify(&issuer, AUTHORIZE, &encode(&a), &signature)
        {
            return None;
        }
        let ready = self.provider.ready()?;
        if ready.asset != a.asset
            || ready.device != a.device
            || ready.generation != a.generation
            || ready.cutoff == 0
            || ready.cutoff > a.until
            || !ready.tree_kill
            || !ready.empty_proof
            || !ready.isolated
        {
            return None;
        }
        (!self.must_stop(&a)).then_some(a)
    }

    fn must_stop(&self, a: &Assignment) -> bool {
        self.home.paused() || self.home.revoked() || self.home.now() >= a.until
    }

    pub(super) fn launch(
        &self,
        job: Option<Journal>,
        request: &WireRequest,
        launch: ScopeLaunch,
    ) -> Option<Vec<u8>> {
        if let Some(job) = job {
            return job.replay("launch", request);
        }
        let a = self.authorized()?;
        if a.act != request.act
            || a.number != request.number
            || a.pin != BlobHash::of(&request.payload)
        {
            return None;
        }
        if !launch.devices.is_empty()
            && launch.devices.as_slice() != std::slice::from_ref(&a.device)
        {
            return None;
        }
        let mut declared = BTreeSet::new();
        for name in launch.outputs {
            if !plain_name(&name) || !declared.insert(name) {
                return None;
            }
        }
        let home = self.home.as_ref();
        if !home.public_input(&request.payload) {
            return None;
        }
        let released = home.now();
        if released >= a.until || home.paused() || home.revoked() {
            return None;
        }
        let mut job = Journal {
            assignment: a,
            released,
            declared,
            effects: BTreeMap::new(),
            stopping: false,
            end: None,
            staged: BTreeMap::new(),
            verified: BTreeMap::new(),
            proofs: BTreeMap::new(),
        };
        job.prepare(home, "launch", request);
        self.provider.start(
            &job.assignment.asset,
            &request.payload,
            job.assignment.until,
        );
        job.confirm(home, "launch", request)
    }

    fn stop(&self, job: &mut Journal) {
        if job.stopping || job.end.is_some() {
            return;
        }
        job.stopping = true;
        job.save(self.home.as_ref());
        self.provider.stop(&job.assignment.asset);
        job.end = self.provider.end();
        job.save(self.home.as_ref());
    }

    // A force passes a stop that is under way: every new request for one reaches the provider until the job ended.
    fn kill(&self, job: &mut Journal) {
        if job.end.is_some() {
            return;
        }
        job.stopping = true;
        job.save(self.home.as_ref());
        self.provider.kill(&job.assignment.asset);
        job.end = self.provider.end();
        job.save(self.home.as_ref());
    }

    pub(super) fn refresh(&self, job: &mut Journal) {
        if job.end.is_some() {
            return;
        }
        if let Some(exit) = self.provider.end() {
            job.end = Some(exit);
            job.save(self.home.as_ref());
        } else if self.must_stop(&job.assignment) {
            self.stop(job);
        }
    }

    pub fn tick(&self) {
        let Ok(_guard) = self.access.lock() else {
            return;
        };
        if let Some(Some(mut job)) = self.load() {
            self.refresh(&mut job);
        }
    }

    pub(super) fn effect(
        &self,
        mut job: Journal,
        op: &str,
        request: &WireRequest,
    ) -> Option<Vec<u8>> {
        if job.effects.contains_key(&effect_key(op, request)) {
            return job.replay(op, request);
        }
        self.refresh(&mut job);
        let home = self.home.as_ref();
        match op {
            "signal" if matches!(job.state(), ScopeState::Running { .. }) => {
                job.prepare(home, op, request);
                self.provider
                    .signal(&job.assignment.asset, &request.payload);
            }
            "stop" => {
                job.prepare(home, op, request);
                match super::stop_of(&request.payload)? {
                    (_, true) => self.kill(&mut job),
                    (_, false) => self.stop(&mut job),
                }
            }
            "forget" if job.all_home() => {
                job.staged.clear();
                job.verified.clear();
                job.prepare(home, op, request);
            }
            _ => return None,
        }
        job.confirm(home, op, request)
    }

    pub fn observation(&self) -> Option<(Observation, Signature)> {
        let _guard = self.access.lock().ok()?;
        let job = self.load()??;
        let end = job.end.as_ref()?;
        let loss = !end.stream_complete;
        let success =
            !loss && end.code == Some(0) && end.cause == Name::new("gpu.exited") && job.all_home();
        let evidence = Observation {
            assignment: job.assignment,
            released: job.released,
            end: job.end?,
            loss,
            success,
            proofs: job.proofs.into_iter().collect(),
        };
        let signer = self.home.signer();
        if signer.purpose() != OBSERVE {
            return None;
        }
        let signature = signer.sign(&encode(&evidence));
        Some((evidence, signature))
    }
}

// Only allocate for bytes actually received. Ranges may arrive out of order;
// adjacent chunks coalesce and overlapping reads must agree byte for byte.
#[derive(Serialize, Deserialize)]
struct Chunk {
    from: u64,
    data: Vec<u8>,
}

fn insert(parts: &mut Vec<Chunk>, chunk: Chunk) -> bool {
    parts.push(chunk);
    parts.sort_by_key(|part| part.from);
    let sorted = std::mem::take(parts);
    for part in sorted {
        let Some(last) = parts.last_mut() else {
            parts.push(part);
            continue;
        };
        let offset = part.from - last.from;
        if offset > last.data.len() as u64 {
            parts.push(part);
            continue;
        }
        let overlap = (last.data.len() - offset as usize).min(part.data.len());
        if !last.data[offset as usize..].starts_with(&part.data[..overlap]) {
            return false;
        }
        last.data.extend_from_slice(&part.data[overlap..]);
    }
    true
}

impl RentedScope {
    pub(super) fn output(&self, mut job: Journal, ask: ScopeOutputAsk) -> Option<Vec<u8>> {
        self.refresh(&mut job);
        let object = job.object(&ask.name)?.clone();
        let to = ask.from.checked_add(ask.len)?;
        if job.forgotten() || to > object.bytes {
            return None;
        }
        if let Some(bytes) = job.verified.get(&ask.name) {
            return Some(bytes[ask.from as usize..to as usize].to_vec());
        }
        let data = self.provider.range(&ask.name, ask.from, ask.len)?;
        if data.len() as u64 != ask.len {
            return None;
        }
        let mut parts = job.staged.remove(&ask.name).unwrap_or_default();
        let home = self.home.as_ref();
        if !insert(
            &mut parts,
            Chunk {
                from: ask.from,
                data: data.clone(),
            },
        ) {
            job.save(home);
            return None;
        }
        if parts.len() == 1 && parts[0].data.len() as u64 == object.bytes {
            let whole = parts.pop()?.data;
            if BlobHash::of(&whole) != object.hash || !home.scan(&ask.name, &whole) {
                job.save(home);
                return None;
            }
            job.verified.insert(ask.name, whole);
        } else {
            job.staged.insert(ask.name, parts);
        }
        job.save(home);
        Some(data)
    }

    pub fn acknowledge(&self, name: &str, receipt: Id) -> bool {
        let Ok(_guard) = self.access.lock() else {
            return false;
        };
        let Some(Some(mut job)) = self.load() else {
            return false;
        };
        let Some(object) = job.object(name) else {
            return false;
        };
        if let Some(previous) = job.proofs.get(name) {
            return *previous == receipt;
        }
        if !job.verified.contains_key(name) || !self.home.committed(self.key, object, receipt) {
            return false;
        }
        job.proofs.insert(name.into(), receipt);
        job.save(self.home.as_ref());
        true
    }

    pub fn down(&self) -> bool {
        let Ok(_guard) = self.access.lock() else {
            return false;
        };
        let Some(Some(mut job)) = self.load() else {
            return false;
        };
        self.refresh(&mut job);
        if !job.all_home() && !job.disposable(self.home.now()) {
            return false;
        }
        let inventory = self.provider.inventory();
        let asset = &job.assignment.asset;
        if !inventory.complete || inventory.assets.iter().any(|other| asset.collides(other)) {
            return false;
        }
        if !inventory.assets.contains(asset) {
            return inventory.linked.is_empty();
        }
        if inventory.resolved {
            // Neither reply establishes absence. The next down starts from a
            // fresh inventory, even after a crash or an unconfirmed delete.
            self.provider.delete(asset, &inventory.linked);
        }
        false
    }
}

impl Asset {
    fn collides(&self, other: &Self) -> bool {
        self != other
            && (self.account == other.account
                || self.key == other.key
                || self.label == other.label
                || self.resource == other.resource
                || self.box_id == other.box_id)
    }
}
