// SPDX-License-Identifier: Apache-2.0
//! Supervisor used by integration tests and run_specimen.sh. The worker
//! under test is always a separate executable, not this example.
#[path = "fixture.rs"]
mod fixture;
#[path = "oracle.rs"]
mod oracle;
use neon_decode::{client::Client, frame::{self, Frame, TEXT_JSON, CHAT_JSON}, ids_sha256,
                  keepsake::{model::Model, blake3}, sha256, transport};
use serde_json::{Value,json};
use std::{env,fs::{self,File},io::{BufRead,BufReader,Seek,SeekFrom},
    os::unix::{fs::DirBuilderExt,net::UnixStream}, path::{Path,PathBuf},
    process::{Child,Command,Stdio}, sync::atomic::{AtomicUsize,Ordering},time::Instant};

const TRAINING: &str = "moon over water.\n月夜猫。\n";
const SUFFIX: &str = " over water.\n月夜猫。\n";
const IDS: &[u32] = &[1,336,338,338,337,259,338,345,328,341,259,346,324,343,328,341,273,13,354,355,356,359,13,2];
const OFFICIAL: &str = "dce6ed012afd265b235debe829403760082fe992ad6046569a3b1d218678f3e6";

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = env::temp_dir().join(format!("ks-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }
    fn fd(&self, bytes: &[u8]) -> File {
        let file = transport::region(&self.0,bytes).unwrap();
        #[cfg(target_os = "linux")]
        let file = {
            use std::os::fd::AsRawFd;
            File::open(format!("/proc/self/fd/{}",file.as_raw_fd())).unwrap()
        };
        // Exercise offset-independent model reads on both platforms.
        let mut file = file;
        file.seek(SeekFrom::End(0)).unwrap();
        file
    }
    fn config(&self, c: &Value) -> PathBuf {
        let path = self.0.join("config.json");
        fs::write(&path,c.to_string()).unwrap();
        path
    }
    fn socket(&self) -> PathBuf { self.0.join("s") }
}
impl Drop for Dir {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn output(cmd: &mut Command) -> Value {
    let out = cmd.output().unwrap();
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

fn observe(bin: &Path, d: &Dir, bytes: &[u8], pages: usize) -> Value {
    let mut cfg = json!({"pages":pages,"model_fd":0,"input_encoding":TEXT_JSON});
    let pins = output(Command::new(bin).arg("observe").arg(d.config(&cfg)).stdin(d.fd(bytes)));
    let tagged = format!("blake3:{}",blake3::hash(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>());
    assert_eq!(pins["model"],tagged);
    assert_eq!(pins["tokenizer"],tagged);
    assert_eq!(pins["template"],"none");
    assert_eq!(pins["backend"],"cpu");
    let exe = sha256(&fs::read(bin).unwrap());
    assert_eq!(pins["kernel_sha256"],exe);
    assert!(pins["runtime"].as_str().unwrap().ends_with(&format!("/exe-sha256:{exe}")));
    cfg["pins"] = pins;
    cfg
}

fn no_bind(bin: &Path, d: &Dir, cfg: &Value, file: File) {
    let mut child = Command::new(bin).arg("serve").arg(d.config(cfg)).arg(d.socket())
        .stdin(file).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    if !line.is_empty() { let _ = child.kill(); }
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success() && line.is_empty() && !d.socket().exists(),"unexpected bind or ready");
}

struct Worker { child: Child, client: Client }
impl Worker {
    fn start(bin: &Path, d: &Dir, cfg: &Value, file: File) -> Self {
        let mut child = Command::new(bin).arg("serve").arg(d.config(cfg)).arg(d.socket())
            .stdin(file).stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        assert_eq!(line.trim(),"ready");
        let client = Client::connect(&d.socket()).unwrap();
        let hello = &client.hello;
        assert_eq!(hello["capabilities"]["input_encodings"],json!([TEXT_JSON]));
        assert_eq!(hello["worker"]["backend"],"cpu");
        assert_eq!(hello["model"],cfg["pins"]["model"]);
        let mut identity = cfg["pins"].clone();
        identity["backend_epoch"] = json!(client.epoch);
        assert_eq!(hello["worker"]["identity"],identity);
        Self { child,client }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if self.client.ask("shutdown",json!({}),None).is_err() { let _ = self.child.kill(); }
        let status = self.child.wait().unwrap();
        if !std::thread::panicking() { assert!(status.success()); }
    }
}

fn qualify(bin: &Path, d: &Dir, cfg: &Value, client: &Client) -> Value {
    let result = output(Command::new(bin).arg("qualify").arg(d.config(cfg)).arg(d.socket()));
    let call = &result["usage"]["inference_calls"][0];
    assert_eq!(call["worker"],client.hello["worker"]);
    assert_eq!(call["output_tokens"],1);
    assert_eq!(result["usage"]["prompt_tokens"],1);
    assert!(result.get("token_ids").is_none());
    result
}

// Read the very first frame ourselves: a terminal error after accepted,
// or a refusal echoing any piece of input, must not satisfy these tests.
fn refused(d: &Dir, c: &Client, encoding: &str, bytes: &[u8], params: Value, code: &str) {
    let s = UnixStream::connect(d.socket()).unwrap();
    let file = transport::region(&d.0,bytes).unwrap();
    let body = json!({"input":frame::region(7,bytes.len() as u64,encoding),"params":params,"stream":true});
    transport::send(&s,&Frame::new("generate",7,body).at(&c.epoch),Some(&file)).unwrap();
    let (first,fd) = transport::recv(&s).unwrap().unwrap();
    assert!(fd.is_none());
    assert_eq!(first,Frame::new("refused",7,json!({"code":code,"message":code})).at(&c.epoch));
}

fn negatives(d: &Dir, c: &Client) -> Value {
    let cases: &[(&str,&[u8])] = &[
        ("oov",r#"{"text":"secretΩ"}"#.as_bytes()),
        ("literal_marker",r#"{"text":"secret▁"}"#.as_bytes()),
        ("malformed_utf8",b"{\"text\":\"secret\xff\"}"),
        ("second_key",br#"{"text":"secret","more":1}"#),
        ("duplicate_key",br#"{"text":"secret","text":""}"#),
        ("missing_text",b"{}"),("array",br#"["secret"]"#),("not_string",br#"{"text":1}"#),
    ];
    for &(_,bytes) in cases { refused(d,c,TEXT_JSON,bytes,json!({}),"invalid_input"); }
    let text = br#"{"text":"moon"}"#;
    refused(d,c,CHAT_JSON,br#"{"messages":[]}"#,json!({}),"unsupported_encoding");
    refused(d,c,TEXT_JSON,text,json!({"max_tokens":508}),"invalid_input");
    refused(d,c,TEXT_JSON,text,json!({"max_tokens":u64::MAX}),"invalid_input");
    let bad = [json!({"n":1}),json!({"model":"wrong"}),json!({"model":null}),json!({"top_p":0}),
        json!({"top_p":1.1}),json!({"top_k":-1}),json!({"top_k":1.5}),json!({"temperature":-1}),
        json!({"temperature":null}),json!({"min_p":0.1}),json!({"max_tokens":0}),json!({"seed":-1}),
        json!({"max_tokens":1.5}),json!({"return_token_ids":1}),json!({"seed":"0"}),json!([])];
    for p in &bad { refused(d,c,TEXT_JSON,text,p.clone(),"invalid_request"); }
    json!({"invalid_input":cases.iter().map(|c|c.0).collect::<Vec<_>>(),"invalid_request":bad,
           "context_overflow":true,"unsupported_encoding":true,"first_frame_only":true})
}

fn greedy(c: &Client, prefix: &str, stream: bool, suffix: &str, ids: &[u32]) -> Value {
    let mut chunks = String::new();
    let mut first = 0;
    let answer = c.generate_with(&json!({"text":prefix}),
        json!({"temperature":0,"max_tokens":32,"return_token_ids":true}),None,None,stream,|e| {
            if e.op == "first_token" { first += 1; }
            if e.op == "token" {
                let piece = e.body["text"].as_str().unwrap();
                assert!(!piece.is_empty());
                chunks.push_str(piece);
            }
        }).unwrap();
    assert_eq!(first,1);
    assert_eq!(chunks,if stream { suffix } else { "" });
    assert_eq!(answer["message"]["content"],suffix);
    assert_eq!(answer["token_ids"],json!(ids));
    assert_eq!(answer["usage"]["completion_tokens"],ids.len());
    assert_eq!(answer["timings"]["predicted_n"],ids.len());
    let call = &answer["usage"]["inference_calls"][0];
    assert_eq!(call["output_tokens"],ids.len());
    assert_eq!(call["worker"],c.hello["worker"]);
    assert_eq!(answer["finish_reason"],"stop");
    assert_eq!(call["end_reason"],"stop");
    answer
}

fn benchmark(c: &Client, expected: &Value) -> Value {
    let mut elapsed = Vec::new();
    for _ in 0..7 {
        let start = Instant::now();
        let r = c.generate(&json!({"text":"moon"}),
            json!({"temperature":0,"max_tokens":32,"return_token_ids":true}),None).unwrap();
        elapsed.push(start.elapsed().as_secs_f64());
        assert_eq!(r["token_ids"],expected["token_ids"]);
    }
    elapsed.sort_by(f64::total_cmp);
    let tokens = expected["usage"]["completion_tokens"].as_u64().unwrap();
    json!({"method":"warm worker; median of 7 wire calls including prefill and EOS",
        "tokens":tokens,"seconds_sorted":elapsed,"tok_s":tokens as f64 / elapsed[3]})
}

// --fixture generates the reference topology, not a claim of the official file digest.
pub fn run(bin: &Path, source: Option<&Path>, timed: bool) -> Value {
    let d = Dir::new();
    let bytes = source.map_or_else(fixture::moon,|p| fs::read(p).unwrap());
    let digest = sha256(&bytes);
    let model = Model::parse(&bytes).unwrap();
    assert_eq!(model.encode(TRAINING).unwrap(),&IDS[..IDS.len()-1]);
    assert_eq!(model.encode(" <s>  月\n").unwrap(),[1,259,287,342,289,259,259,354,13]);
    let cfg = observe(bin,&d,&bytes,2);
    if digest == OFFICIAL {
        assert_eq!(cfg["pins"]["model"],"blake3:afbfeda3aeac1e7f981c9238abdf6df2b53556542c856ec0891faaecc6f0750a");
    }
    let mut flipped = bytes.clone();
    *flipped.last_mut().unwrap() ^= 1;
    no_bind(bin,&d,&cfg,d.fd(&flipped));
    let w = Worker::start(bin,&d,&cfg,d.fd(&bytes));
    let c = &w.client;
    let probe = qualify(bin,&d,&cfg,c);
    let moon = greedy(c,"moon",false,SUFFIX,&IDS[5..]);
    assert_eq!(moon["prompt_ids_sha256"],ids_sha256(&IDS[..5]));
    greedy(c,"moon",true,SUFFIX,&IDS[5..]);
    let mut samples = Vec::new();
    for seed in [35,36,35] {
        let params = json!({"max_tokens":12,"temperature":2.0,"top_k":5,"top_p":1.0,
                            "seed":seed,"return_token_ids":true});
        let a = c.generate(&json!({"text":"moon"}),params.clone(),None).unwrap();
        let ids = a["token_ids"].as_array().unwrap();
        assert!(!ids.is_empty() && ids.len() <= 12);
        assert_eq!(a["usage"]["completion_tokens"],ids.len());
        let eos = ids.last() == Some(&json!(2));
        assert!(eos || ids.len()==12);
        assert_eq!(a["finish_reason"],if eos { "stop" } else { "length" });
        samples.push(json!({"params":params,"answer":a}));
    }
    for field in ["token_ids","message"] {
        assert_eq!(samples[0]["answer"][field],samples[2]["answer"][field]);
    }
    assert_ne!(samples[0]["answer"]["token_ids"],samples[1]["answer"]["token_ids"]);
    let empty = greedy(c,"",false,TRAINING,&IDS[1..]);
    let refusals = negatives(&d,c);
    let one = c.generate(&json!({"text":"moon"}),json!({"model":c.hello["model"],"min_p":0}),None).unwrap();
    assert_eq!(one["message"]["content"]," ");
    assert_eq!(one["finish_reason"],"length");
    assert_eq!(one["usage"]["inference_calls"][0]["end_reason"],"length");
    assert!(one.get("token_ids").is_none());
    let speed = timed.then(|| benchmark(c,&moon));
    c.ask("drain",json!({}),None).unwrap();
    let hello = c.hello.clone();
    drop(w);
    let parity = oracle::compare(&d.0,source,&bytes,&model,&samples);
    json!({"kind":if source.is_some() { "provided" } else { "rust-fixture" },
           "official_sample":digest==OFFICIAL,"bytes":bytes.len(),"sha256":digest,
           "pins":cfg["pins"],"hello":hello,"qualify":probe,"moon":moon,"seeded":samples,
           "empty":empty,"refused":refusals,"flipped_no_bind_no_ready":true,
           "speed":speed,"llama_cpp":parity})
}

pub fn edge_cases(bin: &Path) {
    let d = Dir::new();
    let bytes = fixture::constant(2);
    let mut cfg = observe(bin,&d,&bytes,1);
    for key in ["model","tokenizer","template","runtime","features","library_version","kernel_sha256","backend"] {
        let mut bad = cfg.clone();
        bad["pins"][key] = json!("wrong");
        no_bind(bin,&d,&bad,d.fd(&bytes));
    }
    // A read-write file is unacceptable even when the pinned bytes match.
    let rw = d.0.join("writable");
    fs::write(&rw,&bytes).unwrap();
    no_bind(bin,&d,&cfg,File::options().read(true).write(true).open(&rw).unwrap());
    no_bind(bin,&d,&cfg,File::open(&d.0).unwrap());
    #[cfg(target_os = "linux")]
    {
        use std::{io::Write, os::fd::{AsRawFd,FromRawFd}};
        let raw = unsafe { libc::memfd_create(c"test".as_ptr(),libc::MFD_ALLOW_SEALING) };
        assert!(raw >= 0);
        let mut file = unsafe { File::from_raw_fd(raw) };
        file.write_all(&bytes).unwrap();
        let ro = File::open(format!("/proc/self/fd/{}",file.as_raw_fd())).unwrap();
        no_bind(bin,&d,&cfg,ro);
    }
    for field in ["model","tokenizer"] { cfg["pins"][field] = json!(format!("sha256:{}",sha256(&bytes))); }
    let w = Worker::start(bin,&d,&cfg,d.fd(&bytes));
    let probe = qualify(bin,&d,&cfg,&w.client);
    assert_eq!(probe["message"]["content"],"");
    assert_eq!(probe["finish_reason"],"stop");
    greedy(&w.client,"",true,"",&[2]);
    refused(&d,&w.client,TEXT_JSON,br#"{"text":""}"#,json!({"max_tokens":256}),"invalid_input");
    let exact = w.client.generate(&json!({"text":""}),json!({"max_tokens":255}),None).unwrap();
    assert_eq!(exact["finish_reason"],"stop");
    drop(w);
    for byte in [0xff,0xe6] { // malformed and incomplete output UTF-8, respectively
        let bytes = fixture::constant(3+byte);
        let cfg = observe(bin,&d,&bytes,2);
        let w = Worker::start(bin,&d,&cfg,d.fd(&bytes));
        refused(&d,&w.client,TEXT_JSON,br#"{"text":""}"#,json!({}),"invalid_input");
    }
}

#[cfg(test)]
pub fn chat_cross_encoding(bin: &Path) {
    let d = Dir::new();
    let mut cfg = json!({"pages":2,"input_encoding":CHAT_JSON});
    cfg["pins"] = output(Command::new(bin).arg("observe").arg(d.config(&cfg)));
    let mut child = Command::new(bin).arg("serve").arg(d.config(&cfg)).arg(d.socket())
        .stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    assert_eq!(line.trim(),"ready");
    let w = Worker {child,client:Client::connect(&d.socket()).unwrap()};
    refused(&d,&w.client,TEXT_JSON,br#"{"text":""}"#,json!({}),"unsupported_encoding");
}

// A peer returning plausible text but no sampled ID must not qualify. Also
// inspect the actual on-wire probe (byte count, epoch, parameters and stream).
#[cfg(test)]
pub fn qualification_contract() {
    use std::os::unix::net::UnixListener;
    let d = Dir::new();
    let listener = UnixListener::bind(d.socket()).unwrap();
    let epoch = "ab".repeat(16);
    let digest = format!("blake3:{}","a".repeat(64));
    let pins = json!({"model":digest,"tokenizer":digest,"template":"none","backend":"cpu",
        "features":neon_decode::identity::features(),"kernel_sha256":"b".repeat(64),
        "library_version":"keepsake-f32/1","runtime":format!("neon-decode/{}/{}/cpu/keepsake-f32/1/kernel-sha256:{2}/exe-sha256:{2}",
            env!("CARGO_PKG_VERSION"),neon_decode::identity::features(),"b".repeat(64))});
    let mut identity = pins.clone();
    identity["backend_epoch"] = json!(epoch);
    let worker = json!({"kind":"neon-decode","backend":"cpu","identity":identity});
    let hello = json!({"schema":1,"worker":worker,"epoch":epoch,"model":digest,
        "capabilities":{"input_encodings":[TEXT_JSON]}});
    let peer = std::thread::spawn(move || {
        let (s,_) = listener.accept().unwrap();
        let (req,_) = transport::recv(&s).unwrap().unwrap();
        transport::send(&s,&Frame::new("hello",req.request_id,hello).at(&epoch),None).unwrap();
        for case in 0..3 {
            let (s,_) = listener.accept().unwrap();
            let (req,fd) = transport::recv(&s).unwrap().unwrap();
            assert_eq!(req.epoch.as_ref(),Some(&epoch));
            assert_eq!(req.op,"generate");
            assert_eq!(req.body["stream"],false);
            assert_eq!(req.body["params"],json!({"temperature":0,"max_tokens":1}));
            assert_eq!(frame::region_len(&req.body["input"],TEXT_JSON).unwrap(),11);
            assert_eq!(transport::read_region(fd.unwrap(),11,11).unwrap().as_slice(),br#"{"text":""}"#);
            let mut receipt = worker.clone();
            if case == 1 { receipt["identity"]["backend_epoch"] = json!("ff".repeat(16)); }
            let answer = json!({"outcome":"done","message":{"content":if case == 0 { "yes" } else { "" }},
                "finish_reason":"stop","usage":{"inference_calls":[{"output_tokens":if case==0 {0} else {1},"worker":receipt}]}});
            for (i,op) in ["accepted","admitted","first_token","final"].into_iter().enumerate() {
                let mut event = Frame::new(op,req.request_id,if i==3 {answer.clone()} else {json!({})}).at(&epoch);
                event.seq = Some(i as u64);
                transport::send(&s,&event,None).unwrap();
            }
        }
    });
    let client = Client::connect(&d.socket()).unwrap();
    assert!(client.qualify(&pins).is_err());
    assert!(client.qualify(&pins).is_err());
    client.qualify(&pins).unwrap();
    peer.join().unwrap();
}

#[allow(dead_code)]
pub fn dump_fixture(path: &Path) {
    fs::write(path, fixture::moon()).unwrap();
}

#[allow(dead_code)]
pub fn fence_client(bin: &Path, cfg_path: &Path, sock_path: &Path) {
    let client = Client::connect(sock_path).unwrap();
    let q_res = output(Command::new(bin).arg("qualify").arg(cfg_path).arg(sock_path));
    let q_call = &q_res["usage"]["inference_calls"][0];
    assert_eq!(q_call["worker"], client.hello["worker"]);
    assert_eq!(q_call["output_tokens"], 1);
    assert_eq!(q_res["usage"]["prompt_tokens"], 1);
    assert!(q_res.get("token_ids").is_none());
    let r = client
        .generate(
            &json!({"text":"moon"}),
            json!({"temperature":0,"max_tokens":32,"return_token_ids":true}),
            None,
        )
        .unwrap();
    assert_eq!(r["token_ids"], json!(&IDS[5..]));
    client.ask("drain", json!({}), None).unwrap();
    client.ask("shutdown", json!({}), None).unwrap();
}

#[allow(dead_code)]
pub fn benchmark_30m(bin: &Path) -> Value {
    let d = Dir::new();
    let (bytes, params) = fixture::random_30m();
    let digest = sha256(&bytes);
    let cfg = observe(bin, &d, &bytes, 2);
    let w = Worker::start(bin, &d, &cfg, d.fd(&bytes));
    let c = &w.client;
    let _ = qualify(bin, &d, &cfg, c);
    let warm = c
        .generate(
            &json!({"text":"moon"}),
            json!({"temperature":0,"max_tokens":16,"return_token_ids":true}),
            None,
        )
        .unwrap();
    let expected_ids = warm["token_ids"].clone();
    let tokens = warm["usage"]["completion_tokens"].as_u64().unwrap();
    assert_eq!(tokens, 16);
    let mut elapsed = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let r = c
            .generate(
                &json!({"text":"moon"}),
                json!({"temperature":0,"max_tokens":16,"return_token_ids":true}),
                None,
            )
            .unwrap();
        elapsed.push(start.elapsed().as_secs_f64());
        assert_eq!(r["token_ids"], expected_ids);
    }
    elapsed.sort_by(f64::total_cmp);
    c.ask("drain", json!({}), None).unwrap();
    drop(w);
    json!({
        "params": params,
        "bytes": bytes.len(),
        "sha256": digest,
        "pins": cfg["pins"],
        "method": "warm worker; median of 5 wire calls (16 greedy tokens including prefill)",
        "tokens": tokens,
        "token_ids": expected_ids,
        "seconds_sorted": elapsed,
        "tok_s": tokens as f64 / elapsed[2],
    })
}

/// On Linux, launch `observe` and `serve` exactly as the Engine does:
/// `execveat` on a sealed `memfd` with an empty path, an empty environment,
/// and every descriptor above 2 closed at exec.
#[cfg(target_os = "linux")]
#[allow(dead_code)]
pub fn run_sealed_memfd_execveat(bin: &Path, source: Option<&Path>) -> Value {
    use std::{
        ffi::CString,
        io::{Read, Write},
        os::fd::{AsRawFd, FromRawFd, RawFd},
    };

    fn sealed_exe_memfd(bin: &Path) -> (File, String) {
        let exe_bytes = fs::read(bin).unwrap();
        let exe_sha = sha256(&exe_bytes);
        let raw = unsafe {
            libc::memfd_create(
                c"neon-decode-exec".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        assert!(raw >= 0, "memfd_create failed");
        let mut f = unsafe { File::from_raw_fd(raw) };
        f.write_all(&exe_bytes).unwrap();
        let seals =
            libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;
        assert_eq!(
            unsafe { libc::fcntl(f.as_raw_fd(), libc::F_ADD_SEALS, seals) },
            0,
            "F_ADD_SEALS failed"
        );
        // Reopen read-only and close the writable descriptor so Linux execveat
        // does not fail with ETXTBSY (exact Engine launch sequence).
        let ro = File::open(format!("/proc/self/fd/{}", f.as_raw_fd())).unwrap();
        drop(f);
        (ro, exe_sha)
    }

    fn open_fds_above_2() -> Vec<libc::c_int> {
        let mut fds = Vec::new();
        if let Ok(entries) = fs::read_dir("/proc/self/fd") {
            for entry in entries.flatten() {
                if let Some(s) = entry.file_name().to_str() {
                    if let Ok(fd) = s.parse::<libc::c_int>() {
                        if fd > 2 {
                            fds.push(fd);
                        }
                    }
                }
            }
        }
        fds.sort_unstable();
        fds.dedup();
        fds
    }

    fn spawn_memfd(mfd: RawFd, args: &[&str], stdin_file: File) -> (libc::pid_t, File, File) {
        let mut out_pipe = [0i32; 2];
        let mut err_pipe = [0i32; 2];
        assert_eq!(unsafe { libc::pipe2(out_pipe.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
        assert_eq!(unsafe { libc::pipe2(err_pipe.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
        let mut c_args: Vec<CString> = Vec::with_capacity(args.len() + 1);
        c_args.push(CString::new("neon-decode").unwrap());
        for &a in args {
            c_args.push(CString::new(a).unwrap());
        }
        let mut argv: Vec<*const libc::c_char> = c_args.iter().map(|s| s.as_ptr()).collect();
        argv.push(std::ptr::null());
        let empty_env: [*const libc::c_char; 1] = [std::ptr::null()];
        let extra_fds = open_fds_above_2();
        let in_fd = stdin_file.as_raw_fd();
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0, "fork failed");
        if pid == 0 {
            unsafe {
                if libc::dup2(in_fd, 0) < 0 {
                    libc::_exit(120);
                }
                if libc::dup2(out_pipe[1], 1) < 0 {
                    libc::_exit(121);
                }
                if libc::dup2(err_pipe[1], 2) < 0 {
                    libc::_exit(122);
                }
                for &fd in &extra_fds {
                    if fd != mfd {
                        libc::close(fd);
                    }
                }
                for fd in 3..=256 {
                    if fd != mfd {
                        libc::close(fd);
                    }
                }
                libc::syscall(
                    libc::SYS_execveat,
                    mfd as libc::c_long,
                    c"".as_ptr(),
                    argv.as_ptr(),
                    empty_env.as_ptr(),
                    libc::AT_EMPTY_PATH as libc::c_long,
                );
                libc::_exit(127);
            }
        }
        drop(stdin_file);
        unsafe {
            libc::close(out_pipe[1]);
            libc::close(err_pipe[1]);
        }
        let stdout_r = unsafe { File::from_raw_fd(out_pipe[0]) };
        let stderr_r = unsafe { File::from_raw_fd(err_pipe[0]) };
        (pid, stdout_r, stderr_r)
    }

    fn wait_ok(pid: libc::pid_t, mut stderr_r: File, label: &str) {
        let mut err = String::new();
        let _ = stderr_r.read_to_string(&mut err);
        let mut status: libc::c_int = 0;
        assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
        assert!(
            libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0,
            "{label} under sealed memfd execveat failed (status={status}): {err}"
        );
    }

    let d = Dir::new();
    let bytes = source.map_or_else(fixture::moon, |p| fs::read(p).unwrap());
    let (exe_file, exe_sha) = sealed_exe_memfd(bin);
    let mfd = exe_file.as_raw_fd();

    // 1. observe via sealed memfd execveat
    let mut cfg = json!({"pages":2,"model_fd":0,"input_encoding":TEXT_JSON});
    let cfg_path = d.config(&cfg);
    let (opid, mut o_out, o_err) =
        spawn_memfd(mfd, &["observe", cfg_path.to_str().unwrap()], d.fd(&bytes));
    let mut out_bytes = Vec::new();
    o_out.read_to_end(&mut out_bytes).unwrap();
    wait_ok(opid, o_err, "observe");
    let pins: Value = serde_json::from_slice(&out_bytes).unwrap();
    assert_eq!(pins["kernel_sha256"], exe_sha);
    assert!(pins["runtime"]
        .as_str()
        .unwrap()
        .ends_with(&format!("/exe-sha256:{exe_sha}")));
    assert_eq!(pins["backend"], "cpu");
    cfg["pins"] = pins;

    // 2. serve via sealed memfd execveat
    let cfg_path2 = d.config(&cfg);
    let sock_path = d.socket();
    let (spid, s_out, s_err) = spawn_memfd(
        mfd,
        &[
            "serve",
            cfg_path2.to_str().unwrap(),
            sock_path.to_str().unwrap(),
        ],
        d.fd(&bytes),
    );
    let mut line = String::new();
    BufReader::new(s_out).read_line(&mut line).unwrap();
    if line.trim() != "ready" {
        let _ = unsafe { libc::kill(spid, libc::SIGKILL) };
        let mut err = String::new();
        let mut s_err = s_err;
        let _ = s_err.read_to_string(&mut err);
        let mut status: libc::c_int = 0;
        let _ = unsafe { libc::waitpid(spid, &mut status, 0) };
        panic!("serve did not print ready under memfd execveat (line={line:?}, stderr={err})");
    }
    let client = Client::connect(&sock_path).unwrap();
    assert_eq!(client.hello["worker"]["backend"], "cpu");
    assert_eq!(client.hello["model"], cfg["pins"]["model"]);
    // 3. qualify via sealed memfd execveat (exercises the binary's own qualify verb & features)
    let (qpid, mut q_out, q_err) = spawn_memfd(
        mfd,
        &[
            "qualify",
            cfg_path2.to_str().unwrap(),
            sock_path.to_str().unwrap(),
        ],
        File::open("/dev/null").unwrap(),
    );
    let mut q_bytes = Vec::new();
    q_out.read_to_end(&mut q_bytes).unwrap();
    wait_ok(qpid, q_err, "qualify");
    let q_res: Value = serde_json::from_slice(&q_bytes).unwrap();
    let q_call = &q_res["usage"]["inference_calls"][0];
    assert_eq!(q_call["worker"], client.hello["worker"]);
    assert_eq!(q_call["output_tokens"], 1);
    assert_eq!(q_res["usage"]["prompt_tokens"], 1);
    assert!(q_res.get("token_ids").is_none());
    let moon = greedy(&client, "moon", false, SUFFIX, &IDS[5..]);
    assert_eq!(moon["prompt_ids_sha256"], ids_sha256(&IDS[..5]));
    greedy(&client, "moon", true, SUFFIX, &IDS[5..]);
    greedy(&client, "", false, TRAINING, &IDS[1..]);
    let _ = negatives(&d, &client);
    client.ask("drain", json!({}), None).unwrap();
    client.ask("shutdown", json!({}), None).unwrap();
    wait_ok(spid, s_err, "serve");
    drop(exe_file);

    json!({
        "ok": true,
        "exe_sha256": exe_sha,
        "verbs": ["observe", "serve", "qualify"],
        "empty_path": true,
        "empty_env": true,
        "closed_fds_above_2": true
    })
}
