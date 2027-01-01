//! Exercises the shipped executable over Unix sockets.
use neon_decode::{client::Client, frame::{self, Frame}, ids_sha256, prompt::{Config, Prompt, source},
                  sha256, transport};
use serde_json::{Value, json};
use std::{fs, process::Command, sync::Arc};
#[cfg(feature = "mini")]
#[path = "worker/mini.rs"]
mod mini;
#[path = "support/worker.rs"]
mod support;
use support::{Dir as Directory, Worker, BIN};

#[test]
fn invalid_cli_options_and_configurations_fail_before_bind() {
    let dir = Directory::new();
    let fail = |args: &str| {
        let out = Command::new(BIN).current_dir(&dir.0).args(args.split_whitespace()).output().unwrap();
        assert!(!out.status.success() && !dir.socket().exists(), "{args}");
        String::from_utf8(out.stderr).unwrap()
    };
    for option in ["", "=", " -1", "=+64", "=64M", "=99999999999999999999999999"] {
        assert!(fail(&format!("serve config.json s --packed-bytes-at-most{option}")).contains("--packed-bytes-at-most"));
    }
    for args in [
        "serve --packed-bytes-at-most 0 --packed-bytes-at-most 1 config.json s",
        "serve --unknown-flag config.json s",
        "qualify --packed-bytes-at-most 0 config.json s",
        "--execution qualify config.json s",
        "qualify config.json s --execution",
        "--execution self-check-room-turn",
        "self-check-metal --execution",
        "observe --execution=1 config.json",
        "--execution",
        "observe --execution config.json extra",
    ] {
        let message = fail(args);
        assert!(message.contains("--") || message.contains("usage"), "{args}: {message}");
    }
    for args in ["--execution --execution observe config.json", "observe --execution config.json --execution"] {
        assert!(fail(args).contains("duplicate --execution"));
    }
    assert!(fail("").contains("[--execution] observe CONFIG"));
    for data in [
        r#"{"mode":"device","index":{"pages":1}}"#,
        r#"{"mode":"device","unknown":1}"#,
        r#"{"mode":"device","index":{},"unknown":1}"#,
        "not json",
    ] {
        fs::write(dir.0.join("config.json"), data).unwrap();
        let message = fail("observe config.json");
        assert!(!message.contains("mode: device supports serve only"), "{data}: {message}");
    }
}

const BINDING: &str = "abababababababababababababababababababababababababababababababab";

impl Directory {
    fn pin(&self, mut config: Value) -> Value {
        let path=self.config(&config);
        config["pins"] = support::process::output(Command::new(BIN).arg("observe").arg(&path));
        fs::write(path,config.to_string()).unwrap();
        config
    }
    fn start(self:&Arc<Self>) -> Worker {
        self.launch(&mut Command::new(BIN), &self.0.join("config.json"))
    }
}

fn chat() -> Value { json!({"messages":[{"role":"user","content":"Reply with one word."}]}) }
fn params() -> Value {
    json!({"max_tokens":24,"temperature":0,"return_token_ids":true,"chat_template_kwargs":{"enable_thinking":false}})
}
fn create(c: &Client) -> Value {
    let (reply,_) = c.ask("session.create",json!({"binding":BINDING,"op_id":1}),None).unwrap();
    assert_eq!(reply["generation"],0);
    reply["handle"].clone()
}
fn base(h: &Value, id: u64, generation: u64) -> Value {
    json!({"binding":BINDING,"handle":h,"op_id":id,"generation":generation})
}
fn publish(c: &Client, h: &Value, point: &Value) {
    let mut commit = base(h,4,0);
    commit["publish"] = json!(true);
    commit["staged"] = point["digest"].clone();
    for _ in 0..2 { // retry exactly the same op after generation changed
        let (done,_) = c.ask("session.checkpoint",commit.clone(),None).unwrap();
        assert_eq!(done["ready"],true);
        assert_eq!(done["generation"],1);
        assert_eq!(&done["checkpoint"],point);
    }
}
fn continuation(c: &Client, h: &Value, point: &Value, next: &Value) -> Value {
    let mut fork = base(h,6,1);
    fork["expected"] = point.clone();
    fork["canonical_messages"] = json!(2);
    let bytes = serde_json::to_vec(next).unwrap();
    let (branch,_) = c.ask("session.fork",fork,Some(&bytes)).unwrap();
    assert_eq!(branch["frontier_tokens"],point["frontier_tokens"]);
    assert!(branch["frontier_tokens"].as_u64().unwrap()>0);
    let fields = json!({"handle":h,"binding":BINDING,"branch":branch["branch"],"op_id":7});
    c.generate(next,params(),Some(fields)).unwrap()
}

#[test]
fn fresh_process_snapshot_continuation() {
    let dir = Directory::new();
    let pinned = dir.pin(json!({"pages":128,"drafting":true}));
    let first = dir.start();
    let c = &first.client;
    let epoch = c.epoch.clone();
    assert_eq!(c.hello["worker"]["backend"],"ref-stub");
    assert_eq!(c.hello["worker"]["identity"]["draft_kind"],"mtp");
    assert_eq!(c.hello["capabilities"]["sessions"]["minor"],2);
    assert_eq!(c.hello["capabilities"]["token_ids"],true);
    assert_eq!(c.hello["capabilities"]["input_encodings"],json!(["chat_json"]));
    let probe = c.qualify(&pinned["pins"]).unwrap();
    assert!(probe.get("token_ids").is_none() && probe.get("prompt_ids_sha256").is_none());
    let generated = c.generate(&chat(),params(),None).unwrap();
    assert_eq!(generated["token_ids"].as_array().unwrap().len(),24);
    assert_eq!(generated["timings"]["predicted_n"],24);
    assert_eq!(generated["usage"]["inference_calls"][0]["drafts_proposed"],generated["timings"]["draft_n"]);
    let mut history = chat();
    history["messages"].as_array_mut().unwrap().push(generated["message"].clone());
    let data = serde_json::to_vec(&history).unwrap();
    let h = create(c);
    let mut append = base(&h,2,0);
    append["head"] = json!("turn-one");
    let (a,_) = c.ask("session.append",append,Some(&data)).unwrap();
    let (stage,_) = c.ask("session.suffix_commit",base(&h,3,0),None).unwrap();
    let point = &stage["staged"];
    assert_eq!(point["frontier_tokens"],a["staged_tokens"]);
    publish(c,&h,point);
    let mut export = base(&h,5,1);
    export["checkpoint"] = point.clone();
    let (receipt,region) = c.ask("session.export",export.clone(),None).unwrap();
    let payload = region.unwrap();
    assert_eq!(&payload[..4],b"OIRS");
    assert_eq!(c.ask("session.export",export,None).unwrap().1.unwrap(),payload);
    let mut next = history;
    next["messages"].as_array_mut().unwrap().push(json!({"role":"user","content":"Again!"}));
    let uninterrupted = continuation(c,&h,point,&next);
    let cold = c.generate(&next,params(),None).unwrap();
    assert_eq!(cold["token_ids"], uninterrupted["token_ids"]);
    drop(first); // wait for exit; no cache or incarnation can survive
    let second = dir.start();
    let c = &second.client;
    assert_ne!(epoch,c.epoch);
    let h = create(c);
    let mut import = base(&h,2,0);
    for k in ["checkpoint","snapshot_sha256","snapshot_bytes"] { import[k] = receipt[k].clone(); }
    let mut damaged = payload.clone();
    *damaged.last_mut().unwrap() ^= 1;
    assert!(c.ask("session.import",import.clone(),Some(&damaged)).is_err());
    let mut rehashed = import.clone();
    rehashed["snapshot_sha256"] = json!(sha256(&damaged));
    assert!(c.ask("session.import",rehashed,Some(&damaged)).is_err());
    // Even a valid canonical region with a matching transport hash is wrong
    // if any compatibility field belongs to a different worker or layout.
    let len = u64::from_le_bytes(payload[8..16].try_into().unwrap()) as usize;
    let header: Value = serde_json::from_slice(&payload[16..16+len]).unwrap();
    let compat = &header["compatibility"];
    let (metadata,tensors) = neon_decode::snapshot::decode(&payload,compat,&[]).unwrap();
    for key in ["model","tokenizer","template","runtime","features","backend","state_kinds","draft_kind"] {
        let mut other = compat.clone();
        other[key] = json!("other");
        let bytes = neon_decode::snapshot::encode(&other,&metadata,&tensors,&[]).unwrap();
        let mut wrong = import.clone();
        wrong["snapshot_sha256"] = json!(sha256(&bytes));
        wrong["snapshot_bytes"] = json!(bytes.len());
        let error = c.ask("session.import",wrong,Some(&bytes)).unwrap_err();
        assert!(error.contains("snapshot_incompatible"),"{key}: {error}");
    }
    assert_eq!(c.ask("stats",json!({}),None).unwrap().0["cache_pages"],0);
    let (staged,_) = c.ask("session.import",import,Some(&payload)).unwrap();
    assert_eq!(&staged["staged"],point);
    publish(c,&h,point);
    let replay = continuation(c,&h,point,&next);
    assert_eq!(uninterrupted["token_ids"],replay["token_ids"]);
    assert_eq!(uninterrupted["prompt_ids_sha256"],replay["prompt_ids_sha256"]);
    println!("snapshot={} resumed={}",receipt["snapshot_sha256"],replay["token_ids"]);
    c.ask("session.drop",base(&h,8,1),None).unwrap();
    assert_eq!(c.ask("stats",json!({}),None).unwrap().0["cache_pages"],0);
}

#[test]
fn pin_mismatch_stays_down_before_bind() {
    let dir = Directory::new();
    let pinned = dir.pin(json!({"pages":1,"drafting":true}));
    let features = neon_decode::identity::features();
    assert_eq!(pinned["pins"]["features"], features);
    assert!(pinned["pins"]["runtime"].as_str().unwrap().starts_with(&format!(
        "neon-decode/{}/{features}/ref-stub/", env!("CARGO_PKG_VERSION"))));
    for k in ["features","runtime","library_version","draft_kind","draft_weights_digest","kernel_sha256"] {
        let mut bad = pinned.clone();
        bad["pins"][k] = json!("wrong");
        let reason = dir.reject_before_bind(Command::new(BIN).arg("serve"), &bad);
        assert!(reason.contains(k), "{k}: {reason}");
    }
}

#[test]
fn cancellation_telemetry_and_refusals() {
    let dir = Directory::new();
    dir.pin(json!({"pages":512}));
    let w = dir.start();
    let c = &w.client;
    let result = c.generate(&chat(),params(),None).unwrap();
    let receipt = &result["usage"]["inference_calls"][0];
    assert!(receipt.get("drafts_proposed").is_none());
    assert!(result["timings"].get("draft_n_accepted").is_none());
    for key in ["cold_start_ms","rss_resting_bytes","binary_bytes"] {
        assert!(!c.hello.to_string().contains(key));
        assert!(!c.ask("stats",json!({}),None).unwrap().0.to_string().contains(key));
    }
    let s = w.connect();
    let bytes = serde_json::to_vec(&chat()).unwrap();
    let fd = transport::region(&dir.0,&bytes).unwrap();
    let mut b = frame::generate_body(8,bytes.len() as u64,json!({"max_tokens":65536}),true,None);
    let send = |op:&str,b:Value,fd:Option<&fs::File>| {
        transport::send(&s,&Frame::new(op,8,b).at(&c.epoch),fd).unwrap();
    };
    let read = || {
        let (f, fd) = transport::recv(&s).unwrap().unwrap();
        assert!(fd.is_none());
        assert_eq!((f.request_id, f.epoch.as_deref()), (8, Some(c.epoch.as_str())));
        f
    };
    b["input"]["encoding"] = json!("token_ids_v1");
    send("generate",b.clone(),Some(&fd));
    assert_eq!(read().body["code"],"unsupported_encoding");
    b["input"]["encoding"] = json!("chat_json");
    b["admission"] = json!({"grant_id":1,"revision":3,"resource_class":"chat","profile_id":"local","envelope_mib":4});
    // A missing branch must give back both the request id and the grant.
    send("session.generate", b.clone(), Some(&fd));
    let refused = read();
    assert_eq!((refused.op.as_str(), refused.seq), ("refused", None));
    assert_eq!(refused.body["code"], "invalid_request");
    b["admission"]["revision"] = json!(2);
    send("generate", b.clone(), Some(&fd));
    let accepted = read();
    assert_eq!((accepted.op.as_str(), accepted.seq), ("accepted", Some(0)));
    assert_eq!(accepted.body["scheduling"]["revision"], 2);
    let admitted = read();
    assert_eq!((admitted.op.as_str(), admitted.seq), ("admitted", Some(1)));
    b["admission"]["revision"] = json!(1);
    let stale = w.ask_on(&w.connect(), "generate", 8, b, &[&fd]);
    assert_eq!(stale.op, "refused");
    assert_eq!(stale.body["code"], "stale_grant");
    send("cancel",json!({}),None);
    let mut ack = false;
    for seq in 2.. {
        let f = read();
        assert_eq!(f.seq, Some(seq));
        match f.op.as_str() {
            "cancel_ack" => { assert!(!ack); assert_eq!(f.body["found"],true); ack = true; }
            "released" => { assert!(ack); assert_eq!(f.body["outcome"], "cancelled"); break; }
            "first_token" | "token" => assert!(!ack),
            _ => panic!("unexpected {}",f.op),
        }
    }
    let stats = c.ask("stats",json!({}),None).unwrap().0;
    assert_eq!(stats,json!({"gpu_bytes":0,"cache_pages":0}));
    assert!(c.generate(&chat(),json!({"max_tokens":200000}),None).is_err());
    assert_eq!(c.ask("stats",json!({}),None).unwrap().0,stats);
    c.ask("drain",json!({}),None).unwrap();
    assert_eq!(c.generate(&chat(),params(),None).unwrap_err(), r#"refused: "draining""#);
}

#[test]
fn concurrent_and_streamed_calls() {
    use std::{future::Future,task::{Context,Poll,Wake,Waker},thread};
    struct Signal(thread::Thread);
    impl Wake for Signal { fn wake(self: std::sync::Arc<Self>) { self.0.unpark(); } }
    let dir = Directory::new();
    dir.pin(json!({"pages":32}));
    let w = dir.start();
    let client = &w.client;
    let pending: Vec<_> = (0..6).map(|_| client.generate_async(chat(),params(),None)).collect();
    let mut text = String::new();
    let schedule = json!({"work_class":"background","priority":1,"deadline":1000000});
    let streamed = client.generate_with(&chat(),params(),None,schedule.as_object().cloned(),true,|f| {
        if f.op=="token" { text.push_str(f.body["text"].as_str().unwrap()); }
    }).unwrap();
    assert_eq!(streamed["scheduling"]["priority"],1);
    assert_eq!(streamed["scheduling"]["work_class"],"background");
    assert_eq!(text.len(),24);
    assert_eq!(streamed["message"],json!({"role":"assistant","content":text}));
    let waker = Waker::from(Arc::new(Signal(thread::current())));
    let mut cx = Context::from_waker(&waker);
    for future in pending {
        let mut f = Box::pin(future);
        let reply = loop {
            match f.as_mut().poll(&mut cx) {
                Poll::Pending => thread::park(),
                Poll::Ready(value) => break value.unwrap(),
            }
        };
        assert_eq!(reply["message"]["content"],text);
        assert_eq!(reply["token_ids"],streamed["token_ids"]);
    }
    assert_eq!(client.ask("stats",json!({}),None).unwrap().0["cache_pages"],0);
}

#[test]
fn python_prompt_digest_vectors() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/chat.json")).unwrap();
    assert_eq!(cases.len(),39);
    for name in ["qwen3", "qwen35", "gemma4"] {
        for key in ["probe", "tools", "unicode", "multi_turn", "tool_loop_nested", "tools_no_system",
                    "thinking_on", "thinking_on_multi_turn", "tool_loop_parallel", "content_parts",
                    "tool_continuation", "pending_tool", "model_specific"] {
            let case = cases.iter().find(|c| c["name"] == name && c["case"] == key).unwrap();
            assert!(case["enable_thinking"].is_boolean());
            assert!(case["add_vision_id"].is_boolean());
        }
    }
    for case in cases {
        let ids: Vec<u32> = serde_json::from_value(case["ids"].clone()).unwrap();
        assert_eq!(case["prompt_ids_sha256"],ids_sha256(&ids));
    }
}

// Only the pinned local assets are external. `measure.sh` runs this explicitly
// for each renderer/tokenizer pair. Fail, don't skip, on missing or wrong files.
#[test]
#[ignore = "requires the pinned tokenizer.json and template assets"]
fn stock_prompt_gates() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/chat.json")).unwrap();
    let renderer = std::env::var("NEON_RENDERER").unwrap();
    let tokenizer = std::env::var("NEON_TOKENIZER").unwrap();
    for name in ["qwen3","qwen35","gemma4"] {
        let t = std::env::var(format!("NEON_{}_TOKENIZER",name.to_uppercase())).unwrap();
        let s = std::env::var(format!("NEON_{}_TEMPLATE",name.to_uppercase())).unwrap();
        let ordered: Vec<_> = cases.iter().filter(|c| c["name"]==name).collect();
        assert_eq!(ordered.len(),13);
        let first = ordered[0];
        assert_eq!(first["tokenizer_sha256"],sha256(&fs::read(&t).unwrap()));
        assert_eq!(first["template_sha256"],sha256(source(&fs::read(&s).unwrap()).unwrap().as_bytes()));
        let dir = Directory::new();
        let config = dir.pin(json!({"pages":512,"renderer":renderer,"tokenizer":tokenizer,
            "template_file":s,"tokenizer_file":t,"bos_token":first["bos_token"]}));
        let cfg: Config = serde_json::from_value(config.clone()).unwrap();
        let pipeline = Prompt::load(&cfg).unwrap();
        let w = dir.start();
        w.client.qualify(&config["pins"]).unwrap();
        if name == "qwen35" {
            let refused: Vec<Value> = serde_json::from_str(include_str!("fixtures/chat_refusals.json")).unwrap();
            assert_eq!(refused.len(), 8);
            for row in refused {
                assert!(pipeline.prepare(&row["chat"], &params(), true).is_err(),
                        "accepted invalid history: {}", row["error"]);
            }
        }
        for case in ordered {
            let mut request = params();
            request["chat_template_kwargs"] = json!({"enable_thinking":case["enable_thinking"],
                                                     "add_vision_id":case["add_vision_id"]});
            let (text,ids) = pipeline.prepare(&case["chat"],&request,true).unwrap();
            assert_eq!(case["rendered"],text,"template: {name}");
            assert_eq!(case["ids"],json!(ids),"tokenizer: {name}");
            assert_eq!(case["prompt_ids_sha256"],ids_sha256(&ids));
            let result = w.client.generate(&case["chat"],request,None).unwrap();
            let output: Vec<u32> = serde_json::from_value(result["token_ids"].clone()).unwrap();
            assert_eq!(result["message"]["content"], pipeline.decode(&output, true).unwrap());
            assert_eq!(result["prompt_ids_sha256"],case["prompt_ids_sha256"]);
            println!("{name} {} {renderer}+{tokenizer} features={} {}",case["case"],
                     neon_decode::identity::features(),result["prompt_ids_sha256"]);
        }
    }
}

#[cfg(any(feature = "lean", feature = "hf"))]
fn compare_stream(client: &Client, request: Value) -> (Value, Vec<String>) {
    let mut pieces = Vec::new();
    let mut first = false;
    let streamed = client.generate_with(&chat(), request.clone(), None, None, true, |event| {
        match event.op.as_str() {
            "first_token" => { assert!(!first && pieces.is_empty()); first = true; }
            "token" => {
                let piece = event.body["text"].as_str().unwrap();
                assert!(first && !piece.is_empty());
                pieces.push(piece.to_owned());
            }
            _ => {}
        }
    }).unwrap();
    assert!(first);
    let whole = client.generate(&chat(), request, None).unwrap();
    assert_eq!(streamed["token_ids"], whole["token_ids"]);
    assert_eq!(streamed["message"], whole["message"]);
    assert_eq!(whole["message"]["content"], pieces.concat());
    (streamed, pieces)
}

// Force the reference picks to spell a four-byte scalar, punctuation and
// an unfinished three-byte scalar. No token-ID input or backend test hook.
#[cfg(any(feature = "lean", feature = "hf"))]
fn split_bytes_over_uds(tokenizer: &str) {
    let dir = Directory::new();
    let path = dir.0.join("byte-level.json");
    let mut vocab = json!({"ð":24,"Ł":0,"Ļ":19,"Ĥ":6,"!":8,"â":3});
    for c in "user:Reply with one word.\nassistant:".chars() {
        vocab[c.to_string()] = json!(26 + u32::from(c));
    }
    let spec = json!({"version":"1.0", "model":{"type":"BPE","vocab":vocab,"merges":[]},
        "decoder":{"type":"ByteLevel","add_prefix_space":false,"trim_offsets":false,"use_regex":false}});
    fs::write(&path, spec.to_string()).unwrap();
    dir.pin(json!({"pages":8,"tokenizer":tokenizer,"tokenizer_file":path}));
    let w = dir.start();
    let (reply, pieces) = compare_stream(&w.client, json!({"return_token_ids":true,"max_tokens":6}));
    assert_eq!(pieces, ["🙂", "!", "�"]);
    assert_eq!(reply["token_ids"], json!([24,0,19,6,8,3]));
    assert_eq!(reply["message"], json!({"role":"assistant","content":pieces.concat()}));
}

#[cfg(any(feature = "lean", feature = "hf"))]
#[test]
fn utf8_stream_over_uds() {
    #[cfg(feature = "lean")]
    split_bytes_over_uds("lean");
    #[cfg(feature = "hf")]
    split_bytes_over_uds("hf");
}

#[cfg(feature = "lean")]
fn check_prompt_decoder(tokenizer: &str, file: &str, model: &Value) {
    let dir = Directory::new();
    let config = dir.pin(json!({"pages":128,"tokenizer":tokenizer,"tokenizer_file":file}));
    let pipeline = Prompt::load(&serde_json::from_value::<Config>(config).unwrap()).unwrap();
    for row in model["cases"].as_array().unwrap() {
        let ids: Vec<u32> = serde_json::from_value(row["ids"].clone()).unwrap();
        let skip = row["skip_special_tokens"].as_bool().unwrap();
        let text = pipeline.decode(&ids, skip).unwrap();
        assert_eq!(row["text"], text, "{tokenizer} {} {}",model["name"],row["case"]);
        let mut stream = pipeline.stream_decoder(skip);
        let mut joined = String::new();
        for &id in &ids { joined.push_str(&stream.push(id).unwrap()); }
        joined.push_str(&stream.finish().unwrap());
        assert_eq!(joined, text, "{tokenizer} {} {}",model["name"],row["case"]);
    }
    for id in model["reject_ids"].as_array().unwrap() {
        let bad = u32::try_from(id.as_u64().unwrap()).unwrap();
        assert!(pipeline.decode(&[bad], true).is_err());
        assert!(pipeline.stream_decoder(false).push(bad).is_err());
    }
    let (result, pieces) = compare_stream(&dir.start().client, params());
    let ids: Vec<u32> = serde_json::from_value(result["token_ids"].clone()).unwrap();
    assert_eq!(pieces.concat(), pipeline.decode(&ids, true).unwrap());
}

#[cfg(feature = "lean")]
#[test]
#[ignore = "requires the three SHA-pinned local tokenizer files"]
fn decode_and_stream_gates() {
    let fixtures: Vec<Value> = serde_json::from_str(include_str!("fixtures/decode.json")).unwrap();
    for name in ["qwen3", "qwen35", "gemma4"] {
        let model = fixtures.iter().find(|m| m["name"] == name).unwrap();
        let file = std::env::var(format!("NEON_{}_TOKENIZER", name.to_uppercase())).unwrap();
        let bytes = fs::read(&file).unwrap();
        let digest = sha256(&bytes);
        assert_eq!(model["tokenizer_sha256"], digest);
        let lean = neon_decode::lean::Tokenizer::load(&bytes).unwrap();
        #[cfg(feature = "hf")]
        let hf = tokenizers::Tokenizer::from_bytes(&bytes).unwrap();
        let cases = model["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 31);
        for row in cases {
            let case = row["case"].as_str().unwrap();
            let ids: Vec<u32> = serde_json::from_value(row["ids"].clone()).unwrap();
            let skip = row["skip_special_tokens"].as_bool().unwrap();
            if let Some(s) = row["input"].as_str() {
                assert_eq!(lean.encode(s).unwrap(), ids, "{name} {case} round trip");
            }
            let text = lean.decode(&ids, skip).unwrap();
            assert_eq!(row["text"], text, "{name} {case} skip={skip} {ids:?}");
            #[cfg(feature = "hf")]
            assert_eq!(hf.decode(&ids, skip).unwrap(), text, "live hf {name} {case} skip={skip}");
            let mut stream = lean.stream_decoder(skip);
            let mut joined = String::new();
            for (i, &id) in ids.iter().enumerate() {
                let piece = stream.push(id).unwrap();
                if case == "truncated" ||
                    (matches!(case, "two" | "three" | "four") && i + 1 < ids.len()) {
                    assert!(piece.is_empty(), "premature flush {name} {case} at {i}");
                }
                joined.push_str(&piece);
                assert!(text.starts_with(&joined), "unstable prefix {name} {case} at {i}");
            }
            joined.push_str(&stream.finish().unwrap());
            assert_eq!(joined, text, "{name} {case} {ids:?}");
        }
        for id in model["reject_ids"].as_array().unwrap() {
            let bad = u32::try_from(id.as_u64().unwrap()).unwrap();
            #[cfg(feature = "hf")]
            assert!(hf.id_to_token(bad).is_none()); // stock silently drops unknown IDs
            assert!(lean.decode(&[bad], false).is_err());
            assert!(lean.stream_decoder(true).push(bad).is_err());
        }
        drop(lean);
        #[cfg(feature = "hf")]
        drop(hf);
        check_prompt_decoder("lean", &file, model);
        #[cfg(feature = "hf")]
        check_prompt_decoder("hf", &file, model);
        println!("{name} {digest} features={} decode+stream={} UDS=ok",
                 neon_decode::identity::features(), cases.len());
    }
    utf8_stream_over_uds();
}

// The supervisor measures the whole process and the wire. Never put these
// numbers in hello, stats or a model receipt.
fn first_from_spawn(w: &Worker, start: std::time::Instant) -> u128 {
    let s = w.connect();
    let bytes = serde_json::to_vec(&chat()).unwrap();
    let fd = transport::region(w.socket.parent().unwrap(),&bytes).unwrap();
    let b = frame::generate_body(1,bytes.len() as u64,params(),true,None);
    transport::send(&s,&Frame::new("generate",1,b).at(&w.client.epoch),Some(&fd)).unwrap();
    let mut first = None;
    loop {
        let f = transport::recv(&s).unwrap().unwrap().0;
        match f.op.as_str() {
            "accepted" | "admitted" | "first_token" => (),
            "token" => { first.get_or_insert_with(|| start.elapsed().as_micros()); }
            "final" => { assert_eq!(f.body["outcome"],"done"); return first.unwrap(); }
            _ => panic!("{}", f.op),
        }
    }
}

// macOS: the resident size from proc_pidinfo, the number ps prints (in KiB); /bin/ps is setuid root and a sandbox may refuse it.
#[cfg(target_os = "macos")]
fn rss(w: &Worker) -> u64 {
    // SAFETY: proc_taskinfo is a C structure of integer fields.
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: info is exclusively borrowed and the advertised length is its exact size.
    let n = unsafe { libc::proc_pidinfo(w.child.id() as libc::c_int, libc::PROC_PIDTASKINFO, 0,
                                        (&mut info as *mut libc::proc_taskinfo).cast(), size) };
    assert_eq!(n, size);
    info.pti_resident_size / 1024 * 1024
}

#[cfg(not(target_os = "macos"))]
fn rss(w: &Worker) -> u64 {
    let output = Command::new("ps").args(["-o","rss=","-p"]).arg(w.child.id().to_string()).output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap().trim().parse::<u64>().unwrap()*1024
}

fn transfer(dir: &Arc<Directory>, n: usize) {
    let server = dir.start();
    let c = &server.client;
    let h = create(c);
    let messages = json!({"messages":[{"role":"user","content":"z".repeat(n-6)}]});
    let data = serde_json::to_vec(&messages).unwrap();
    let (a,_) = c.ask("session.append",base(&h,2,0),Some(&data)).unwrap();
    assert_eq!(a["staged_tokens"].as_u64(),Some(n as u64));
    let (stage,_) = c.ask("session.suffix_commit",base(&h,3,0),None).unwrap();
    publish(c,&h,&stage["staged"]);
    let mut export = base(&h,5,1);
    export["checkpoint"] = stage["staged"].clone();
    let start = std::time::Instant::now();
    let (receipt,region) = c.ask("session.export",export,None).unwrap();
    let export_us = start.elapsed().as_micros();
    drop(server);
    let server = dir.start();
    let c = &server.client;
    let h = create(c);
    let mut import = base(&h,2,0);
    for k in ["checkpoint","snapshot_sha256","snapshot_bytes"] { import[k] = receipt[k].clone(); }
    let start = std::time::Instant::now();
    c.ask("session.import",import,region.as_deref()).unwrap();
    let import_us = start.elapsed().as_micros();
    println!("tokens={n} bytes={} export_us={export_us} import_us={import_us}",receipt["snapshot_bytes"]);
}

fn percentiles(mut x: Vec<u128>) -> (u128,u128) {
    x.sort_unstable();
    (x[x.len()/2],x[(x.len()*95).div_ceil(100)-1])
}

#[test]
#[ignore = "external fleet supervisor measurements, reference backend only"]
fn fleet_supervisor() {
    use std::time::Instant;
    let mut workers = Vec::new();
    let dirs = [Directory::new(),Directory::new()];
    for (i,dir) in dirs.iter().enumerate() {
        dir.pin(json!({"pages":2048,"drafting":i!=0}));
        let start = Instant::now();
        let w = dir.start();
        let cold = first_from_spawn(&w,start);
        println!("drafting={} spawn_to_first_token_us={cold} idle_rss_bytes={}",i!=0,rss(&w));
        workers.push(w);
    }
    let mut elapsed = [Vec::new(),Vec::new()];
    let mut noise = Vec::new();
    for i in 0..31 {
        let mut expected = None;
        let mut repeats = [0u128;2];
        for j in [i%2,1-i%2,i%2] {
            let start = Instant::now();
            let result = workers[j].client.generate(&chat(),params(),None).unwrap();
            let us = start.elapsed().as_micros();
            if let Some(ref ids) = expected { assert_eq!(ids,&result["token_ids"]); }
            else { expected = Some(result["token_ids"].clone()); }
            if repeats[j] == 0 { repeats[j] = us; elapsed[j].push(us); }
            else { noise.push(us.abs_diff(repeats[j])); }
        }
    }
    let [a,b] = elapsed;
    println!("paired=31 (median,p95) us plain={:?} drafted={:?} repeat_abs_noise={:?}",
             percentiles(a),percentiles(b),percentiles(noise));
    for (i,w) in workers.iter().enumerate() {
        assert_eq!(w.client.ask("stats",json!({}),None).unwrap().0["cache_pages"],0);
        println!("drafting={} post_calls_rss_bytes={}",i!=0,rss(w));
    }
    drop(workers);
    for n in [32*1024,128*1024] { transfer(&dirs[0],n); }
}
