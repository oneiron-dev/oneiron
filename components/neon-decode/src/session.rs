//! Canonical checkpoints are not generated branches. A caller appends the
//! canonical transcript, commits and publishes, then exports. Import stages
//! a successor, never publishes bytes just because an FD arrived.
use crate::{backend::{Budget, DecodeBackend, Reservation, PAGE}, exact_memory::Params,
            exact_memory_wire::{SessionBinding, BINDING}, frame, hex, nonce,
            prompt::Prompt, sha256, snapshot::{self, Tensor}, Result};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::{Arc,Condvar,Mutex,OnceLock,atomic::{AtomicBool,Ordering}}};

pub const OPS: [&str; 9] = ["session.create", "session.fork", "session.generate", "session.append",
    "session.suffix_commit", "session.checkpoint", "session.drop", "session.export", "session.import"];

pub fn compatibility<B: DecodeBackend>(id: &Value, device: &B) -> Value {
    let mut c = id.clone(); // deliberately no epoch, PID or physical page addresses
    c["worker_kind"] = json!("neon-decode");
    c["state_kinds"] = json!(device.state_kinds());
    c["kv"] = json!({"page_tokens":PAGE});
    c
}

fn number(v: &Value) -> Result<u64> { v.as_u64().ok_or_else(|| "invalid_request".into()) }
fn field(v: &Value, size: usize) -> Result<&str> {
    v.as_str().filter(|s| hex(s,size)).ok_or_else(|| "invalid_request".into())
}
fn exact(r: &Value) -> Result<usize> {
    if r.as_object().map(|m| m.len()) != Some(4) || r.get("parent").is_none()
        || r.get("head").is_none() || !(r["head"].is_null() || r["head"].is_string()) {
        return Err("invalid_request".into());
    }
    field(&r["digest"],64)?;
    if !r["parent"].is_null() { field(&r["parent"],64)?; }
    let n = usize::try_from(number(&r["frontier_tokens"])?) .map_err(|_| "invalid_request")?;
    if n == 0 { return Err("invalid_request".into()); }
    Ok(n)
}

// House anchor.py hashes i64 LE, distinct from both the snapshot and prompt SHA-256.
pub fn token_digest(ids: &[u32]) -> String {
    let mut h = blake2b_simd::Params::new().hash_length(32).personal(b"oneiron.ckpt.v1").to_state();
    for id in ids { h.update(&i64::from(*id).to_le_bytes()); }
    h.finalize().to_hex().to_string()
}

fn meta(checkpoint: &Value, n: usize) -> Value {
    json!({"checkpoint":checkpoint,"token_count":n,
        "kv":{"pages":n.div_ceil(PAGE),"last_page_tokens":1+(n-1)%PAGE},"state":{"position":n}})
}

struct Point<C> { ids: Vec<u32>, cache: C, checkpoint: Value, exported: OnceLock<Arc<Vec<u8>>>, _charge: Reservation }
impl<C> Point<C> {
    fn export<B: DecodeBackend<Cache=C>>(&self, b: &B, compat: &Value) -> Result<Arc<Vec<u8>>> {
        if let Some(bytes) = self.exported.get() { return Ok(bytes.clone()); }
        let mut tensors = b.tensors(&self.cache);
        tensors.push(Tensor { name:"tokens".into(), dtype:"int64".into(), shape:vec![self.ids.len()],
            data:self.ids.iter().flat_map(|id| i64::from(*id).to_le_bytes()).collect() });
        let bytes = snapshot::encode(compat, &meta(&self.checkpoint, self.ids.len()), &tensors, b.extra_dtypes())?;
        Ok(self.exported.get_or_init(|| Arc::new(bytes)).clone())
    }

    fn import<B: DecodeBackend<Cache=C>>(b: &B, compat: &Value, reference: &Value,
                                         data: &[u8], charge: Reservation) -> Result<Self> {
        let n = exact(reference)?;
        let (header, mut tensors) = snapshot::decode(data, compat, b.extra_dtypes())?;
        if header != meta(reference,n) { return Err("wrong checkpoint metadata".into()); }
        let i = tensors.iter().position(|t| t.name == "tokens").ok_or("tokens missing")?;
        let t = tensors.remove(i);
        if t.dtype != "int64" || t.shape != [n] { return Err("wrong token layout".into()); }
        let ids = t.data.chunks_exact(8).map(|s| {
            u32::try_from(i64::from_le_bytes(s.try_into().unwrap())).map_err(|_| "bad token")
        }).collect::<std::result::Result<Vec<_>, _>>()?;
        if reference["digest"] != token_digest(&ids) { return Err("token digest".into()); }
        let cache = b.restore(&ids, &tensors)?;
        Ok(Self { ids, cache, checkpoint:reference.clone(), exported:OnceLock::new(), _charge:charge })
    }
}

// Pins survive publication of a successor. Drop requests cancel all branches
// and wait outside the registry mutex for their caches to be released.
#[derive(Default)]
struct Jobs { active: Mutex<usize>, drained: Condvar, cancelled: AtomicBool }

pub struct Branch<C> { jobs: Arc<Jobs>, base: Option<Arc<Point<C>>> }
impl<C: Clone + Default> Branch<C> {
    pub fn cancelled(&self) -> bool { self.jobs.cancelled.load(Ordering::Acquire) }
    pub fn attach(&self, ids: &[u32]) -> (C,usize) {
        if let Some(p) = &self.base {
            if ids.starts_with(&p.ids) { return (p.cache.clone(),p.ids.len()); }
        }
        (C::default(),0)
    }
}
impl<C> Drop for Branch<C> {
    fn drop(&mut self) {
        self.base = None;
        let mut n = self.jobs.active.lock().unwrap();
        *n -= 1;
        if *n==0 { self.jobs.drained.notify_all(); }
    }
}

#[derive(Clone)]
pub struct Reply { pub body: Value, pub bytes: Option<Arc<Vec<u8>>>, releasing: Option<Arc<Jobs>> }
impl Reply {
    fn plain(body: Value) -> Self { Self { body, bytes: None, releasing:None } }
    fn releasing(jobs: Arc<Jobs>) -> Self {
        jobs.cancelled.store(true,Ordering::Release);
        Self { body:json!({"released":true}), bytes:None, releasing:Some(jobs) }
    }
    pub fn wait_for_release(&self) {
        if let Some(jobs) = &self.releasing {
            let mut n = jobs.active.lock().unwrap();
            while *n>0 { n = jobs.drained.wait(n).unwrap(); }
        }
    }
}

struct Stage { ids: Vec<u32>, head: Value, charge: Reservation }
struct Session<C> {
    binding: String,
    creation: u64,
    generation: u64,
    staged: Option<Stage>,
    jobs: Arc<Jobs>,
    published: Option<Arc<Point<C>>>,
    successor: Option<Point<C>>,
    branch: Option<(String,usize)>,
    answers: HashMap<u64,(u64,String,Reply)>,
    /// The vault binding of a session opened with `vault_index` (device mode only).
    memory: Option<SessionBinding>,
}
impl<C> Session<C> {
    fn opened(&self, key: &str) -> Value {
        let mut reply = json!({"handle":key,"generation":self.generation});
        if let Some(memory) = &self.memory { reply[BINDING] = memory.opened().clone(); }
        reply
    }
}

pub struct Sessions<C> {
    open: HashMap<String,Session<C>>,
    dropped: HashMap<String,(String,u64,Arc<Jobs>)>,
    budget: Arc<Budget>,
    compat: Value,
}

fn lcp(x: &[u32], y: &[u32]) -> usize { x.iter().zip(y).take_while(|(a,b)| a==b).count() }
fn differential(prompt: &Prompt, chat: &Value, canonical: usize, generating: bool) -> Result<(Vec<u32>,usize)> {
    let (_, ids) = prompt.prepare(chat, &json!({}), generating)?;
    let mut probe = chat.clone();
    let messages = probe["messages"].as_array_mut().ok_or("invalid_input")?;
    if canonical > messages.len() { return Err("invalid_request".into()); }
    messages.truncate(canonical);
    messages.push(json!({"role":"user","content":"oneiron session probe"}));
    let (_, next) = prompt.prepare(&probe, &json!({}), true)?;
    let cap = lcp(&ids,&next);
    Ok((ids,cap))
}

impl<C: Clone + Default> Sessions<C> {
    pub fn new(budget: Arc<Budget>, compat: Value) -> Self {
        Self { budget, compat, open:HashMap::new(), dropped:HashMap::new() }
    }
    pub fn count(&self) -> usize { self.open.len() }
    /// Cancels and drops every open session, returning release handles to wait on
    /// outside the session registry mutex.
    pub fn drop_all(&mut self) -> Vec<Reply> {
        let mut releases = Vec::with_capacity(self.open.len());
        for (_, session) in self.open.drain() {
            releases.push(Reply::releasing(session.jobs));
        }
        releases
    }
    /// `session.create` with a vault binding the caller has opened. A retry of the same `binding` and
    /// `op_id` answers the session it created, and `memory` is dropped.
    pub fn create_bound(&mut self, body: &Value, memory: SessionBinding) -> Result<Reply> {
        let binding = field(&body["binding"],64)?;
        let id = number(&body["op_id"])?;
        if let Some((key,s)) = self.open.iter().find(|(_,s)| s.binding == binding && s.creation == id) {
            return Ok(Reply::plain(s.opened(key)));
        }
        let key = nonce()?;
        let session = Session { binding:binding.into(), creation:id, generation:0, jobs:Arc::new(Jobs::default()),
            published:None, successor:None, staged:None, branch:None, answers:HashMap::new(), memory:Some(memory) };
        let reply = session.opened(&key);
        self.open.insert(key, session);
        Ok(Reply::plain(reply))
    }

    /// The vault binding of the session a `session.generate` names, checked as [`Sessions::claim`] checks
    /// it, without claiming its branch; `None` for a session opened without one.
    pub fn binding_of(&self, fieldset: &Value) -> Result<Option<&SessionBinding>> {
        let handle = field(&fieldset["handle"],32)?;
        let binding = field(&fieldset["binding"],64)?;
        let s = self.open.get(handle).ok_or("unknown_session")?;
        if s.binding != binding { return Err("binding_mismatch".into()); }
        Ok(s.memory.as_ref())
    }

    /// The vault binding of the session `body` names (`handle`, `binding`), to change it.
    pub fn binding_mut(&mut self, body: &Value) -> Option<&mut SessionBinding> {
        let handle = body["handle"].as_str()?;
        let s = self.open.get_mut(handle).filter(|s| s.binding == body["binding"])?;
        s.memory.as_mut()
    }

    /// Binds a session opened without a binding (`session.import` with `vault_index`); a session that holds
    /// one keeps it.
    pub fn bind(&mut self, body: &Value, memory: SessionBinding) {
        let s = body["handle"].as_str().and_then(|h| self.open.get_mut(h)).filter(|s| s.binding == body["binding"]);
        if let Some(s) = s {
            s.memory.get_or_insert(memory);
        }
    }

    /// Keeps the params a round of the session ran with (a `session.generate`'s update).
    pub fn set_binding_params(&mut self, fieldset: &Value, params: Params) {
        let memory = fieldset["handle"].as_str().and_then(|h| self.open.get_mut(h)).and_then(|s| s.memory.as_mut());
        if let Some(memory) = memory { memory.set_params(params); }
    }

    /// A branch can attach only to the complete recurrent frontier and only
    /// after checking the *actual* generation prompt, not just the fork input.
    pub fn claim(&mut self, fieldset: &Value) -> Result<Branch<C>> {
        let handle = field(&fieldset["handle"],32)?;
        let binding = field(&fieldset["binding"],64)?;
        let branch = field(&fieldset["branch"],32)?;
        number(&fieldset["op_id"])?;
        let s = self.open.get_mut(handle).ok_or("unknown_session")?;
        if s.binding != binding { return Err("binding_mismatch".into()); }
        let (key, cap) = s.branch.as_ref().ok_or("unknown_session")?;
        if key != branch { return Err("unknown_session".into()); }
        let cap = *cap;
        s.branch = None;
        if let Some(memory) = s.memory.as_mut() { memory.end_branch(); }
        let base = s.published.as_ref().filter(|p| p.ids.len()==cap).cloned();
        *s.jobs.active.lock().unwrap() += 1;
        Ok(Branch { jobs:s.jobs.clone(), base })
    }

    pub fn op<B: DecodeBackend<Cache=C>>(&mut self, b: &B, prompt: &Prompt, op: &str,
                         body: &Value, chat: &Value, data: &[u8]) -> Result<Reply> {
        let binding = field(&body["binding"],64)?;
        let id = number(&body["op_id"])?;
        if op == "session.create" {
            if let Some((key,s)) = self.open.iter().find(|(_,s)| s.binding == binding && s.creation == id) {
                return Ok(Reply::plain(s.opened(key)));
            }
            let key = nonce()?;
            self.open.insert(key.clone(), Session { binding:binding.into(), creation:id, generation:0,
                jobs:Arc::new(Jobs::default()), published:None, successor:None, staged:None, branch:None, answers:HashMap::new(),
                memory:None });
            return Ok(Reply::plain(json!({"handle":key,"generation":0})));
        }
        let handle = field(&body["handle"],32)?;
        if op == "session.drop" {
            if let Some((k,n,jobs)) = self.dropped.get(handle) {
                if k==binding && *n==id { return Ok(Reply::releasing(jobs.clone())); }
                return Err("unknown_session".into());
            }
        }
        let s = self.open.get_mut(handle).ok_or("unknown_session")?;
        if s.binding != binding { return Err("binding_mismatch".into()); }
        if op == "session.drop" {
            let jobs = s.jobs.clone();
            self.open.remove(handle);
            self.dropped.insert(handle.into(),(binding.into(),id,jobs.clone()));
            return Ok(Reply::releasing(jobs));
        }
        let generation = number(&body["generation"])?;
        if let Some((g,prev,reply)) = s.answers.get(&id) {
            if prev != op || *g != generation { return Err("invalid_request".into()); }
            if op == "session.export" && reply.body["checkpoint"] != body["checkpoint"] {
                return Err("stale_generation".into());
            }
            if op == "session.import" && (reply.body["staged"] != body["checkpoint"]
                || reply.body["imported_bytes"] != body["snapshot_bytes"]
                || reply.body["snapshot_sha256"] != body["snapshot_sha256"]
                || body["snapshot_sha256"] != sha256(data)) { return Err("invalid_input".into()); }
            return Ok(reply.clone());
        }
        if generation != s.generation { return Err("stale_generation".into()); }
        let current = s.published.as_ref();
        let residency = json!({"resident":true});
        let mut bytes = None;
        let answer = match op {
            "session.fork" | "session.append" => {
                let fork = op == "session.fork";
                let expected = &body[if fork { "expected" } else { "base" }];
                if !match current {
                    None => expected.is_null(),
                    Some(p) => expected["digest"] == p.checkpoint["digest"] && expected["head"] == p.checkpoint["head"],
                } { return Err("stale_generation".into()); }
                let canonical = if fork { usize::try_from(number(&body["canonical_messages"])?)
                    .map_err(|_| "invalid_request")? } else { chat["messages"].as_array().ok_or("invalid_input")?.len() };
                let (mut ids, cap) = differential(prompt, chat, canonical, fork)?;
                let common = current.map_or(0, |p| lcp(&ids[..cap],&p.ids));
                if fork {
                    let key = nonce()?;
                    let attached = current.map_or(0, |p| if p.ids.len()==common { common } else { 0 });
                    s.branch = Some((key.clone(), attached));
                    json!({"branch":key,"frontier_tokens":attached,"canonical_lcp_tokens":common,"residency":residency})
                } else {
                    if !body["head"].is_null() && !body["head"].is_string() { return Err("invalid_request".into()); }
                    ids.truncate(cap);
                    s.staged = Some(Stage { ids, head:body["head"].clone(), charge:self.budget.reserve(cap)? });
                    s.successor = None;
                    json!({"staged_tokens":cap,"lcp_tokens":common})
                }
            }
            "session.suffix_commit" => {
                let stage = s.staged.as_ref().filter(|t| !t.ids.is_empty()).ok_or("stale_generation")?;
                let (mut cache, n) = current.filter(|p| stage.ids.starts_with(&p.ids))
                    .map_or_else(|| (C::default(),0), |p| (p.cache.clone(),p.ids.len()));
                b.ingest(&mut cache, &stage.ids[n..])?;
                let stage = s.staged.take().unwrap();
                let point = json!({"head":stage.head,"digest":token_digest(&stage.ids),
                    "frontier_tokens":stage.ids.len(),"parent":current.map(|p| &p.checkpoint["digest"])});
                let computed = stage.ids.len()-n;
                s.successor = Some(Point { ids:stage.ids, cache, checkpoint:point.clone(), exported:OnceLock::new(), _charge:stage.charge });
                json!({"staged":point,"computed_tokens":computed})
            }
            "session.checkpoint" => {
                let staged = field(&body["staged"],64)?;
                let publish = body["publish"].as_bool().ok_or("invalid_request")?;
                let matched = s.successor.as_ref().is_some_and(|p| p.checkpoint["digest"] == staged);
                if matched && publish {
                    s.published = s.successor.take().map(Arc::new);
                    s.generation += 1;
                    s.branch = None;
                    if let Some(memory) = s.memory.as_mut() { memory.end_branch(); }
                    s.answers.retain(|_,(g,_,_)| *g >= generation);
                } else if matched { s.successor = None; }
                json!({"ready":matched && publish,"checkpoint":s.published.as_ref().map(|p| &p.checkpoint),
                       "generation":s.generation,"residency":residency})
            }
            "session.export" => {
                exact(&body["checkpoint"])?;
                let p = current.filter(|p| p.checkpoint==body["checkpoint"]).ok_or("stale_generation")?;
                let payload = p.export(b,&self.compat).map_err(|_| "snapshot_incompatible")?;
                let size = payload.len();
                let hash = sha256(&payload);
                bytes = Some(payload);
                json!({"checkpoint":p.checkpoint,"snapshot_bytes":size,"snapshot_sha256":hash,
                       "output":frame::region(0,size as u64,frame::SNAPSHOT_V1),"residency":residency})
            }
            "session.import" => {
                if current.is_some() || s.staged.is_some() || s.successor.is_some() || s.branch.is_some() {
                    return Err("stale_generation".into());
                }
                let n = exact(&body["checkpoint"])?;
                let hash = field(&body["snapshot_sha256"],64)?;
                if number(&body["snapshot_bytes"])? != data.len() as u64 || sha256(data) != hash {
                    return Err("invalid_input".into());
                }
                let charge = self.budget.reserve(n)?;
                let point = Point::import(b,&self.compat,&body["checkpoint"],data,charge)
                    .map_err(|_| "snapshot_incompatible")?;
                s.successor = Some(point);
                json!({"staged":body["checkpoint"],"imported_bytes":data.len(),
                       "snapshot_sha256":hash,"residency":residency})
            }
            _ => return Err("unknown_op".into()),
        };
        let reply = Reply { body:answer, bytes, releasing:None };
        s.answers.insert(id,(generation,op.into(),reply.clone()));
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn anchor_and_prompt_are_distinct_domains() {
        assert_eq!(super::token_digest(&[1,2]), "c2b44383cec699edd28c386513d5bc168aa31dbeaf51a256a8d0d8134e3d7ed7");
        assert_eq!(crate::ids_sha256(&[1,2]), "34fb5c825de7ca4aea6e712f19d439c1da0c92c37b423936c5f618545ca4fa1f");
    }
}
