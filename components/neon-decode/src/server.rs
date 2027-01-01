//! Single-model worker. Device slots use the same peer and generation paths.
mod generation;
mod peer;

#[cfg(feature = "keepsake")]
pub(crate) use generation::TextRequest;
pub(crate) use generation::{ChatModel, ChatRequest};
pub(crate) use peer::{Mode, Peer};

use crate::{
    backend::{Budget, DecodeBackend, PAGE},
    eval, exact_memory_wire,
    frame::{self, Frame, CHAT_JSON, EVAL_JSON, SNAPSHOT_V1},
    identity, nonce,
    prompt::{Config, Prompt},
    schedule::Work,
    session::{self, Sessions},
    transport, Result,
};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::Instant,
};

struct Chat<B: DecodeBackend> {
    device: B,
    prompt: Prompt,
    sessions: Mutex<Sessions<B::Cache>>,
}

enum Pipeline<B: DecodeBackend> {
    Chat(Chat<B>),
    #[cfg(feature = "keepsake")]
    Text(crate::keepsake::Keepsake),
}

pub struct Server<B: DecodeBackend> {
    pipeline: Pipeline<B>,
    worker: Value,
    epoch: String,
    budget: Arc<Budget>,
    region_limit: usize,
    prefill: Mutex<()>, // one chat prefill at a time; independent decode slots
}

pub fn private_dir(path: &Path) -> Result<&Path> {
    let dir = path.parent().ok_or("socket directory")?;
    let meta = fs::symlink_metadata(dir).map_err(|_| "socket directory")?;
    // SAFETY: geteuid has no preconditions.
    if !meta.is_dir() || meta.mode() & 0o777 != 0o700 || meta.uid() != unsafe { libc::geteuid() } {
        return Err("socket directory must be owned by worker and mode 0700".into());
    }
    Ok(dir)
}

pub(crate) fn input(body: &Value, fd: Option<File>, encoding: &str, limit: usize) -> Result<Vec<u8>> {
    let n = frame::region_len(&body["input"], encoding)?;
    let file = fd.ok_or("invalid_input")?;
    if encoding == SNAPSHOT_V1 {
        let meta = file.metadata().map_err(|_| "invalid_input")?;
        if !meta.is_file() || meta.len() != n as u64 {
            return Err("invalid_input".into());
        }
    }
    transport::read_region(file, n, limit).map_err(|_| "invalid_input".into())
}

fn chat(bytes: &[u8]) -> Result<Value> {
    let chat: Value = serde_json::from_slice(bytes).map_err(|_| "invalid_input")?;
    if !chat["messages"].is_array()
        || chat
            .as_object()
            .ok_or("invalid_input")?
            .keys()
            .any(|key| !matches!(key.as_str(), "messages" | "tools"))
        || (!chat["tools"].is_null() && !chat["tools"].is_array())
    {
        return Err("invalid_input".into());
    }
    Ok(chat)
}

pub(crate) fn flag(value: Option<&Value>) -> Result<bool> {
    value.map_or(Ok(false), |v| v.as_bool().ok_or_else(|| "invalid_request".into()))
}

pub(crate) fn session_input(f: &Frame, fd: Option<File>, limit: usize) -> Result<(Value, Vec<u8>)> {
    match f.op.as_str() {
        "session.append" | "session.fork" => Ok((chat(&input(&f.body, fd, CHAT_JSON, limit)?)?, vec![])),
        "session.import" => Ok((Value::Null, input(&f.body, fd, SNAPSHOT_V1, limit)?)),
        _ => Ok((Value::Null, vec![])),
    }
}

impl<B: DecodeBackend> Server<B> {
    pub fn new(c: &Config, device: B) -> Result<Self> {
        Self::with_prompt(c, device, Prompt::load(c)?)
    }
    pub fn with_prompt(c: &Config, device: B, prompt: Prompt) -> Result<Self> {
        let id = identity::observed(&device, &prompt)?;
        let budget = c.budget()?;
        let sessions = Sessions::new(budget.clone(), session::compatibility(&id, &device));
        let per_token = device.state_bytes_per_token().checked_add(8).ok_or("layout overflow")?;
        let pipeline = Pipeline::Chat(Chat { device, prompt, sessions: Mutex::new(sessions) });
        Self::build(c, pipeline, id, budget, per_token)
    }
    #[cfg(feature = "keepsake")]
    pub fn text(c: &Config, model: crate::keepsake::Keepsake) -> Result<Self> {
        if c.encoding()? != frame::TEXT_JSON {
            return Err("text configuration".into());
        }
        let id = model.observed()?;
        let budget = c.budget()?;
        // A scalar may occupy two escaped UTF-16 code units in the region.
        Self::build(c, Pipeline::Text(model), id, budget, 12)
    }
    fn build(
        c: &Config,
        pipeline: Pipeline<B>,
        mut id: Value,
        budget: Arc<Budget>,
        per_token: usize,
    ) -> Result<Self> {
        if c.pages == Some(0) {
            return Err("pages must be positive".into());
        }
        identity::verify(&c.pins, &id)?; // before bind
        let epoch = nonce()?;
        id["backend_epoch"] = json!(epoch);
        let worker = identity::make_worker(&id);
        let region_limit = match budget.limit() {
            None => usize::MAX,
            Some(pages) => pages
                .checked_mul(PAGE)
                .and_then(|n| n.checked_mul(per_token))
                .and_then(|n| n.checked_add(1 << 20))
                .ok_or("page budget overflow")?,
        };
        Ok(Self { pipeline, worker, epoch, budget, region_limit, prefill: Mutex::new(()) })
    }
    fn chat(&self) -> Result<&Chat<B>> {
        match &self.pipeline {
            Pipeline::Chat(chat) => Ok(chat),
            #[cfg(feature = "keepsake")]
            Pipeline::Text(_) => Err("unknown_op".into()),
        }
    }
    fn stats(&self) -> Value {
        let gpu = self.chat().map_or(0, |chat| chat.device.gpu_bytes());
        json!({"gpu_bytes":gpu,"cache_pages":self.budget.used()})
    }
    fn hello(&self) -> Value {
        let (model, encoding, kinds, sessions) = match &self.pipeline {
            Pipeline::Chat(chat) => {
                let kinds: Vec<_> = chat.device.draft_identity().into_iter().map(|(k, _)| k).collect();
                let sessions = json!({"minor":2,"ops":session::OPS,"snapshot":{
                    "schema":1,"encoding":SNAPSHOT_V1,"hash":"sha256","state_kinds":chat.device.state_kinds()}});
                (chat.device.model_id(), CHAT_JSON, kinds, Some(sessions))
            }
            #[cfg(feature = "keepsake")]
            Pipeline::Text(m) => (m.model_id(), frame::TEXT_JSON, vec![], None),
        };
        let mut hello = json!({"schema":1,"model":model,"worker":self.worker,"epoch":self.epoch,
        "versions":{"neon-decode":env!("CARGO_PKG_VERSION"),"kernel":self.worker["identity"]["library_version"]},
        "stats":self.stats(),"capabilities":{
            "ops":["hello","generate","eval.run","cancel","stats","drain","shutdown"],
            "eval":crate::device::eval_capability(),
            "input_encodings":[encoding],"stream":true,"tool_calls":false,"token_ids":true,
            "drafting":{"kinds":kinds},
            "scheduling":{"minor":3,"policy":"fifo","chunked_prefill":false,"update":false}
        }});
        if let Some(sessions) = sessions {
            hello["capabilities"]["sessions"] = sessions;
        }
        hello
    }
    pub fn serve(self, socket: &Path) -> Result<()> {
        let epoch = self.epoch.clone();
        let server = Arc::new(self);
        Mode::Single.serve(socket, epoch, move |peer, f, mut files| {
            server.dispatch(peer, f, files.pop()).map_err(Into::into)
        })
    }

    fn dispatch(self: &Arc<Self>, peer: &Arc<Peer>, f: &Frame, fd: Option<File>) -> Result<()> {
        let op = f.op.as_str();
        let id = f.request_id;
        match op {
            "hello" => peer.reply(op, id, self.hello()),
            "stats" => peer.reply(op, id, self.stats()),
            "generate" | "session.generate" | "session.create" | "session.import" | "eval.run"
                if exact_memory_wire::binding_in(&f.body).is_some() =>
            {
                let refusal = exact_memory_wire::not_served(
                    op,
                    "the single-model worker holds no index; the exact memory runs in mode: device",
                );
                peer.reply("refused", id, refusal.body)
            }
            "eval.run" => self.start_eval(peer, f, fd),
            "generate" | "session.generate" => {
                #[cfg(feature = "keepsake")]
                if let Pipeline::Text(m) = &self.pipeline {
                    if op != "generate" {
                        return Err("unknown_op".into());
                    }
                    return self.start_text(peer, f, fd, m);
                }
                self.start(peer, f, fd)
            }
            _ if session::OPS.contains(&op) => {
                let engine = self.chat()?;
                let _ticket = peer.session_ticket(f)?;
                let (conversation, snapshot) = session_input(f, fd, self.region_limit)?;
                let reply = engine.sessions.lock().unwrap().op(
                    &engine.device,
                    &engine.prompt,
                    op,
                    &f.body,
                    &conversation,
                    &snapshot,
                )?;
                peer.session_reply(f, reply, || self.stats())
            }
            _ => Err("unknown_op".into()),
        }
    }

    fn check_single_model_route(&self, body: &Value) -> Result<&str> {
        let active_id = match &self.pipeline {
            Pipeline::Chat(chat) => chat.device.model_id(),
            #[cfg(feature = "keepsake")]
            Pipeline::Text(m) => m.model_id(),
        };
        if !body["model"].is_null() {
            let name = body["model"].as_str().filter(|s| !s.is_empty()).ok_or("invalid_request")?;
            if name != active_id && self.worker["identity"]["model"].as_str() != Some(name) {
                return Err("unknown_model".into());
            }
        }
        Ok(active_id)
    }

    fn start_eval(self: &Arc<Self>, peer: &Arc<Peer>, f: &Frame, fd: Option<File>) -> Result<()> {
        let id = f.request_id;
        let model_name = self.check_single_model_route(&f.body)?.to_owned();
        let logits_spec = eval::parse_logits_spec(&f.body)?;
        let eval_bytes = input(&f.body, fd, EVAL_JSON, usize::MAX)?;
        let work = Work::read(&f.body)?;
        let prepared = match &self.pipeline {
            Pipeline::Chat(chat) => eval::prepare_eval(
                &(&chat.device, &chat.prompt),
                &self.budget,
                CHAT_JSON,
                &eval_bytes,
                logits_spec,
            )?,
            #[cfg(feature = "keepsake")]
            Pipeline::Text(m) => {
                eval::prepare_eval(m, &self.budget, frame::TEXT_JSON, &eval_bytes, logits_spec)?
            }
        };
        let mut call = peer.register(id, work)?;
        call.accepted()?;
        let server = Arc::clone(self);
        let queued = Instant::now();
        thread::spawn(move || {
            let wait = call.admit(queued);
            if call.cancelled() || call.admitted(wait, server.stats()).is_err() {
                return call.finish(Value::Null);
            }
            let cancelled = || call.cancelled();
            let exec_res = match &server.pipeline {
                Pipeline::Chat(chat) => {
                    let _prefill = server.prefill.lock().unwrap();
                    eval::execute_eval(
                        &(&chat.device, &chat.prompt),
                        &server.budget,
                        id,
                        &model_name,
                        &server.worker,
                        prepared,
                        &cancelled,
                    )
                }
                #[cfg(feature = "keepsake")]
                Pipeline::Text(m) => eval::execute_eval(
                    m,
                    &server.budget,
                    id,
                    &model_name,
                    &server.worker,
                    prepared,
                    &cancelled,
                ),
            };
            call.finish_eval(exec_res, || server.stats());
        });
        Ok(())
    }

    #[cfg(feature = "keepsake")]
    fn start_text(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        f: &Frame,
        fd: Option<File>,
        model: &crate::keepsake::Keepsake,
    ) -> Result<()> {
        let start = Instant::now();
        self.check_single_model_route(&f.body)?;
        let (request, work) = TextRequest::read(f, fd, model, &self.budget, self.region_limit, None)?;
        let mut call = peer.register(f.request_id, work)?;
        let server = Arc::clone(self);
        thread::spawn(move || {
            let Pipeline::Text(model) = &server.pipeline else { unreachable!() };
            let output = request.run(&mut call, start, model, None, || false);
            output
                .publish(call, &server.worker, &server.worker["identity"]["model"], None, || server.stats());
        });
        Ok(())
    }

    fn start(self: &Arc<Self>, peer: &Arc<Peer>, f: &Frame, fd: Option<File>) -> Result<()> {
        let name = self.check_single_model_route(&f.body)?;
        let engine = self.chat()?;
        let (request, work) = ChatRequest::read(f, fd, self.region_limit, &[name])?;
        let mut call = peer.register(f.request_id, work)?;
        let branch = if f.op == "session.generate" {
            Some(engine.sessions.lock().unwrap().claim(&f.body["session"])?)
        } else {
            None
        };
        call.accepted()?;
        let server = Arc::clone(self);
        thread::spawn(move || {
            let engine = server.chat().expect("chat pipeline selected before registration");
            let model = ChatModel {
                device: &engine.device,
                prompt: &engine.prompt,
                budget: &server.budget,
                prefill: &server.prefill,
                worker: &server.worker,
                name: engine.device.model_id(),
            };
            let result = request.run(&mut call, model, branch.as_ref(), None, || false, || server.stats());
            call.finish_chat(result, None, |call| {
                if branch.as_ref().is_some_and(|b| b.cancelled()) {
                    call.mark_cancelled();
                }
                drop(branch);
                server.stats()
            });
        });
        Ok(())
    }
}
