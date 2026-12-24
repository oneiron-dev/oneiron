//! Supervisor-owned Unix socket. Reader and call execution are independent:
//! a cancel can be read on the same connection during decode. Only one
//! writer at a time may touch a frame, including its ancillary byte.
use crate::{backend::{complete, Budget, DecodeBackend, PAGE}, device::Refusal, eval,
            exact_memory_wire,
            frame::{self, Frame, CHAT_JSON, EVAL_JSON, SNAPSHOT_V1},
            identity, ids_sha256, nonce, prompt::{Config, Prompt},
            schedule::{Scheduler, Ticket, Work}, session::{self, Sessions}, transport, Result};
use serde_json::{json, Value};
use std::{collections::HashMap, fs::{self, File}, os::unix::{fs::{MetadataExt, PermissionsExt},
          net::{UnixListener,UnixStream}}, path::{Path,PathBuf}, sync::{Arc, Mutex,
          atomic::{AtomicBool,Ordering}}, thread, time::Instant};

pub(crate) struct Status { pub(crate) seq: u64, pub(crate) cancelled: bool }
pub(crate) struct Peer {
    pub(crate) writer: Mutex<UnixStream>,
    pub(crate) epoch: String,
    pub(crate) calls: Mutex<HashMap<u64, Status>>,
}
impl Peer {
    fn write_locked(&self, socket: &UnixStream, mut f: Frame, file: Option<&File>) -> Result<()> {
        f.epoch = Some(self.epoch.clone());
        transport::send(socket,&f,file).inspect_err(|_| { let _ = socket.shutdown(std::net::Shutdown::Both); })
    }
    pub(crate) fn write(&self, f: Frame, file: Option<&File>) -> Result<()> {
        self.write_locked(&self.writer.lock().unwrap(),f,file)
    }
    pub(crate) fn reply(&self, op: &str, id: u64, body: Value) -> Result<()> {
        self.write(Frame::new(op,id,body),None)
    }
    pub(crate) fn refuse(&self, id: u64, refusal: &Refusal) -> Result<()> {
        self.reply("refused", id, refusal.body.clone())
    }
    pub(crate) fn register_call(&self, id: u64) -> Result<()> {
        let mut calls = self.calls.lock().unwrap();
        if calls.contains_key(&id) { return Err("duplicate_request".into()); }
        calls.insert(id, Status { seq: 0, cancelled: false });
        Ok(())
    }
    pub(crate) fn remove_call(&self, id: u64) {
        self.calls.lock().unwrap().remove(&id);
    }
    pub(crate) fn mark_cancelled(&self, id: u64) {
        if let Some(s) = self.calls.lock().unwrap().get_mut(&id) {
            s.cancelled = true;
        }
    }
    pub(crate) fn cancel_all(&self) {
        for call in self.calls.lock().unwrap().values_mut() { call.cancelled = true; }
    }
    // Take the writer *before* allocating sequence numbers. Never block on
    // socket I/O under the call registry lock or reorder concurrently issued events.
    pub(crate) fn event(&self, op: &str, id: u64, body: Value) -> Result<()> {
        let writer = self.writer.lock().unwrap();
        let mut calls = self.calls.lock().unwrap();
        let state = calls.get_mut(&id).ok_or("closed")?;
        if state.cancelled { return Err("cancelled".into()); }
        let mut event = Frame::new(op,id,body);
        event.seq = Some(state.seq);
        state.seq += 1;
        drop(calls);
        self.write_locked(&writer,event,None)
    }
    pub(crate) fn cancel(&self, id: u64) -> Result<()> {
        let writer = self.writer.lock().unwrap();
        let mut calls = self.calls.lock().unwrap();
        let mut ack = Frame::new("cancel_ack",id,json!({"found":calls.contains_key(&id)}));
        if let Some(state) = calls.get_mut(&id) {
            state.cancelled = true;
            ack.seq = Some(state.seq);
            state.seq += 1;
        }
        drop(calls);
        self.write_locked(&writer,ack,None)
    }
    pub(crate) fn cancelled(&self, id: u64) -> bool {
        self.calls.lock().unwrap().get(&id).is_none_or(|s| s.cancelled)
    }
    pub(crate) fn finish(&self, id: u64, body: Value) {
        self.finish_with_fd(id, body, None);
    }
    pub(crate) fn finish_with_fd(&self, id: u64, body: Value, file: Option<&File>) {
        let writer = self.writer.lock().unwrap();
        let state = self.calls.lock().unwrap().remove(&id);
        if let Some(state) = state {
            let (mut frame, attach) = if state.cancelled {
                (Frame::new("released",id,json!({"outcome":"cancelled"})), None)
            } else { (Frame::new("final",id,body), file) };
            frame.seq = Some(state.seq);
            let _ = self.write_locked(&writer,frame,attach);
        }
    }
    /// Ends a registered call with `refusal` and all its fields, or with `released` if it was cancelled.
    #[cfg(feature = "keepsake")]
    pub(crate) fn refuse_call(&self, id: u64, refusal: &Refusal) {
        let writer = self.writer.lock().unwrap();
        let state = self.calls.lock().unwrap().remove(&id);
        if let Some(state) = state {
            let frame = if state.cancelled {
                let mut f = Frame::new("released", id, json!({"outcome":"cancelled"}));
                f.seq = Some(state.seq);
                f
            } else {
                Frame::new("refused", id, refusal.body.clone())
            };
            let _ = self.write_locked(&writer, frame, None);
        }
    }
    #[cfg(feature = "keepsake")]
    pub(crate) fn refuse_or_cancel(&self, id: u64, code: &str) {
        let writer = self.writer.lock().unwrap();
        let state = self.calls.lock().unwrap().remove(&id);
        if let Some(state) = state {
            let refusal = if state.cancelled {
                let mut f = Frame::new("released", id, json!({"outcome":"cancelled"}));
                f.seq = Some(state.seq);
                f
            } else {
                Frame::new("refused", id, json!({"code":code,"message":code}))
            };
            let _ = self.write_locked(&writer, refusal, None);
        }
    }
}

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
    scheduler: Arc<Scheduler>,
    prefill: Mutex<()>, // one chat prefill at a time; independent decode slots
    stop: AtomicBool,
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

#[cfg(target_os = "linux")]
pub(crate) fn same_user(s: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred { pid:0, uid:0, gid:0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: valid stream and a writable ucred buffer with its exact size.
    unsafe {
        libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(), &mut len)==0
            && len as usize == std::mem::size_of::<libc::ucred>() && cred.uid==libc::geteuid()
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn same_user(s: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let (mut uid,mut gid) = (0,0);
    // SAFETY: peer identity outputs are writable and s is live.
    unsafe { libc::getpeereid(s.as_raw_fd(),&mut uid,&mut gid)==0 && uid==libc::geteuid() }
}

fn input(body: &Value, fd: Option<File>, encoding: &str, limit: usize) -> Result<Vec<u8>> {
    let n = frame::region_len(&body["input"],encoding)?;
    let file = fd.ok_or("invalid_input")?;
    if encoding == SNAPSHOT_V1 {
        let meta = file.metadata().map_err(|_| "invalid_input")?;
        if !meta.is_file() || meta.len() != n as u64 { return Err("invalid_input".into()); }
    }
    transport::read_region(file,n,limit).map_err(|_| "invalid_input".into())
}

fn chat(bytes: &[u8]) -> Result<Value> {
    let chat: Value = serde_json::from_slice(bytes).map_err(|_| "invalid_input")?;
    if !chat["messages"].is_array() || chat.as_object().ok_or("invalid_input")?.keys()
        .any(|key| !matches!(key.as_str(), "messages" | "tools"))
        || (!chat["tools"].is_null() && !chat["tools"].is_array()) { return Err("invalid_input".into()); }
    Ok(chat)
}

fn flag(value: Option<&Value>) -> Result<bool> {
    value.map_or(Ok(false), |v| v.as_bool().ok_or_else(|| "invalid_request".into()))
}

impl<B: DecodeBackend> Server<B> {
    pub fn new(c: &Config, device: B) -> Result<Self> {
        Self::with_prompt(c, device, Prompt::load(c)?)
    }
    pub fn with_prompt(c: &Config, device: B, prompt: Prompt) -> Result<Self> {
        let id = identity::observed(&device,&prompt)?;
        let budget = c.budget()?;
        let sessions = Sessions::new(budget.clone(), session::compatibility(&id,&device));
        let per_token = device.state_bytes_per_token().checked_add(8).ok_or("layout overflow")?;
        let pipeline = Pipeline::Chat(Chat { device, prompt, sessions: Mutex::new(sessions) });
        Self::build(c,pipeline,id,budget,per_token)
    }
    #[cfg(feature = "keepsake")]
    pub fn text(c: &Config, model: crate::keepsake::Keepsake) -> Result<Self> {
        if c.encoding()? != frame::TEXT_JSON { return Err("text configuration".into()); }
        let id = model.observed()?;
        let budget = c.budget()?;
        // A scalar may occupy two escaped UTF-16 code units in the region.
        Self::build(c,Pipeline::Text(model),id,budget,12)
    }
    fn build(c: &Config, pipeline: Pipeline<B>, mut id: Value, budget: Arc<Budget>,
             per_token: usize) -> Result<Self> {
        if c.pages == Some(0) { return Err("pages must be positive".into()); }
        identity::verify(&c.pins,&id)?; // before bind
        let epoch = nonce()?;
        id["backend_epoch"] = json!(epoch);
        let worker = identity::make_worker(&id);
        let region_limit = match budget.limit() {
            None => usize::MAX,
            Some(pages) => pages.checked_mul(PAGE).and_then(|n| n.checked_mul(per_token))
                .and_then(|n| n.checked_add(1<<20)).ok_or("page budget overflow")?,
        };
        Ok(Self { pipeline, worker, epoch, budget, region_limit,
                  scheduler:Arc::new(Scheduler::default()), prefill:Mutex::new(()),
                  stop:AtomicBool::new(false) })
    }
    fn chat(&self) -> Result<&Chat<B>> {
        match &self.pipeline {
            Pipeline::Chat(chat) => Ok(chat),
            #[cfg(feature = "keepsake")]
            Pipeline::Text(_) => Err("unknown_op".into()),
        }
    }
    fn stats(&self) -> Value {
        let gpu = self.chat().map_or(0,|chat| chat.device.gpu_bytes());
        json!({"gpu_bytes":gpu,"cache_pages":self.budget.used()})
    }
    fn hello(&self) -> Value {
        let (model, encoding, kinds, sessions) = match &self.pipeline {
            Pipeline::Chat(chat) => {
                let kinds: Vec<_> = chat.device.draft_identity().into_iter().map(|(k,_)| k).collect();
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
        if let Some(sessions) = sessions { hello["capabilities"]["sessions"] = sessions; }
        hello
    }
    pub fn serve(self, socket: &Path) -> Result<()> {
        private_dir(socket)?;
        let listener = UnixListener::bind(socket).map_err(|e| e.to_string())?;
        fs::set_permissions(socket,fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        use std::io::Write;
        let mut ready = std::io::stdout();
        writeln!(&mut ready,"ready").and_then(|_| ready.flush()).map_err(|e| e.to_string())?;
        let server = Arc::new(self);
        let result = loop {
            let (stream,_) = match listener.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind()==std::io::ErrorKind::Interrupted => continue,
                Err(e) => break Err(e.to_string()),
            };
            if server.stop.load(Ordering::Acquire) { break Ok(()); }
            #[cfg(any(target_os = "linux",target_os = "macos"))]
            if !same_user(&stream) { continue; }
            let worker = server.clone();
            let path = socket.to_path_buf();
            thread::spawn(move || worker.connection(stream,path));
        };
        let _ = fs::remove_file(socket);
        result
    }
    fn connection(self: Arc<Self>, stream: UnixStream, path: PathBuf) {
        let Ok(writer) = stream.try_clone() else { return };
        let peer = Arc::new(Peer { writer:Mutex::new(writer), epoch:self.epoch.clone(),
                                  calls:Mutex::new(HashMap::new()) });
        while let Ok(Some((mut f,fd))) = transport::recv(&stream) {
            if f.body.is_null() { f.body = json!({}); }
            if !f.body.is_object() || f.epoch.as_ref().is_some_and(|e| !crate::hex(e,32)) { break; }
            let id = f.request_id;
            if let Err(code) = self.dispatch(&peer,&path,f,fd) {
                if peer.reply("refused",id,json!({"code":code,"message":code})).is_err() { break; }
            }
            if self.stop.load(Ordering::Acquire) { break; }
        }
        for call in peer.calls.lock().unwrap().values_mut() { call.cancelled = true; }
    }
    fn dispatch(self: &Arc<Self>, peer: &Arc<Peer>, path: &Path, f: Frame, fd: Option<File>) -> Result<()> {
        let op = f.op.as_str();
        let id = f.request_id;
        if (op == "generate" || op == "eval.run" || op.starts_with("session.")) && f.epoch.as_ref()!=Some(&self.epoch) {
            return Err("epoch_mismatch".into());
        }
        if fd.is_some() && !matches!(op,"generate" | "eval.run" | "session.generate" | "session.fork" |
                                     "session.append" | "session.import") { return Err("invalid_input".into()); }
        match op {
            "hello" => peer.reply(op,id,self.hello()),
            "stats" => peer.reply(op,id,self.stats()),
            "cancel" => peer.cancel(id),
            "drain" => {
                self.scheduler.drain();
                peer.reply("drained",id,json!({"drained":true}))
            }
            "shutdown" => {
                peer.reply("shutdown",id,json!({}))?;
                self.stop.store(true,Ordering::Release);
                // Wake only our private listener; no outside connections.
                let _ = UnixStream::connect(path);
                Ok(())
            }
            // This server holds no index: a request that asks for the exact memory is refused, never decoded
            // without it.
            "generate" | "session.generate" | "session.create" | "session.import" | "eval.run"
                if exact_memory_wire::binding_in(&f.body).is_some() => {
                peer.refuse(id, &exact_memory_wire::not_served(op, "the single-model worker holds no index; \
                                                                     the exact memory runs in mode: device"))
            }
            "eval.run" => self.start_eval(peer,path,&f,fd),
            "generate" | "session.generate" => {
                #[cfg(feature = "keepsake")]
                if let Pipeline::Text(m) = &self.pipeline {
                    if op != "generate" { return Err("unknown_op".into()); }
                    return self.start_text(peer,&f,fd,m);
                }
                self.start(peer,&f,fd)
            }
            _ if session::OPS.contains(&op) => {
                let engine = self.chat()?;
                let mut ticket = if matches!(op,"session.export" | "session.import" | "session.suffix_commit") {
                    Some(self.scheduler.accept(Work::read(&f.body)?)?)
                } else { None };
                if let Some(t) = ticket.as_mut() { t.admit(); }
                let mut conversation = Value::Null;
                let mut snapshot = vec![];
                match op {
                    "session.append" | "session.fork" => {
                        conversation = chat(&input(&f.body,fd,CHAT_JSON,self.region_limit)?)?;
                    }
                    "session.import" => snapshot = input(&f.body,fd,SNAPSHOT_V1,self.region_limit)?,
                    _ => (),
                }
                let mut reply = engine.sessions.lock().unwrap().op(&engine.device, &engine.prompt, op, &f.body,
                                                                 &conversation, &snapshot)?;
                reply.wait_for_release();
                let file = if let Some(bytes) = reply.bytes {
                    reply.body["output"]["buffer_id"] = json!(id);
                    Some(transport::region(private_dir(path)?,&bytes).map_err(|_| "snapshot_busy")?)
                } else { None };
                reply.body["stats"] = self.stats();
                peer.write(Frame::new(op,id,reply.body),file.as_ref())
            }
            _ => Err("unknown_op".into()),
        }
    }

    fn check_single_model_route(&self, body: &Value) -> Result<String> {
        let active_id = match &self.pipeline {
            Pipeline::Chat(chat) => chat.device.model_id().to_owned(),
            #[cfg(feature = "keepsake")]
            Pipeline::Text(m) => m.model_id().to_owned(),
        };
        if let Some(m) = body.get("model") {
            if !m.is_null() {
                let s = m.as_str().filter(|x| !x.is_empty()).ok_or("invalid_request")?;
                if s != active_id && self.worker["identity"]["model"].as_str() != Some(s) {
                    return Err("unknown_model".into());
                }
            }
        }
        Ok(active_id)
    }

    fn start_eval(self: &Arc<Self>, peer: &Arc<Peer>, path: &Path, f: &Frame, fd: Option<File>) -> Result<()> {
        let id = f.request_id;
        let model_name = self.check_single_model_route(&f.body)?;
        let logits_spec = eval::parse_logits_spec(&f.body)?;
        let eval_bytes = input(&f.body, fd, EVAL_JSON, usize::MAX)?;
        let work = Work::read(&f.body)?;
        let prepared = match &self.pipeline {
            Pipeline::Chat(chat) => {
                eval::prepare_eval(&(&chat.device, &chat.prompt), &self.budget, CHAT_JSON, &eval_bytes, logits_spec)?
            }
            #[cfg(feature = "keepsake")]
            Pipeline::Text(m) => {
                eval::prepare_eval(m, &self.budget, frame::TEXT_JSON, &eval_bytes, logits_spec)?
            }
        };
        let mut ticket = self.scheduler.accept(work)?;
        peer.register_call(id)?;
        if let Err(e) = peer.event("accepted", id, json!({"epoch":self.epoch,"scheduling":ticket.work.receipt()})) {
            peer.remove_call(id);
            return Err(e);
        }
        let server = self.clone();
        let peer = peer.clone();
        let sock_path = path.to_path_buf();
        let queued = Instant::now();
        thread::spawn(move || {
            ticket.admit();
            let queue_us = queued.elapsed().as_micros();
            if peer.cancelled(id) {
                peer.finish(id, Value::Null);
                return;
            }
            if peer.event("admitted", id, json!({"queue_wait_us":queue_us,"round":ticket.id,"stats":server.stats()})).is_err() {
                peer.finish(id, Value::Null);
                return;
            }
            let cancelled = || peer.cancelled(id);
            let exec_res = match &server.pipeline {
                Pipeline::Chat(chat) => {
                    let _prefill = server.prefill.lock().unwrap();
                    eval::execute_eval(&(&chat.device, &chat.prompt), &server.budget, id, &model_name, &server.worker, prepared, &cancelled)
                }
                #[cfg(feature = "keepsake")]
                Pipeline::Text(m) => {
                    eval::execute_eval(m, &server.budget, id, &model_name, &server.worker, prepared, &cancelled)
                }
            };
            if peer.cancelled(id) {
                peer.finish(id, Value::Null);
                return;
            }
            match exec_res {
                Ok(mut out) => {
                    out.body["stats"] = server.stats();
                    out.body["scheduling"] = ticket.work.receipt();
                    let file = match out.full_logits {
                        Some(ref bytes) => match private_dir(&sock_path).and_then(|d| transport::region(d, bytes)) {
                            Ok(f) => Some(f),
                            Err(e) => {
                                peer.finish(id, json!({"outcome":"error","error":{"type":"server_error","message":e},"stats":server.stats()}));
                                return;
                            }
                        },
                        None => None,
                    };
                    peer.finish_with_fd(id, out.body, file.as_ref());
                }
                Err(e) => {
                    peer.finish(id, json!({"outcome":"error","error":{"type":"invalid_request_error","message":e},"stats":server.stats(),"scheduling":ticket.work.receipt()}));
                }
            }
        });
        Ok(())
    }

    #[cfg(feature = "keepsake")]
    fn start_text(self: &Arc<Self>, peer: &Arc<Peer>, f: &Frame, fd: Option<File>,
                  model: &crate::keepsake::Keepsake) -> Result<()> {
        let start = Instant::now();
        let id = f.request_id;
        let _ = self.check_single_model_route(&f.body)?;
        let bytes = input(&f.body,fd,frame::TEXT_JSON,self.region_limit)?;
        let stream = flag(f.body.get("stream"))?;
        if f.body.get("n").is_some() { return Err("invalid_request".into()); }
        let work = Work::read(&f.body)?;
        let request = model.prepare(&bytes,f.body.get("params"),&self.budget)?;
        let mut ticket = self.scheduler.accept(work)?;
        {
            let mut calls = peer.calls.lock().unwrap();
            if calls.contains_key(&id) { return Err("duplicate_request".into()); }
            calls.insert(id,Status { seq:0,cancelled:false });
        }
        let server = self.clone();
        let peer = peer.clone();
        thread::spawn(move || {
            ticket.admit();
            let queue_us = start.elapsed().as_micros();
            let Pipeline::Text(model) = &server.pipeline else { unreachable!() };
            match model.complete(request,start,|| peer.cancelled(id)) {
                Ok(run) => {
                    if server.publish(&peer,id,&ticket,queue_us,stream,run).is_err() {
                        peer.finish(id,Value::Null); // cancelled or disconnected
                    }
                }
                Err(_) => {
                    let writer = peer.writer.lock().unwrap();
                    let state = peer.calls.lock().unwrap().remove(&id);
                    if let Some(state) = state {
                        let refusal = if state.cancelled {
                            let mut f = Frame::new("released",id,json!({"outcome":"cancelled"}));
                            f.seq = Some(state.seq);
                            f
                        } else {
                            Frame::new("refused",id,json!({"code":"invalid_input","message":"invalid_input"}))
                        };
                        let _ = peer.write_locked(&writer,refusal,None);
                    }
                }
            }
        });
        Ok(())
    }

    #[cfg(feature = "keepsake")]
    fn publish(&self, peer: &Peer, id: u64, ticket: &Ticket, queue_us: u128, stream: bool,
               run: crate::keepsake::Completion) -> Result<()> {
        peer.event("accepted",id,json!({"epoch":self.epoch,"scheduling":ticket.work.receipt()}))?;
        peer.event("admitted",id,json!({"queue_wait_us":queue_us,"round":ticket.id,"stats":self.stats()}))?;
        peer.event("first_token",id,json!({"phase":"content","ttft_us":run.first_us}))?;
        if stream {
            for piece in &run.pieces {
                if !piece.is_empty() { peer.event("token",id,json!({"phase":"content","text":piece}))?; }
            }
        }
        let n = run.ids.len();
        let p = run.prompt.len();
        let mut body = json!({"outcome":"done","model":self.worker["identity"]["model"],
            "message":{"role":"assistant","content":run.pieces.concat()},"finish_reason":run.end,
            "usage":{"prompt_tokens":p,"completion_tokens":n,"total_tokens":p+n,
                "inference_calls":[{"worker":self.worker,"output_tokens":n,"end_reason":run.end,
                                    "ttft_us":run.first_us}]},
            "timings":{"prompt_n":p,"predicted_n":n,"admission_wait_ms":queue_us as f64/1000.},
            "stats":self.stats(),"scheduling":ticket.work.receipt()});
        if run.exact {
            body["token_ids"] = json!(run.ids);
            body["prompt_ids_sha256"] = json!(ids_sha256(&run.prompt));
        }
        peer.finish(id,body);
        Ok(())
    }

    fn start(self: &Arc<Self>, peer: &Arc<Peer>, f: &Frame, fd: Option<File>) -> Result<()> {
        let id = f.request_id;
        let _ = self.check_single_model_route(&f.body)?;
        let engine = self.chat()?;
        if f.body["input"]["encoding"] == frame::TEXT_JSON {
            return Err("unsupported_encoding".into());
        }
        let params = f.body.get("params").cloned().unwrap_or_else(|| json!({}));
        if !params.is_object() || ["messages","tools","work_class","priority","deadline","admission"]
            .iter().any(|k| params.get(*k).is_some()) || (!params["temperature"].is_null()
            && params["temperature"].as_f64() != Some(0.))
            || (!params["model"].is_null() && params["model"] != engine.device.model_id()) {
            return Err("invalid_request".into());
        }
        let max = match params.get("max_tokens") {
            None => 1,
            Some(n) => n.as_u64().and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n > 0).ok_or("invalid_request")?,
        };
        let stream = flag(f.body.get("stream"))?;
        let exact = flag(params.get("return_token_ids"))?;
        let work = Work::read(&f.body)?;
        let conversation = chat(&input(&f.body,fd,CHAT_JSON,self.region_limit)?)?;
        let accepted = Instant::now();
        let mut ticket = self.scheduler.accept(work)?;
        let branch = {
            let mut calls = peer.calls.lock().unwrap();
            if calls.contains_key(&id) { return Err("duplicate_request".into()); }
            let branch = if f.op=="session.generate" {
                Some(engine.sessions.lock().unwrap().claim(&f.body["session"])?)
            } else { None };
            calls.insert(id,Status { seq:0,cancelled:false });
            branch
        };
        if let Err(e) = peer.event("accepted",id,json!({"epoch":self.epoch,"scheduling":ticket.work.receipt()})) {
            peer.calls.lock().unwrap().remove(&id);
            return Err(e);
        }
        let worker = self.clone();
        let peer = peer.clone();
        thread::spawn(move || {
            let task = Task { id, accepted, conversation, params, stream, exact, max };
            let mut body = worker.generate(&peer,&mut ticket,task,branch.as_ref()).unwrap_or_else(|e| {
                json!({"outcome":"error","error":{"type":"invalid_request_error","message":e}})
            });
            // The working cache and its reservation have dropped before stats
            // or a terminal, including on cancellation and rendering errors.
            if branch.as_ref().is_some_and(|b| b.cancelled()) {
                peer.mark_cancelled(id);
            }
            drop(branch);
            body["stats"] = worker.stats();
            body["scheduling"] = ticket.work.receipt();
            peer.finish(id,body);
        });
        Ok(())
    }

    fn generate(&self, peer: &Peer, ticket: &mut Ticket, task: Task,
                branch: Option<&session::Branch<B::Cache>>) -> Result<Value> {
        let engine = self.chat()?;
        let Task { id, accepted, conversation, params, stream, exact, max } = task;
        let queued = Instant::now();
        ticket.admit();
        let admission = queued.elapsed();
        if peer.cancelled(id) || branch.is_some_and(|b| b.cancelled()) { return Err("cancelled".into()); }
        let (_, prompt) = engine.prompt.prepare(&conversation,&params,true)?;
        if prompt.is_empty() { return Err("empty prompt".into()); }
        let _pages = self.budget.reserve(prompt.len().checked_add(max).ok_or("context overflow")?)
            .map_err(|_| "cache page budget exceeded")?;
        let (mut cache, prefix) = match branch {
            Some(b) => b.attach(&prompt),
            None => (B::Cache::default(),0),
        };
        peer.event("admitted",id,json!({"queue_wait_us":admission.as_micros(),"round":ticket.id,
                                         "stats":self.stats()}))?;
        let mut first = None;
        let mut content = String::new();
        let mut reasoning = String::new();
        let enqueued = Instant::now();
        let prefill = self.prefill.lock().unwrap();
        let engine_wait = enqueued.elapsed();
        engine.device.ingest(&mut cache,&prompt[prefix..])?;
        drop(prefill);
        // The fixture's picks are alphabet indexes, not UTF-8 byte IDs.
        // Loaded tokenizers own display decoding; never substitute stub text.
        let mut decoder = (!engine.prompt.fixture_bytes()).then(|| engine.prompt.stream_decoder(true));
        let mut emit = |phase: &str, text: String| -> Result<()> {
            if text.is_empty() { return Ok(()); }
            if phase == "reasoning" { reasoning.push_str(&text); }
            else { content.push_str(&text); }
            if stream { peer.event("token",id,json!({"phase":phase,"text":text}))?; }
            Ok(())
        };
        let run = complete(&engine.device,cache,max,|token| {
            if peer.cancelled(id) || branch.is_some_and(|b| b.cancelled()) { return Err("cancelled".into()); }
            let (phase, text) = match &mut decoder {
                Some(d) => ("content", d.push(token)?),
                None => engine.device.piece(token),
            };
            // TTFT is the first sampled ID, even when there is no text yet.
            if first.is_none() {
                let us = accepted.elapsed().as_micros();
                first = Some(us);
                peer.event("first_token",id,json!({"phase":phase,"ttft_us":us}))?;
            }
            emit(phase, text)
        })?;
        if let Some(d) = &mut decoder { emit("content", d.finish()?)?; }
        let final_content = match &decoder {
            Some(_) => engine.prompt.decode(&run.ids(), true)?,
            None => content,
        };
        let n = run.trace.picks.len();
        let mut timings = json!({"prompt_n":prompt.len(),"predicted_n":n,
                                 "admission_wait_ms":admission.as_secs_f64()*1000.0,
                                 "enqueue_wait_ms":engine_wait.as_secs_f64()*1000.0});
        let stopped = run.trace.picks.last().is_some_and(|p| engine.device.is_stop(p.id));
        let reason = if stopped { "stop" } else { "length" };
        let mut receipt = json!({"worker":self.worker,"output_tokens":n,"end_reason":reason});
        if let Some(us) = first.filter(|us| *us > 0) { receipt["ttft_us"] = json!(us); }
        if run.proposed > 0 {
            timings["draft_n"] = json!(run.proposed);
            receipt["drafts_proposed"] = json!(run.proposed);
        }
        if run.accepted > 0 {
            timings["draft_n_accepted"] = json!(run.accepted);
            receipt["drafts_accepted"] = json!(run.accepted);
        }
        let usage = json!({"prompt_tokens":prompt.len(),"completion_tokens":n,"total_tokens":prompt.len()+n,
                           "inference_calls":[receipt]});
        let mut result = json!({"outcome":"done","model":engine.device.model_id(),
                                "message":{"role":"assistant","content":final_content},
                                "finish_reason":reason,"usage":usage,"timings":timings});
        if !reasoning.is_empty() { result["message"]["reasoning_content"] = json!(reasoning); }
        if exact {
            result["token_ids"] = json!(run.ids());
            #[cfg(feature = "qwen35")]
            if engine.device.library_version() == identity::QWEN35_VERSION {
                result["top_two_gaps"] = json!(run.trace.picks.iter().map(|p| p.margin).collect::<Vec<_>>());
            }
            result["prompt_ids_sha256"] = json!(ids_sha256(&prompt));
        }
        Ok(result)
    }
}

struct Task {
    id: u64,
    accepted: Instant,
    conversation: Value,
    params: Value,
    stream: bool,
    exact: bool,
    max: usize,
}
