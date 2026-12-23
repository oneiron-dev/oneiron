//! The program `decision_worker.rs` starts as the device worker, compiled there by `rustc` alone: no module of the
//! crate. Its own arguments are the five pins of its runtime, as the text of a load has them, and how many bytes of its
//! room one model fills. What it hears has to be the recorded request to the byte, with the host's own values in it.
use std::fs::{self, File, Permissions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Seek, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};

#[repr(C)]
struct Message {
    name: *mut u8,
    name_len: u32,
    parts: *mut (*mut u8, usize),
    parts_len: usize,
    control: *mut u8,
    control_len: usize,
    flags: i32,
}

unsafe extern "C" {
    fn recvmsg(fd: i32, message: *mut Message, flags: i32) -> isize;
    fn fcntl(fd: i32, command: i32, ...) -> i32;
}

const F_GET_SEALS: i32 = 1034;
/// Sealed against more seals, shrinking, growing and writing.
const EVERY_SEAL: i32 = 15;

const EPOCH: &str = "5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e";
/// The pins of a runtime, in the order of the recorded load.
const PINS: [&str; 5] = [
    "runtime",
    "features",
    "backend",
    "library_version",
    "kernel_sha256",
];
/// What the recorded worker says it can do.
const CAPABILITIES: &str = concat!(
    r#"{"ops":["hello","generate","eval.run","cancel","stats","drain","shutdown","model.load","model.unload","model.list"],"#,
    r#""models":{"dynamic":true,"ops":["model.load","model.unload","model.list"]},"#,
    r#""eval":{"op":"eval.run","input_encoding":"eval_json","logits_modes":["top_k","full"],"full_encoding":"logits_f32","top_k_max":null,"teacher_force_ids":true,"score_ids":true,"lse_dtype":"f64","logits_dtype":"f32","logits_stage":"pre_sample"},"#,
    r#""input_encodings":["text_json","chat_json"],"stream":true,"tool_calls":false,"token_ids":true,"drafting":{"kinds":[]},"scheduling":{"minor":3,"policy":"fifo","chunked_prefill":false,"update":false},"#,
    r#""sessions":{"minor":2,"ops":["session.create","session.fork","session.generate","session.append","session.suffix_commit","session.checkpoint","session.drop","session.export","session.import"],"snapshot":{"schema":1,"encoding":"snapshot_v1","hash":"sha256","state_kinds":["tokens-replay"]}}}"#,
);
const SCHEDULING: &str =
    r#"{"policy":"fifo","work_class":"foreground","priority":0,"revision":0,"paused":false}"#;

/// The ids of its words. An id past them is a byte of a prompt.
const BEGIN: u32 = 1;
const END: u32 = 2;
const NO: u32 = 3;
const YES: u32 = 4;
const BYTES: u32 = 5;

/// The host's next frame, and the bytes of the file that came with its first byte. None when the host is gone.
fn hear(host: &mut UnixStream) -> Option<(String, Vec<u8>)> {
    let (mut length, mut control) = ([0u8; 8], [0u64; 4]);
    let mut part = (length.as_mut_ptr(), 1);
    let mut message = Message {
        name: std::ptr::null_mut(),
        name_len: 0,
        parts: &mut part,
        parts_len: 1,
        control: control.as_mut_ptr().cast(),
        control_len: size_of_val(&control),
        flags: 0,
    };
    // SAFETY: every pointer names a live buffer of the length beside it.
    if unsafe { recvmsg(host.as_raw_fd(), &mut message, 0) } < 1 {
        return None;
    }
    let mut beside = Vec::new();
    if message.control_len > 0 {
        // SAFETY: a control message of one descriptor, which nobody else owns.
        let mut file = unsafe { File::from_raw_fd(control[2] as i32) };
        // SAFETY: the command reads the seals of an open file.
        let seals = unsafe { fcntl(file.as_raw_fd(), F_GET_SEALS) };
        assert_eq!(seals, EVERY_SEAL, "the file is sealed");
        assert!(file.write_all(b"x").is_err(), "the file is read only");
        file.rewind().unwrap();
        file.read_to_end(&mut beside).unwrap();
    }
    host.read_exact(&mut length[1..]).unwrap();
    let mut frame = vec![0; u64::from_be_bytes(length) as usize];
    host.read_exact(&mut frame).unwrap();
    Some((String::from_utf8(frame).unwrap(), beside))
}

/// The value of the first such key, as the text has it: a string without its quotes, numbers without their brackets.
fn value<'a>(text: &'a str, key: &str) -> &'a str {
    let key = format!("\"{key}\":");
    let rest = text.find(&key).map_or("", |at| &text[at + key.len()..]);
    let (rest, ends) = match rest.chars().next() {
        Some('"') => (&rest[1..], "\""),
        Some('[') => (&rest[1..], "]"),
        _ => (rest, ",}"),
    };
    let mut before = ' ';
    let ended = rest.find(|c: char| {
        let escaped = std::mem::replace(&mut before, c) == '\\';
        !escaped && ends.contains(c)
    });
    &rest[..ended.unwrap_or(rest.len())]
}

/// The body of a refusal, with what it says after its code.
fn refusal(code: &str, more: &str) -> String {
    format!(r#"{{"code":"{code}","message":"{code}",{more}}}"#)
}

/// What was heard has to be the recorded text, with its own values in it.
fn same(heard: &str, recorded: &str) -> Result<(), String> {
    let detail = || refusal("invalid_request", &format!(r#""detail":{recorded:?}"#));
    (heard == recorded).then_some(()).ok_or_else(detail)
}

/// 64 digits that are another text's only by chance: no SHA-256, which the standard library has not.
fn digest(of: &impl Hash) -> String {
    let part = |n: u64| {
        let mut hasher = DefaultHasher::new();
        (n, of).hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    };
    (0..4).map(part).collect()
}

/// A text of a region: what it is called, what to go on from, the most ids to write, and the ids to show.
struct Text<'a> {
    id: &'a str,
    text: &'a str,
    most: usize,
    shown: &'a str,
}

impl Text<'_> {
    fn all(list: &str, shown: bool) -> Vec<Text<'_>> {
        let read = |(at, _): (usize, &str)| {
            let one = &list[at..];
            Text {
                id: value(one, "id"),
                text: value(one, "text"),
                most: value(one, "max_tokens").parse().unwrap(),
                shown: if shown { value(one, "score_ids") } else { "" },
            }
        };
        list.match_indices(r#"{"id":"#).map(read).collect()
    }

    fn recorded(&self) -> String {
        let Text {
            id,
            text,
            most,
            shown,
        } = self;
        let shown = match *shown {
            "" => String::new(),
            ids => format!(r#","score_ids":[{ids}]"#),
        };
        format!(
            r#"{{"id":"{id}","input_encoding":"text_json","text":"{text}","max_tokens":{most},"temperature":0.0,"seed":0{shown}}}"#
        )
    }
}

fn joined(items: impl Iterator<Item = String>) -> String {
    items.collect::<Vec<_>>().join(",")
}

/// A loaded model: a row `{"x":<number>}` is a yes when the weight times the number is more than one half.
struct Model {
    handle: String,
    identity: String,
    weight: f32,
}

impl Model {
    fn worker(&self) -> String {
        worker(&self.identity)
    }

    /// The ids it writes after a prompt, the most likely one each time, with all logits behind each of them.
    fn goes_on(&self, text: &Text<'_>) -> Vec<(u32, Vec<f32>)> {
        let x: f32 = value(&text.text.replace('\\', ""), "x").parse().unwrap();
        let mut written: Vec<(u32, Vec<f32>)> = Vec::new();
        while written.len() < text.most && written.last().is_none_or(|(id, _)| *id != END) {
            let mut logits: Vec<f32> = (0..BYTES + 256).map(|id| id as f32 / -1024.0).collect();
            if written.is_empty() {
                logits[NO as usize] = 0.5;
                logits[YES as usize] = self.weight * x;
            } else {
                logits[END as usize] = 1.0;
            }
            written.push((largest(&logits)[0], logits));
        }
        written
    }

    /// What it writes of a text, as the final has it: an answer in words for a task, the logits for a probe.
    fn answers(&self, text: &Text<'_>, probe: Option<(usize, &str)>) -> String {
        let written = self.goes_on(text);
        let ids = joined(written.iter().map(|(id, _)| id.to_string()));
        let finish = match written.last() {
            Some((END, _)) => "stop",
            _ => "length",
        };
        let prompt: Vec<u32> = std::iter::once(BEGIN)
            .chain(
                text.text
                    .replace('\\', "")
                    .bytes()
                    .map(|byte| BYTES + u32::from(byte)),
            )
            .collect();
        let head = format!(
            r#""id":"{}","prompt_ids_sha256":"{}","prompt_tokens":{},"token_ids":[{ids}]"#,
            text.id,
            digest(&prompt),
            prompt.len()
        );
        let Some((k, ids)) = probe else {
            let word = |(id, _): &(u32, Vec<f32>)| match *id {
                NO => "no",
                YES => "yes",
                _ => "",
            };
            let answer: String = written.iter().map(word).collect();
            return format!(r#"{{{head},"answer":"{answer}","finish_reason":"{finish}"}}"#);
        };
        let mut shown: Vec<u32> = [ids, text.shown]
            .iter()
            .flat_map(|ids| ids.split(',').map(|id| id.parse::<u32>().unwrap()))
            .collect();
        shown.sort();
        shown.dedup();
        let position = |(pos, (_, logits)): (usize, &(u32, Vec<f32>))| {
            let pair = |id: &u32| format!("[{id},{:?}]", f64::from(logits[*id as usize]));
            let top = joined(largest(logits)[..k].iter().map(pair));
            let scored = joined(shown.iter().map(pair));
            let all: f64 = logits.iter().map(|logit| f64::from(*logit).exp()).sum();
            let lse = all.ln();
            format!(r#"{{"pos":{pos},"top_k":[{top}],"scored":[{scored}],"lse":{lse:?}}}"#)
        };
        let logits = joined(written.iter().enumerate().map(position));
        format!(r#"{{{head},"finish_reason":"{finish}","logits":[{logits}]}}"#)
    }
}

/// Every id, the one with the largest logit first.
fn largest(logits: &[f32]) -> Vec<u32> {
    let mut ids: Vec<u32> = (0..logits.len() as u32).collect();
    ids.sort_by(|a, b| logits[*b as usize].total_cmp(&logits[*a as usize]));
    ids
}

fn worker(identity: &str) -> String {
    format!(
        r#"{{"kind":"neon-decode","backend":"cpu","identity":{{{identity}}},"build_evidence":"unknown"}}"#
    )
}

struct Device {
    /// The five pins of its runtime, as the text of a load has them.
    pins: String,
    /// The bytes one model fills, and all there are.
    each: u64,
    budget: u64,
    models: Vec<Model>,
    /// The region it was handed first.
    region: Option<String>,
}

impl Device {
    fn used(&self) -> u64 {
        self.each * self.models.len() as u64
    }

    fn stats(&self) -> String {
        let (used, budget) = (self.used(), self.budget);
        let (free, loaded) = (budget - used, self.models.len());
        format!(
            r#"{{"gpu_bytes":{used},"gpu_budget_bytes":{budget},"gpu_free_bytes":{free},"gpu_budget_configured":true,"cache_pages":0,"pages_limit":null,"loaded_models":{loaded}}}"#
        )
    }

    /// The frames that answer a request, each its operation and its body, or the body of a refusal.
    fn answers(&mut self, heard: &str, file: &[u8]) -> Result<Vec<(&'static str, String)>, String> {
        let (op, id) = (value(heard, "op"), value(heard, "request_id"));
        let epoch = match op {
            "hello" => String::new(),
            _ => format!(r#""epoch":"{EPOCH}","#),
        };
        let is_recorded = |body: &str| {
            let frame = format!(r#"{{"v":1,"op":"{op}","request_id":{id},{epoch}"body":{body}}}"#);
            same(heard, &frame)
        };
        match op {
            "hello" => {
                is_recorded("{}")?;
                Ok(vec![("hello", self.hello())])
            }
            "model.load" => {
                let handle = value(heard, "handle");
                let (_, sent) = heard.split_once(r#""pins":"#).unwrap_or_default();
                let pins = PINS.map(|pin| format!(r#""{pin}":"{}""#, value(sent, pin)));
                let (pins, model) = (pins.join(","), value(sent, "model"));
                let files = format!(r#""model":"{model}","tokenizer":"{model}","template":"none""#);
                is_recorded(&format!(
                    r#"{{"handle":"{handle}","input_encoding":"text_json","backend":"auto","pins":{{{pins},{files}}}}}"#
                ))?;
                if pins != self.pins {
                    let detail = r#""detail":"identity mismatch: decision pins""#;
                    return Err(refusal("pin_mismatch", detail));
                }
                let identity = format!("{pins},{files}");
                Ok(vec![(
                    "model.load",
                    self.loads(handle, model, &identity, file)?,
                )])
            }
            "eval.run" => {
                let (handle, k, ids) = (
                    value(heard, "model"),
                    value(heard, "top_k"),
                    value(heard, "score_ids"),
                );
                let length = file.len();
                is_recorded(&format!(
                    r#"{{"model":"{handle}","logits":{{"mode":"top_k","top_k":{k},"score_ids":[{ids}],"dtype":"f32","stage":"pre_sample"}},"input":{{"buffer_id":{id},"fd_index":0,"offset":0,"length":{length},"encoding":"eval_json"}}}}"#
                ))?;
                let region = std::str::from_utf8(file).unwrap();
                let first = self.region.get_or_insert_with(|| region.to_string());
                same(region, first)?;
                let read = self.evaluates(handle, (k.parse().unwrap(), ids), region)?;
                let accepted = format!(r#"{{"epoch":"{EPOCH}","scheduling":{SCHEDULING}}}"#);
                let stats = self.stats();
                let admitted = format!(r#"{{"queue_wait_us":102,"round":1,"stats":{stats}}}"#);
                Ok(vec![
                    ("accepted", accepted),
                    ("admitted", admitted),
                    ("final", read),
                ])
            }
            "model.unload" => {
                let handle = value(heard, "handle");
                is_recorded(&format!(r#"{{"handle":"{handle}","force":false}}"#))?;
                self.model(handle)?;
                self.models.retain(|model| model.handle != handle);
                let stats = self.stats();
                let gone = format!(r#"{{"handle":"{handle}","unloaded":true,"stats":{stats}}}"#);
                Ok(vec![("model.unload", gone)])
            }
            "drain" => {
                is_recorded("{}")?;
                Ok(vec![("drained", r#"{"drained":true}"#.into())])
            }
            "shutdown" => {
                is_recorded("{}")?;
                Ok(vec![("shutdown", "{}".into())])
            }
            _ => Err(refusal(
                "invalid_request",
                r#""detail":"no such operation""#,
            )),
        }
    }

    fn hello(&self) -> String {
        let pins = self.pins.replace("decision-f32/1", "device-worker/1");
        let (own, stats) = (format!(r#"{pins},"backend_epoch":"{EPOCH}""#), self.stats());
        let worker = worker(&own);
        format!(
            r#"{{"schema":1,"mode":"device","model":null,"models":[],"worker":{worker},"epoch":"{EPOCH}","versions":{{"neon-decode":"0.1.0","kernel":"device-worker/1"}},"stats":{stats},"capabilities":{CAPABILITIES}}}"#
        )
    }

    fn loads(
        &mut self,
        handle: &str,
        model: &str,
        identity: &str,
        file: &[u8],
    ) -> Result<String, String> {
        let (asked, budget, used) = (self.each, self.budget, self.used());
        if used + asked > budget {
            let held = |model: &Model| {
                let handle = &model.handle;
                format!(r#"{{"handle":"{handle}","gpu_bytes":{asked},"cache_pages":0}}"#)
            };
            let (free, held) = (budget - used, joined(self.models.iter().map(held)));
            let room = format!(
                r#""asked":{asked},"free":{free},"budget":{budget},"used":{used},"loaded_handles":[{held}]"#
            );
            return Err(refusal("insufficient_memory", &room));
        }
        let (_, weight) = file.split_at(file.len() - 4);
        let its_epoch = &digest(&handle)[..32];
        let loaded = Model {
            handle: handle.into(),
            identity: format!(r#"{identity},"backend_epoch":"{its_epoch}""#),
            weight: f32::from_le_bytes(weight.try_into().unwrap()),
        };
        let (identity, worker) = (loaded.identity.clone(), loaded.worker());
        self.models.push(loaded);
        let stats = self.stats();
        Ok(format!(
            r#"{{"handle":"{handle}","model":"{model}","input_encodings":["text_json"],"identity":{{{identity}}},"worker":{worker},"gpu_bytes":{asked},"stats":{stats}}}"#
        ))
    }

    fn model(&self, handle: &str) -> Result<&Model, String> {
        let named = self.models.iter().find(|model| model.handle == handle);
        named.ok_or_else(|| refusal("invalid_request", r#""detail":"no such handle""#))
    }

    /// The body of a final. `shown`: how many of the largest logits, and the ids whose logits, every probe shows.
    fn evaluates(
        &self,
        handle: &str,
        shown: (usize, &str),
        region: &str,
    ) -> Result<String, String> {
        let model = self.model(handle)?;
        let (probes, tasks) = region.split_once(r#"],"tasks":["#).unwrap_or_default();
        let (probes, tasks) = (Text::all(probes, true), Text::all(tasks, false));
        let [again, tasked] =
            [&probes, &tasks].map(|texts| joined(texts.iter().map(Text::recorded)));
        same(
            region,
            &format!(r#"{{"probes":[{again}],"tasks":[{tasked}]}}"#),
        )?;
        let probes = joined(probes.iter().map(|text| model.answers(text, Some(shown))));
        let tasks = joined(tasks.iter().map(|text| model.answers(text, None)));
        let (worker, stats) = (model.worker(), self.stats());
        Ok(format!(
            r#"{{"outcome":"done","model":"{handle}","worker":{worker},"probes":[{probes}],"tasks":[{tasks}],"stats":{stats},"scheduling":{SCHEDULING}}}"#
        ))
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, pins, each, _, config, socket] = &args[..] else {
        panic!("the pins, a model's bytes, serve, a config and a socket");
    };
    let config = fs::read_to_string(config).unwrap();
    let budget = config.strip_prefix(r#"{"mode":"device","gpu_budget_bytes":"#);
    let budget = budget
        .and_then(|rest| rest.strip_suffix('}'))
        .expect("a device's start");
    let mut device = Device {
        pins: pins.clone(),
        each: each.parse().unwrap(),
        budget: budget.parse().unwrap(),
        models: Vec::new(),
        region: None,
    };
    let listener = UnixListener::bind(socket).unwrap();
    fs::set_permissions(socket, Permissions::from_mode(0o600)).unwrap();
    println!("ready");
    let (mut host, _) = listener.accept().unwrap();
    while let Some((heard, file)) = hear(&mut host) {
        let answer = device.answers(&heard, &file);
        let (frames, refused) = match answer {
            Ok(frames) => (frames, false),
            Err(body) => (vec![("refused", body)], true),
        };
        let id = value(&heard, "request_id");
        let evaluated = !refused && value(&heard, "op") == "eval.run";
        for (seq, (op, body)) in frames.iter().enumerate() {
            let seq = if evaluated {
                format!(r#","seq":{seq}"#)
            } else {
                String::new()
            };
            let frame = format!(
                r#"{{"v":1,"op":"{op}","request_id":{id},"epoch":"{EPOCH}","body":{body}{seq}}}"#
            );
            host.write_all(&(frame.len() as u64).to_be_bytes()).unwrap();
            host.write_all(frame.as_bytes()).unwrap();
        }
        if value(&heard, "op") == "shutdown" {
            return;
        }
    }
}
