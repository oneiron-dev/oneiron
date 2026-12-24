//! Small supervisor harness. Each transaction gets a fresh UDS connection.
//! No client method accepts pretokenized prompts.
use crate::{frame::{self, Frame, CHAT_JSON, EVAL_JSON, LOGITS_F32, SNAPSHOT_V1, TEXT_JSON}, hex, identity,
            server::private_dir, sha256, transport, Result};
use serde_json::{Value, json};
use std::{fs::File, future::Future, os::unix::net::UnixStream, path::{Path, PathBuf}, pin::Pin,
          sync::{Arc, Mutex}, task::{Context, Poll, Waker}, thread};

#[derive(Clone)]
pub struct Client { path: PathBuf, pub hello: Value, pub epoch: String }

fn receive(s: &UnixStream, id: u64, epoch: Option<&str>) -> Result<(Frame, Option<File>)> {
    let (f,fd) = transport::recv(s)?.ok_or("unexpected EOF")?;
    if f.request_id != id || f.epoch.as_deref().is_none_or(|e| !hex(e,32))
        || (epoch.is_some() && f.epoch.as_deref() != epoch) { return Err("wrong id/epoch".into()); }
    if f.op == "refused" { return Err(format!("refused: {}",f.body["code"])); }
    Ok((f,fd))
}

impl Client {
    pub fn connect(path: &Path) -> Result<Self> {
        private_dir(path)?;
        let s = UnixStream::connect(path).map_err(|e| e.to_string())?;
        transport::send(&s,&Frame::new("hello",1,json!({})),None)?;
        let (f,fd) = receive(&s,1,None)?;
        let epoch = f.epoch.unwrap();
        if fd.is_some() || f.op != "hello" || f.body["epoch"] != epoch || f.body["schema"] != 1
            || f.body["worker"]["kind"] != "neon-decode" { return Err("bad hello".into()); }
        Ok(Self { path:path.into(), hello:f.body, epoch })
    }
    fn send(&self, mut req: Frame, input: Option<(&[u8],&str)>) -> Result<UnixStream> {
        let fd = if let Some((bytes,encoding)) = input {
            req.body["input"] = frame::region(req.request_id,bytes.len() as u64,encoding);
            Some(transport::region(private_dir(&self.path)?,bytes)?)
        } else { None };
        let s = UnixStream::connect(&self.path).map_err(|e| e.to_string())?;
        transport::send(&s,&req.at(&self.epoch),fd.as_ref())?;
        Ok(s)
    }
    pub fn ask(&self, op: &str, body: Value, input: Option<&[u8]>) -> Result<(Value, Option<Vec<u8>>)> {
        let encoding = if op == "session.import" { SNAPSHOT_V1 } else { CHAT_JSON };
        let s = self.send(Frame::new(op,2,body.clone()),input.map(|b| (b,encoding)))?;
        let (f,fd) = receive(&s,2,Some(&self.epoch))?;
        if f.op != (if op=="drain" { "drained" } else { op }) { return Err("wrong operation".into()); }
        let answer = f.body;
        if op == "session.export" {
            let output = &answer["output"];
            let n = frame::region_len(output,SNAPSHOT_V1)?;
            let file = fd.ok_or("missing snapshot")?;
            let meta = file.metadata().map_err(|e| e.to_string())?;
            if !meta.is_file() || meta.len()!=n as u64 || output["buffer_id"] != f.request_id
                || answer["snapshot_bytes"].as_u64()!=Some(n as u64) || answer["checkpoint"]!=body["checkpoint"] {
                return Err("wrong exported checkpoint or region".into());
            }
            // Hash our own single copy, never a second read of an off-Linux file.
            let data = transport::read_region(file,n,usize::MAX)?;
            if answer["snapshot_sha256"]!=sha256(&data) { return Err("snapshot hash".into()); }
            return Ok((answer,Some(data)));
        }
        if fd.is_some() { return Err("unexpected descriptor".into()); }
        if op=="session.import" && (answer["staged"]!=body["checkpoint"]
            || answer["imported_bytes"]!=body["snapshot_bytes"] || answer["snapshot_sha256"]!=body["snapshot_sha256"]) {
            return Err("wrong import receipt".into());
        }
        Ok((answer,None))
    }
    fn encoding(&self) -> Result<&'static str> {
        let encodings = &self.hello["capabilities"]["input_encodings"];
        if encodings == &json!([CHAT_JSON]) { Ok(CHAT_JSON) }
        else if encodings == &json!([TEXT_JSON]) { Ok(TEXT_JSON) }
        else { Err("unsupported_encoding".into()) }
    }
    pub fn model_load(&self, body: Value, model_bytes: &[u8]) -> Result<Value> {
        let fd = transport::readonly_region(private_dir(&self.path)?, model_bytes)?;
        self.model_load_fd(body, &fd)
    }
    pub fn model_load_fd(&self, body: Value, fd: &File) -> Result<Value> {
        let s = UnixStream::connect(&self.path).map_err(|e| e.to_string())?;
        transport::send(&s, &Frame::new("model.load", 2, body).at(&self.epoch), Some(fd))?;
        let (f, resp_fd) = receive(&s, 2, Some(&self.epoch))?;
        if resp_fd.is_some() || f.op != "model.load" { return Err("wrong operation".into()); }
        Ok(f.body)
    }
    /// One operation of the exact index (`index.stage`, `index.attach`, `index.detach`, `index.list`), with
    /// `files` riding on its frame in order (up to 64 for a stage or an attach, wire v3.2). A refusal is an
    /// error naming its code.
    pub fn index_op(&self, op: &str, body: Value, files: &[&File]) -> Result<Value> {
        let s = UnixStream::connect(&self.path).map_err(|e| e.to_string())?;
        transport::send_with_descriptors(&s, &Frame::new(op, 2, body).at(&self.epoch), files)?;
        let (f, fd) = receive(&s, 2, Some(&self.epoch))?;
        if fd.is_some() || f.op != op { return Err("wrong operation".into()); }
        Ok(f.body)
    }
    pub fn model_unload(&self, handle: &str, force: bool) -> Result<Value> {
        let (body, _) = self.ask("model.unload", json!({"handle": handle, "force": force}), None)?;
        Ok(body)
    }
    pub fn model_list(&self) -> Result<Value> {
        let (body, _) = self.ask("model.list", json!({}), None)?;
        Ok(body)
    }
    pub fn eval_run(&self, mut body: Value, eval_doc: &Value) -> Result<(Value, Option<Vec<u8>>)> {
        let bytes = serde_json::to_vec(eval_doc).map_err(|e| e.to_string())?;
        if body.is_null() { body = json!({}); }
        let s = self.send(Frame::new("eval.run", 4, body), Some((&bytes, EVAL_JSON)))?;
        let mut seq = 0;
        loop {
            let (f, fd) = receive(&s, 4, Some(&self.epoch))?;
            if f.seq != Some(seq) { return Err("event sequence".into()); }
            match (seq, f.op.as_str()) {
                (0, "accepted") | (1, "admitted") => {
                    if fd.is_some() { return Err("unexpected descriptor".into()); }
                }
                (2, "final") if f.body["outcome"] == "done" => {
                    let answer = f.body;
                    if let Some(output) = answer.get("output").filter(|v| !v.is_null()) {
                        let n = frame::region_len_any(output, LOGITS_F32)?;
                        let file = fd.ok_or("missing logits descriptor")?;
                        if output["buffer_id"] != f.request_id {
                            return Err("wrong logits buffer_id".into());
                        }
                        let data = transport::read_region(file, n, usize::MAX)?;
                        if answer["logits_sha256"] != sha256(&data) {
                            return Err("logits hash mismatch".into());
                        }
                        return Ok((answer, Some(data)));
                    }
                    if fd.is_some() { return Err("unexpected descriptor".into()); }
                    return Ok((answer, None));
                }
                (_, "final") => return Err(format!("eval failed: {}", f.body["error"])),
                (_, "released") => return Err("eval cancelled".into()),
                _ => return Err("unexpected eval event".into()),
            }
            seq += 1;
        }
    }
    pub fn generate_for(&self, model: Option<&str>, encoding: &str, input: &Value, params: Value,
                        session: Option<Value>, stream: bool,
                        mut event: impl FnMut(&Frame)) -> Result<Value> {
        let bytes = serde_json::to_vec(input).map_err(|e| e.to_string())?;
        let mut body = frame::generate_body(3, bytes.len() as u64, params, stream, None);
        if let Some(m) = model { body["model"] = json!(m); }
        let op = if let Some(fields) = session {
            body["session"] = fields;
            "session.generate"
        } else { "generate" };
        let s = self.send(Frame::new(op, 3, body), Some((&bytes, encoding)))?;
        let mut seq = 0;
        loop {
            let (f, fd) = receive(&s, 3, Some(&self.epoch))?;
            if fd.is_some() || f.seq != Some(seq) { return Err("event sequence".into()); }
            match (seq, f.op.as_str()) {
                (0, "accepted") | (1, "admitted") | (2, "first_token") => event(&f),
                (3.., "token") if stream => event(&f),
                (3.., "final") if f.body["outcome"] == "done" => return Ok(f.body),
                (_, "final") => return Err(format!("generation failed: {}", f.body["error"])),
                _ => return Err("unexpected generation event".into()),
            }
            seq += 1;
        }
    }
    pub fn generate(&self, chat: &Value, params: Value, session: Option<Value>) -> Result<Value> {
        self.generate_with(chat,params,session,None,false,|_| ())
    }
    pub fn generate_with(&self, chat: &Value, params: Value, session: Option<Value>,
                         schedule: Option<serde_json::Map<String, Value>>, stream: bool,
                         mut event: impl FnMut(&Frame)) -> Result<Value> {
        let bytes = serde_json::to_vec(chat).map_err(|e| e.to_string())?;
        if schedule.as_ref().is_some_and(|s| s.keys().any(|k| !matches!(k.as_str(),
            "work_class" | "priority" | "deadline" | "admission"))) { return Err("scheduling fields".into()); }
        let mut body = frame::generate_body(3,bytes.len() as u64,params,stream,schedule);
        let op = if let Some(fields) = session {
            body["session"] = fields;
            "session.generate"
        } else { "generate" };
        let s = self.send(Frame::new(op,3,body),Some((&bytes,self.encoding()?)))?;
        let mut seq = 0;
        loop {
            let (f,fd) = receive(&s,3,Some(&self.epoch))?;
            if fd.is_some() || f.seq != Some(seq) { return Err("event sequence".into()); }
            match (seq,f.op.as_str()) {
                (0,"accepted") | (1,"admitted") | (2,"first_token") => event(&f),
                (3..,"token") if stream => event(&f),
                (3..,"final") if f.body["outcome"]=="done" => return Ok(f.body),
                (_,"final") => return Err(format!("generation failed: {}",f.body["error"])),
                _ => return Err("unexpected generation event".into()),
            }
            seq += 1;
        }
    }
    pub fn qualify(&self, pins: &Value) -> Result<Value> {
        let mut seen = self.hello["worker"]["identity"].clone();
        if seen["backend_epoch"] != self.epoch || seen["backend"] != self.hello["worker"]["backend"] {
            return Err("worker incarnation".into());
        }
        seen.as_object_mut().ok_or("worker identity")?.remove("backend_epoch");
        identity::verify(pins,&seen)?;
        let text = self.encoding()? == TEXT_JSON;
        let (input,params) = if text {
            if seen["backend"] != "cpu" || seen["template"] != "none" {
                return Err("keepsake identity".into());
            }
            (json!({"text":""}),json!({"temperature":0,"max_tokens":1}))
        } else {
            let request = identity::qualification_request(self.hello["model"].as_str().ok_or("model")?);
            frame::split_chat_request(&request)
        };
        let answer = self.generate(&input,params,None)?;
        let call = &answer["usage"]["inference_calls"][0];
        if call["output_tokens"] != 1 || call["worker"]!=self.hello["worker"]
            || (!text && answer["message"]["content"].as_str().is_none_or(str::is_empty)) {
            return Err("qualification failed".into());
        }
        Ok(answer)
    }
    /// Offload blocking Unix I/O. No async runtime or network features.
    pub fn generate_async(&self, chat: Value, params: Value, session: Option<Value>) -> Pending {
        let client = self.clone();
        let task = Pending::default();
        let state = task.0.clone();
        thread::spawn(move || {
            let result = client.generate(&chat,params,session);
            let wake = {
                let mut shared = state.lock().unwrap();
                shared.result = Some(result);
                shared.waker.take()
            };
            if let Some(waker) = wake { waker.wake(); }
        });
        task
    }
}
#[derive(Default)]
struct Completion { result: Option<Result<Value>>, waker: Option<Waker> }
#[derive(Default)]
pub struct Pending(Arc<Mutex<Completion>>);
impl Future for Pending {
    type Output = Result<Value>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self.0.lock().unwrap();
        if let Some(result) = state.result.take() { return Poll::Ready(result); }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}
