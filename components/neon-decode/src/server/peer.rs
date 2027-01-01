//! One reader per connection. A call owns its registration and FIFO ticket
//! until the terminal frame, including its ancillary byte, has been sent.
use super::private_dir;
use crate::{
    device::Refusal,
    eval,
    frame::Frame,
    index_wire,
    schedule::{Scheduler, Ticket, Work},
    session, transport, Result,
};
use serde_json::{json, Value};
use std::{
    collections::{hash_map::Entry, HashMap},
    fs::{self, File},
    io::Write,
    net::Shutdown,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

type DispatchResult = std::result::Result<(), Refusal>;

pub(crate) enum Mode {
    Single,
    Device,
}

struct Endpoint {
    mode: Mode,
    path: PathBuf,
    epoch: String,
    scheduler: Arc<Scheduler>,
    stop: AtomicBool,
}

#[cfg(target_os = "linux")]
fn same_user(s: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: valid stream and a writable ucred buffer with its exact size.
    unsafe {
        libc::getsockopt(
            s.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        ) == 0
            && len as usize == std::mem::size_of::<libc::ucred>()
            && cred.uid == libc::geteuid()
    }
}

#[cfg(target_os = "macos")]
fn same_user(s: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: peer identity outputs are writable and s is live.
    unsafe { libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) == 0 && uid == libc::geteuid() }
}

impl Mode {
    pub(crate) fn serve(
        self,
        path: &Path,
        epoch: String,
        dispatch: impl Fn(&Arc<Peer>, &Frame, Vec<File>) -> DispatchResult + Send + Sync + 'static,
    ) -> Result<()> {
        private_dir(path)?;
        let listener = UnixListener::bind(path).map_err(|e| e.to_string())?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        let mut ready = std::io::stdout();
        writeln!(ready, "ready").and_then(|_| ready.flush()).map_err(|e| e.to_string())?;
        let endpoint = Arc::new(Endpoint {
            mode: self,
            path: path.to_owned(),
            epoch,
            scheduler: Arc::new(Scheduler::default()),
            stop: AtomicBool::new(false),
        });
        let dispatch = Arc::new(dispatch);
        let result = loop {
            let (stream, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => break Err(e.to_string()),
            };
            if endpoint.stop.load(Ordering::Acquire) {
                break Ok(());
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            if !same_user(&stream) {
                continue;
            }
            let endpoint = Arc::clone(&endpoint);
            let dispatch = Arc::clone(&dispatch);
            thread::spawn(move || {
                let Ok(writer) = stream.try_clone() else { return };
                let peer = Arc::new(Peer { endpoint, writer: Mutex::new(writer), calls: Mutex::default() });
                peer.read(stream, &*dispatch);
            });
        };
        let _ = fs::remove_file(path);
        result
    }
}

#[derive(Default)]
struct Status {
    seq: u64,
    cancelled: bool,
}

pub(crate) struct Peer {
    endpoint: Arc<Endpoint>,
    writer: Mutex<UnixStream>,
    calls: Mutex<HashMap<u64, Status>>,
}

impl Peer {
    fn read(
        self: &Arc<Self>,
        stream: UnixStream,
        dispatch: &impl Fn(&Arc<Self>, &Frame, Vec<File>) -> DispatchResult,
    ) {
        let device = matches!(self.endpoint.mode, Mode::Device);
        while let Ok(Some(received)) = transport::recv_with_descriptors(&stream) {
            let transport::Received { frame: mut f, files, truncated } = received;
            if f.body.is_null() {
                f.body = json!({});
            }
            if !f.body.is_object() || f.epoch.as_ref().is_some_and(|e| !crate::hex(e, 32)) {
                break;
            }
            // Only v3.2 index uploads have a recoverable descriptor-count refusal.
            let upload = device && index_wire::carries_index_files(&f.op);
            let allowed = if upload { transport::MAX_FDS_PER_FRAME } else { 1 };
            let result = if truncated || files.len() > allowed {
                if !upload {
                    break;
                }
                let carried =
                    if truncated { format!("more than {}", files.len()) } else { files.len().to_string() };
                drop(files);
                Err(Refusal::with_detail(
                    "invalid_input",
                    &format!("the frame carried {carried} descriptors, over max_fds_per_frame {allowed}; all are closed"),
                ))
            } else {
                self.route(&f, files, dispatch)
            };
            if let Err(refusal) = result {
                if self.reply("refused", f.request_id, refusal.body).is_err() {
                    break;
                }
            }
            if self.endpoint.stop.load(Ordering::Acquire) {
                break;
            }
        }
        for status in self.calls.lock().unwrap().values_mut() {
            status.cancelled = true;
        }
    }

    fn route(
        self: &Arc<Self>,
        f: &Frame,
        files: Vec<File>,
        dispatch: &impl Fn(&Arc<Self>, &Frame, Vec<File>) -> DispatchResult,
    ) -> DispatchResult {
        let device = matches!(self.endpoint.mode, Mode::Device);
        let op = f.op.as_str();
        let needs_epoch = matches!(op, "generate" | "eval.run")
            || op.starts_with("session.")
            || device
                && (matches!(op, "model.load" | "model.unload" | "model.list")
                    || index_wire::is_index_op(op));
        if needs_epoch && f.epoch.as_ref() != Some(&self.endpoint.epoch) {
            return Err("epoch_mismatch".into());
        }
        let allows_fd = matches!(
            op,
            "generate"
                | "eval.run"
                | "session.generate"
                | "session.fork"
                | "session.append"
                | "session.import"
        ) || device && (op == "model.load" || index_wire::carries_index_files(op));
        if !files.is_empty() && !allows_fd {
            return Err("invalid_input".into());
        }
        let id = f.request_id;
        match op {
            "cancel" => self.cancel(id)?,
            "drain" => {
                self.endpoint.scheduler.drain();
                self.reply("drained", id, json!({"drained":true}))?;
            }
            "shutdown" => {
                self.reply("shutdown", id, json!({}))?;
                self.endpoint.stop.store(true, Ordering::Release);
                // Wake the private listener blocked in accept.
                let _ = UnixStream::connect(&self.endpoint.path);
            }
            _ => return dispatch(self, f, files),
        }
        Ok(())
    }

    fn send(&self, socket: &UnixStream, mut f: Frame, file: Option<&File>) -> Result<()> {
        f.epoch = Some(self.endpoint.epoch.clone());
        transport::send(socket, &f, file).inspect_err(|_| {
            let _ = socket.shutdown(Shutdown::Both);
        })
    }

    pub(crate) fn reply(&self, op: &str, id: u64, body: Value) -> Result<()> {
        self.send(&self.writer.lock().unwrap(), Frame::new(op, id, body), None)
    }

    fn region(&self, bytes: &[u8]) -> Result<File> {
        transport::region(private_dir(&self.endpoint.path)?, bytes)
    }

    pub(crate) fn session_ticket(&self, f: &Frame) -> Result<Option<Ticket>> {
        if !matches!(f.op.as_str(), "session.export" | "session.import" | "session.suffix_commit") {
            return Ok(None);
        }
        let mut ticket = self.endpoint.scheduler.accept(Work::read(&f.body)?)?;
        ticket.admit();
        Ok(Some(ticket))
    }

    pub(crate) fn session_reply(
        &self,
        f: &Frame,
        mut reply: session::Reply,
        stats: impl FnOnce() -> Value,
    ) -> Result<()> {
        reply.wait_for_release();
        let file = if let Some(bytes) = reply.bytes {
            reply.body["output"]["buffer_id"] = json!(f.request_id);
            let dir = private_dir(&self.endpoint.path)?;
            Some(transport::region(dir, &bytes).map_err(|_| "snapshot_busy")?)
        } else {
            None
        };
        reply.body["stats"] = stats();
        self.send(&self.writer.lock().unwrap(), Frame::new(&f.op, f.request_id, reply.body), file.as_ref())
    }

    pub(crate) fn register(self: &Arc<Self>, id: u64, work: Work) -> Result<Call> {
        let started = Instant::now();
        let ticket = self.endpoint.scheduler.accept(work)?;
        match self.calls.lock().unwrap().entry(id) {
            Entry::Occupied(_) => return Err("duplicate_request".into()),
            Entry::Vacant(entry) => entry.insert(Status::default()),
        };
        Ok(Call { peer: Arc::clone(self), id, ticket, started, closed: false })
    }

    // Hold the writer before allocating a sequence number. Never wait for
    // socket I/O with the registry locked, or a cancellation could deadlock.
    fn cancel(&self, id: u64) -> Result<()> {
        let writer = self.writer.lock().unwrap();
        let mut calls = self.calls.lock().unwrap();
        let state = calls.get_mut(&id);
        let mut ack = Frame::new("cancel_ack", id, json!({"found":state.is_some()}));
        if let Some(state) = state {
            state.cancelled = true;
            ack.seq = Some(state.seq);
            state.seq += 1;
        }
        drop(calls);
        self.send(&writer, ack, None)
    }
}

pub(crate) struct Call {
    peer: Arc<Peer>,
    id: u64,
    ticket: Ticket,
    pub(super) started: Instant,
    closed: bool,
}

impl Drop for Call {
    fn drop(&mut self) {
        // A failed branch claim or accepted event never reaches a terminal.
        if !self.closed {
            self.peer.calls.lock().unwrap().remove(&self.id);
        }
    }
}

impl Call {
    pub(crate) fn cancelled(&self) -> bool {
        self.peer.calls.lock().unwrap().get(&self.id).is_none_or(|s| s.cancelled)
    }

    pub(crate) fn mark_cancelled(&self) {
        if let Some(state) = self.peer.calls.lock().unwrap().get_mut(&self.id) {
            state.cancelled = true;
        }
    }

    pub(super) fn event(&self, op: &str, body: Value) -> Result<()> {
        let writer = self.peer.writer.lock().unwrap();
        let mut calls = self.peer.calls.lock().unwrap();
        let state = calls.get_mut(&self.id).ok_or("closed")?;
        if state.cancelled {
            return Err("cancelled".into());
        }
        let mut event = Frame::new(op, self.id, body);
        event.seq = Some(state.seq);
        state.seq += 1;
        drop(calls);
        self.peer.send(&writer, event, None)
    }

    pub(crate) fn accepted(&self) -> Result<()> {
        self.event(
            "accepted",
            json!({"epoch": self.peer.endpoint.epoch, "scheduling": self.ticket.work.receipt()}),
        )
    }

    pub(crate) fn admit(&mut self, queued: Instant) -> Duration {
        self.ticket.admit();
        queued.elapsed()
    }

    pub(crate) fn admitted(&self, wait: Duration, stats: Value) -> Result<()> {
        self.event("admitted", json!({"queue_wait_us":wait.as_micros(),"round":self.ticket.id,"stats":stats}))
    }

    pub(super) fn receipt(&self, body: &mut Value, stats: Value) {
        body["stats"] = stats;
        body["scheduling"] = self.ticket.work.receipt();
    }

    pub(crate) fn finish(self, body: Value) {
        self.terminal(Ok(body), None)
    }

    pub(super) fn terminal(mut self, reply: std::result::Result<Value, Refusal>, file: Option<&File>) {
        let writer = self.peer.writer.lock().unwrap();
        let state = self.peer.calls.lock().unwrap().remove(&self.id);
        self.closed = true;
        let Some(state) = state else { return };
        // A cancellation wins over both success and refusal and never carries
        // a descriptor. Only refusals have no event sequence number.
        let (op, body, file) = match reply {
            _ if state.cancelled => ("released", json!({"outcome":"cancelled"}), None),
            Ok(body) => ("final", body, file),
            Err(refusal) => ("refused", refusal.body, None),
        };
        let mut frame = Frame::new(op, self.id, body);
        frame.seq = (op != "refused").then_some(state.seq);
        let _ = self.peer.send(&writer, frame, file);
    }

    pub(crate) fn finish_eval(self, result: Result<eval::EvalOutput>, stats: impl Fn() -> Value) {
        if self.cancelled() {
            return self.finish(Value::Null);
        }
        match result {
            Ok(mut out) => {
                self.receipt(&mut out.body, stats());
                match out.full_logits.as_deref().map(|bytes| self.peer.region(bytes)).transpose() {
                    Ok(file) => self.terminal(Ok(out.body), file.as_ref()),
                    Err(e) => self.finish(json!({"outcome":"error","error":{"type":"server_error","message":e},"stats":stats()})),
                }
            }
            Err(e) => {
                let mut body = invalid_request(e);
                self.receipt(&mut body, stats());
                self.finish(body)
            }
        }
    }
}

pub(super) fn invalid_request(error: String) -> Value {
    json!({"outcome":"error","error":{"type":"invalid_request_error","message":error}})
}
