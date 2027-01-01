// SPDX-License-Identifier: Apache-2.0
//! Cross-check wire identities, memory accounting and binary logits on a real worker.
#[path = "device_eval/execution.rs"]
mod execution;
#[cfg(feature = "keepsake")]
#[path = "support/fixture.rs"]
#[allow(dead_code)]
mod fixture;
#[cfg(feature = "qwen35")]
#[path = "../examples/talking/split_fixture.rs"]
mod split_fixture;
#[cfg(feature = "qwen35")]
#[path = "../crates/neon-decode-qwen35-gguf/tests/support/tiny.rs"]
#[allow(dead_code)]
mod tiny;

#[path = "support/worker.rs"]
#[allow(dead_code)]
mod worker;
use neon_decode::{
    client::Client,
    frame::{self, EVAL_JSON, LOGITS_F32},
    ids_sha256,
    prompt::Config,
    sha256, transport,
};
use serde_json::{json, Value};
use std::{fs, process::Command};
use worker::{Dir, Worker, BIN};

#[cfg(feature = "keepsake")]
const KEEPSAKE_EXECUTION: &str = r#"{"backend":"cpu","fallback_reason":null}"#;

fn observe(config: Value, model: Option<&[u8]>, expected: &str) -> Value {
    let dir = Dir::new();
    let path = dir.config(&config);
    let run = |options: &[&str]| {
        let mut cmd = Command::new(BIN);
        if let Some(bytes) = model {
            let file = dir.0.join("moon.gguf");
            fs::write(&file, bytes).unwrap();
            cmd.stdin(fs::File::open(file).unwrap());
        }
        worker::process::stdout(cmd.args(options).arg(&path))
    };
    let plain = run(&["observe"]);
    let both: Value = serde_json::from_slice(&run(&["observe", "--execution"])).unwrap();
    assert_eq!(format!("{}\n", both["identity"]).as_bytes(), plain);
    assert_eq!(both["execution"].to_string(), expected);
    assert_eq!(
        both.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["identity", "execution", "capabilities"]
    );
    serde_json::from_slice(&plain).unwrap()
}

/// Compare every row returned inline with the independently decoded SCM_RIGHTS region.
fn eval_pair(
    client: &Client,
    expected_worker: &Value,
    doc: Value,
    mut body: Value,
    vocab: usize,
    counts: [std::ops::RangeInclusive<usize>; 2],
) -> Value {
    let (top, fd) = client.eval_run(body.clone(), &doc).unwrap();
    assert!(fd.is_none());
    body["logits"].as_object_mut().unwrap().retain(|key, _| key == "dtype" || key == "stage");
    body["logits"]["mode"] = json!("full");
    let (full, fd) = client.eval_run(body, &doc).unwrap();
    let bytes = fd.unwrap();
    for reply in [&top, &full] {
        assert_eq!(&reply["worker"], expected_worker);
        assert_eq!(reply["probes"].as_array().unwrap().len(), 2);
    }
    assert_eq!(full["output"]["encoding"], LOGITS_F32);
    assert_eq!(full["logits_sha256"], sha256(&bytes));
    let mut offset = 0;
    for (i, expected) in counts.into_iter().enumerate() {
        let probe = &full["probes"][i];
        let rows = probe["token_ids"].as_array().unwrap().len();
        assert!(expected.contains(&rows), "probe {i} has {rows} rows, expected {expected:?}");
        let inline = &top["probes"][i];
        assert_eq!(probe["token_ids"], inline["token_ids"]);
        let part = &probe["logits"];
        assert_eq!(part["offset_rows"], offset);
        assert_eq!(part["rows"], rows);
        assert_eq!(part["vocab_size"], vocab);
        let data = &bytes[offset * vocab * 4..(offset + rows) * vocab * 4];
        assert_eq!(part["sha256"], sha256(data));
        let entries = inline["logits"].as_array().unwrap();
        assert_eq!(entries.len(), rows);
        for (entry, raw) in entries.iter().zip(data.chunks_exact(vocab * 4)) {
            let pairs = entry["top_k"].as_array().unwrap();
            assert_eq!(pairs.len(), vocab);
            let mut seen = vec![false; vocab];
            for pair in pairs {
                let id = pair[0].as_u64().unwrap() as usize;
                assert!(!std::mem::replace(&mut seen[id], true));
                let value = f32::from_le_bytes(raw[id * 4..][..4].try_into().unwrap());
                assert_eq!(value, pair[1].as_f64().unwrap() as f32);
            }
        }
        offset += rows;
    }
    assert_eq!(bytes.len(), offset * vocab * 4);
    top
}

#[test]
fn bare_device_mode_boot_hello_list_and_single_eval() {
    for bad in [
        json!({"mode":"device","model_fd":0}),
        json!({"mode":"device","pages":0}),
        json!({"mode":"device","pins":{"model":"x"}}),
        json!({"mode":"device","input_encoding":"text_json"}),
        json!({"mode":"bogus"}),
    ] {
        if let Ok(cfg) = serde_json::from_value::<Config>(bad) {
            assert!(cfg.is_device_mode().is_err());
        }
    }
    let cfg: Config = serde_json::from_value(json!({"mode":"device"})).unwrap();
    assert!(cfg.is_device_mode().unwrap());
    assert!(cfg.pages.is_none() && cfg.gpu_budget_bytes.is_none());
    let w = Worker::device();
    let hello = &w.client.hello;
    assert_eq!(hello["mode"], "device");
    assert_eq!(hello["models"], json!([]));
    let caps = &hello["capabilities"];
    assert_eq!(caps["models"], json!({"dynamic":true,"ops":["model.load","model.unload","model.list"]}));
    assert_eq!(caps["eval"]["op"], "eval.run");
    assert_eq!(caps["eval"]["top_k_max"], Value::Null);
    assert_eq!(caps["eval"]["teacher_force_ids"], true);
    assert_eq!(hello["stats"]["gpu_bytes"], 0);
    assert!(hello["stats"]["gpu_budget_bytes"].as_u64().unwrap() > 0);
    assert_eq!(hello["stats"]["pages_limit"], Value::Null);
    assert_eq!(w.client.model_list().unwrap()["models"], json!([]));
    let missing = w.refused("model.unload", json!({"handle":"missing","force":false}), &[]);
    assert_eq!(missing["code"], "unknown_model");
    let bytes = serde_json::to_vec(&json!({"probes":[],"tasks":[]})).unwrap();
    let input = transport::region(&w.dir.0, &bytes).unwrap();
    let body = json!({"input":frame::region(7,bytes.len() as u64,EVAL_JSON)});
    assert_eq!(w.refused("eval.run", body, &[&input])["code"], "no_model_loaded");
}

#[test]
fn reference_eval_with_explicit_and_default_logits() {
    let pins = observe(json!({}), None, r#"{"backend":"ref-stub","fallback_reason":null}"#);
    for (forced, mut config) in [([4, 5], json!({"pages":16})), ([5, 6], json!({}))] {
        config["pins"] = pins.clone();
        let w = Worker::start(config);
        assert_eq!(w.client.hello["capabilities"]["eval"]["op"], "eval.run");
        let doc = json!({
            "probes":[
                {"id":"ref-free","input_encoding":"token_ids","tokens":[1,2,3],"max_tokens":3,"score_ids":[0,25]},
                {"id":"ref-tf","input_encoding":"token_ids","tokens":[1,2,3],"teacher_force_ids":forced,"score_ids":forced}
            ],
            "tasks":[{"id":"ref-task","input_encoding":"chat_json","messages":[{"role":"user","content":"hi"}],"max_tokens":4}]
        });
        let mut logits = json!({"mode":"top_k","top_k":26,"score_ids":[7]});
        if forced == [5, 6] {
            logits["dtype"] = json!("f32");
            logits["stage"] = json!("pre_sample");
        }
        let reply = eval_pair(
            &w.client,
            &w.client.hello["worker"],
            doc,
            json!({"logits":logits}),
            26,
            [3..=3, 2..=2],
        );
        let probes = &reply["probes"];
        assert_eq!(probes[0]["prompt_ids_sha256"], ids_sha256(&[1, 2, 3]));
        assert_eq!(probes[1]["teacher_forced"], true);
        assert_eq!(probes[1]["finish_reason"], "teacher_forced");
        assert_eq!(probes[1]["token_ids"], json!(forced));
        let task = &reply["tasks"][0];
        assert_eq!(task["token_ids"].as_array().unwrap().len(), 4);
        assert_eq!(task["prompt_ids_sha256"].as_str().unwrap().len(), 64);
    }
}

#[cfg(feature = "keepsake")]
#[test]
fn keepsake_observe_execution_option() {
    observe(
        json!({"pages":2,"model_fd":0,"input_encoding":"text_json"}),
        Some(&fixture::moon()),
        KEEPSAKE_EXECUTION,
    );
}

#[cfg(feature = "keepsake")]
#[test]
fn keepsake_device_lifecycle_pins_memory_and_multi_handle() {
    use neon_decode::execution::{CUDA_UNSUPPORTED, KEEPSAKE_CPU_ONLY, METAL_NOT_COMPILED};
    let moon = fixture::moon();
    let eos = fixture::constant(2);
    let budget = moon.len() + 512 * 1024;
    let w = Worker::start(json!({"mode":"device","gpu_budget_bytes":budget}));
    assert_eq!(w.client.hello["stats"]["gpu_budget_bytes"], budget);
    let observe = |bytes: &[u8]| {
        let body = json!({"input_encoding":"text_json","observe_only":true});
        let observed = w.client.model_load(body, bytes).unwrap();
        assert_eq!(observed["observe_only"], true);
        assert_eq!(observed["identity"]["backend"], "cpu");
        assert_eq!(observed["execution"].to_string(), KEEPSAKE_EXECUTION);
        observed["identity"].clone()
    };
    let moon_pins = observe(&moon);
    let eos_pins = observe(&eos);
    assert_eq!(w.client.model_list().unwrap()["models"], json!([]));
    let moon_body = json!({"handle":"moon","input_encoding":"text_json","pins":moon_pins});
    let eos_body = json!({"handle":"eos","input_encoding":"text_json","pins":eos_pins});
    let mut bad = moon_body.clone();
    bad["handle"] = json!("bad");
    bad["backend"] = json!("auto");
    bad["pins"]["model"] = json!(format!("blake3:{}", "0".repeat(64)));
    assert_eq!(w.refused("model.load", bad, &[&w.sealed(&moon)])["code"], "pin_mismatch");
    assert_eq!(w.client.model_list().unwrap()["models"], json!([]));
    assert_eq!(w.client.ask("stats", json!({}), None).unwrap().0["gpu_bytes"], 0);
    let path = w.dir.0.join("rw.gguf");
    fs::write(&path, &moon).unwrap();
    let rw = fs::File::options().read(true).write(true).open(path).unwrap();
    assert_eq!(w.refused("model.load", moon_body.clone(), &[&rw])["code"], "invalid_input");

    // A worker without Metal refuses before it can identify the file as a keepsake.
    let metal = if cfg!(target_os = "macos") { KEEPSAKE_CPU_ONLY } else { METAL_NOT_COMPILED };
    for (backend, detail) in [("cuda", CUDA_UNSUPPORTED), ("metal", metal)] {
        let mut body = moon_body.clone();
        body["backend"] = json!(backend);
        let err = w.refused("model.load", body, &[&w.sealed(&moon)]);
        assert_eq!(
            err,
            json!({"code":"unsupported_backend","message":"unsupported_backend","detail":detail})
        );
    }
    let mut auto = moon_body.clone();
    auto["backend"] = json!("auto");
    let live = w.client.model_load(auto, &moon).unwrap();
    assert_eq!(live["handle"], "moon");
    assert_eq!(live["identity"]["backend"], "cpu");
    assert_eq!(live["execution"].to_string(), KEEPSAKE_EXECUTION);
    assert_eq!(live["input_encodings"], json!(["text_json"]));
    assert_eq!(live["gpu_bytes"], moon.len());
    let oom = w.refused("model.load", eos_body.clone(), &[&w.sealed(&eos)]);
    assert_eq!(oom["code"], "insufficient_memory");
    assert_eq!(oom["asked"], eos.len());
    assert_eq!(oom["free"], budget - moon.len());
    assert_eq!(oom["budget"], budget);
    assert_eq!(oom["used"], moon.len());
    assert_eq!(oom["loaded_handles"], json!([{"handle":"moon","gpu_bytes":moon.len(),"cache_pages":0}]));
    let list = w.client.model_list().unwrap();
    assert_eq!(list["models"].as_array().unwrap().len(), 1);
    assert_eq!(list["models"][0]["handle"], "moon");
    assert_eq!(list["models"][0]["execution"].to_string(), KEEPSAKE_EXECUTION);

    let generate = |client: &Client, model, text: &str, params| {
        client.generate_for(model, "text_json", &json!({"text":text}), params, None, false, |_| ())
    };
    let expected = " over water.\n月夜猫。\n";
    let answer =
        generate(&w.client, None, "moon", json!({"temperature":0,"max_tokens":32,"return_token_ids":true}))
            .unwrap();
    assert_eq!(answer["message"]["content"], expected);
    assert_eq!(answer["model"], "moon");
    let unloaded = w.client.model_unload("moon", false).unwrap();
    assert_eq!(unloaded["handle"], "moon");
    assert_eq!(unloaded["unloaded"], true);
    assert_eq!(unloaded["stats"]["gpu_bytes"], 0);
    assert_eq!(w.client.model_list().unwrap()["models"], json!([]));
    assert_eq!(w.client.model_load(eos_body.clone(), &eos).unwrap()["handle"], "eos");
    drop(w);

    // The same pins must work on another worker and route to distinct resident models.
    let both = Worker::device();
    let client = &both.client;
    client.model_load(moon_body, &moon).unwrap();
    client.model_load(eos_body, &eos).unwrap();
    let list = client.model_list().unwrap();
    assert_eq!(list["models"].as_array().unwrap().len(), 2);
    assert_eq!(list["models"][0]["handle"], "eos");
    assert_eq!(list["models"][1]["handle"], "moon");
    let err = generate(client, None, "moon", json!({"max_tokens":4})).unwrap_err();
    assert!(err.contains("model_required"), "{err}");
    let answer =
        generate(client, Some("moon"), "moon", json!({"max_tokens":32,"return_token_ids":true})).unwrap();
    assert_eq!(answer["message"]["content"], expected);
    let stop = generate(client, Some("eos"), "", json!({"max_tokens":4,"return_token_ids":true})).unwrap();
    assert_eq!(stop["token_ids"], json!([2]));
    assert_eq!(stop["finish_reason"], "stop");
}

#[cfg(feature = "keepsake")]
#[test]
fn keepsake_eval_run_topk_teacher_force_full_vocab_and_full_fd() {
    let w = Worker::device();
    let loaded = w.load("moon", "text_json", &fixture::moon());
    let prompt = [1, 336, 338, 338, 337];
    let doc = json!({
        "probes":[
            {"id":"moon-free","input_encoding":"text_json","text":"moon",
             "max_tokens":4,"temperature":0.0,"seed":0,"score_ids":[2,259,338]},
            {"id":"moon-tf","input_encoding":"token_ids","tokens":prompt,
             "teacher_force_ids":[259,338,345],"score_ids":[259,338,345]}
        ],
        "tasks":[{"id":"moon-task","input_encoding":"text_json","text":"moon",
                  "max_tokens":32,"temperature":0.0,"seed":0}]
    });
    let mut request = json!({"model":"moon","logits":{
        "mode":"top_k","top_k":16,"score_ids":[0,1],"dtype":"f32","stage":"pre_sample"
    }});
    let (top, fd) = w.client.eval_run(request.clone(), &doc).unwrap();
    assert!(fd.is_none());
    assert_eq!(top["worker"], loaded["worker"]);
    let (free, forced, task) = (&top["probes"][0], &top["probes"][1], &top["tasks"][0]);
    for entry in [free, forced, task] {
        assert_eq!(entry["prompt_ids_sha256"], ids_sha256(&prompt));
    }
    assert_eq!(free["token_ids"], json!([259, 338, 345, 328]));
    assert_eq!(forced["teacher_forced"], true);
    assert_eq!(forced["token_ids"], json!([259, 338, 345]));
    assert_eq!(forced["finish_reason"], "teacher_forced");
    assert_eq!(task["answer"], " over water.\n月夜猫。\n");
    assert_eq!(task["finish_reason"], "stop");
    for pos in 0..3 {
        for key in ["top_k", "lse"] {
            assert_eq!(free["logits"][pos][key], forced["logits"][pos][key]);
        }
    }
    request["logits"]["top_k"] = json!(360);
    request["logits"].as_object_mut().unwrap().remove("score_ids");
    eval_pair(&w.client, &loaded["worker"], doc, request, 360, [4..=4, 3..=3]);
}

#[cfg(feature = "keepsake")]
#[test]
fn keepsake_unload_force_false_busy_vs_force_true_cancel() {
    let w = Worker::device();
    w.load("moon", "text_json", &fixture::moon());
    // Keep the call active across both unload requests.
    let probes: Vec<_> = (0..600)
        .map(|i| {
            json!({
                "id":format!("p-{i}"),"input_encoding":"text_json","text":"moon","max_tokens":24
            })
        })
        .collect();
    let bytes = serde_json::to_vec(&json!({"probes":probes})).unwrap();
    let request = json!({"model":"moon","logits":{"mode":"top_k","top_k":4}});
    let stream = w.send("eval.run", request, Some((&bytes, EVAL_JSON)), &[]);
    let event = |op: &str| {
        let (frame, fd) = transport::recv(&stream).unwrap().unwrap();
        assert_eq!(frame.op, op);
        assert!(fd.is_none());
        frame.body
    };
    event("accepted");
    event("admitted");
    let busy = w.refused("model.unload", json!({"handle":"moon","force":false}), &[]);
    assert_eq!(busy["code"], "model_busy");
    assert!(busy["in_flight"].as_u64().unwrap() >= 1);
    let forced = w.client.model_unload("moon", true).unwrap();
    assert_eq!(forced["handle"], "moon");
    assert_eq!(forced["unloaded"], true);
    assert_eq!(forced["forced"], true);
    assert_eq!(forced["stats"]["gpu_bytes"], 0);
    assert_eq!(forced["stats"]["cache_pages"], 0);
    assert_eq!(event("released")["outcome"], "cancelled");
    assert_eq!(w.client.model_list().unwrap()["models"], json!([]));
}

#[cfg(all(feature = "keepsake", feature = "qwen35"))]
#[test]
fn qwen35_and_keepsake_co_residency_and_chat_eval_and_session_unload() {
    let w = Worker::device();
    w.load("keepsake-31m-sim", "text_json", &fixture::moon());
    let loaded = w.load("qwen35-tiny", "chat_json", &tiny::tiny());
    assert_eq!(loaded["identity"]["backend"], "cpu");
    assert_eq!(w.client.model_list().unwrap()["models"].as_array().unwrap().len(), 2);
    let messages = json!([{"role":"user","content":"hi"}]);
    let doc = json!({
        "probes":[
            {"id":"q-chat","input_encoding":"chat_json","messages":messages,"max_tokens":2,"score_ids":[0,1]},
            {"id":"q-tf","input_encoding":"token_ids","tokens":[tiny::IM_START_ID,tiny::byte_id(b'a')],
             "teacher_force_ids":[tiny::byte_id(b'b'),tiny::byte_id(b'c')]}
        ],
        "tasks":[{"id":"q-task","input_encoding":"chat_json","messages":messages,"max_tokens":2}]
    });
    let body = json!({"model":"qwen35-tiny","logits":{"mode":"top_k","top_k":tiny::VOCAB}});
    eval_pair(&w.client, &loaded["worker"], doc, body, tiny::VOCAB, [1..=2, 2..=2]);

    let body = json!({"model":"qwen35-tiny","binding":"cd".repeat(32),"op_id":1});
    let (session, _) = w.client.ask("session.create", body, None).unwrap();
    assert_eq!(session["handle"].as_str().unwrap().len(), 32);
    let busy = w.refused("model.unload", json!({"handle":"qwen35-tiny","force":false}), &[]);
    assert_eq!(busy["code"], "model_busy");
    assert_eq!(busy["sessions"], 1);
    let forced = w.client.model_unload("qwen35-tiny", true).unwrap();
    assert_eq!(forced["unloaded"], true);
    assert_eq!(forced["dropped_sessions"], 1);
    assert_eq!(w.client.model_list().unwrap()["models"].as_array().unwrap().len(), 1);
}

#[cfg(feature = "qwen35")]
fn chat(client: &Client, model: &str, limit: usize, stream: bool) -> (Value, Vec<String>) {
    let input = json!({"messages":[{"role":"user","content":"hi"}]});
    let params = json!({"max_tokens":limit,"temperature":0.0,"return_token_ids":true});
    let mut pieces = Vec::new();
    let answer = client
        .generate_for(Some(model), "chat_json", &input, params, None, stream, |frame| {
            if frame.op == "token" {
                pieces.push(frame.body["text"].as_str().unwrap().to_owned());
            }
        })
        .unwrap();
    (answer, pieces)
}

#[cfg(feature = "qwen35")]
#[test]
fn device_chat_json_streamed_final_message_and_utf8_split() {
    let w = Worker::device();
    let check = |model: &str, weights: Vec<u8>, limit, ids: Value, text: &str| {
        w.load(model, "chat_json", &weights);
        let (streamed, pieces) = chat(&w.client, model, limit, true);
        let (whole, _) = chat(&w.client, model, limit, false);
        assert_eq!(streamed["token_ids"], ids);
        assert_eq!(streamed["message"], json!({"role":"assistant","content":text}));
        assert_eq!(pieces.concat(), text);
        assert_eq!(streamed["message"], whole["message"]);
        (streamed, pieces)
    };
    let (_, pieces) = check(
        "qwen35-tiny",
        tiny::tiny(),
        6,
        json!([221, 96, 83, 209, 36, 169]),
        "\u{FFFD}\\O\u{FFFD} \u{FFFD}",
    );
    assert_eq!(pieces.len(), 4);
    let mut target = tiny::byte_ids("月\n".as_bytes());
    target.push(tiny::EOS_ID);
    let (reply, pieces) = check("qwen35-utf8-split", split_fixture::build(&target), 8, json!(target), "月\n");
    assert_eq!(reply["finish_reason"], "stop");
    assert_eq!(pieces, ["月", "\n"]);
}

#[cfg(feature = "qwen35")]
#[test]
fn packed_bytes_at_most_cli_option_and_unchanged_wire() {
    use neon_decode::prompt::DEFAULT_PACKED_BYTES_AT_MOST;
    let config = json!({"mode":"device"});
    let default: Config = serde_json::from_value(config.clone()).unwrap();
    assert_eq!(default.packed_bytes_at_most().unwrap(), DEFAULT_PACKED_BYTES_AT_MOST);
    assert_eq!(DEFAULT_PACKED_BYTES_AT_MOST, 67_108_864);
    let parse =
        |value| serde_json::from_value::<Config>(json!({"mode":"device","packed_bytes_at_most":value}));
    let zero = parse(json!(0)).unwrap();
    assert!(zero.is_device_mode().unwrap());
    assert_eq!(zero.packed_bytes_at_most().unwrap(), 0);
    assert!(parse(json!(-1)).is_err());
    assert!(parse(json!("64M")).is_err());

    let dir = Dir::new();
    for flag in [
        "--packed-bytes-at-most=-1",
        "--packed-bytes-at-most=abc",
        "--packed-bytes-at-most",
        "--unknown-flag",
    ] {
        dir.reject_before_bind(Command::new(BIN).args([flag, "serve"]), &config);
    }
    let bytes = tiny::tiny();
    let doc = json!({"probes":[{"id":"p0","input_encoding":"token_ids","tokens":[1,10,20,30,40],
                            "teacher_force_ids":[50,51,52,53]}],"tasks":[]});
    let run = |options: &[&str]| {
        let dir = Dir::new();
        let w = dir.launch(Command::new(BIN).args(options), &dir.config(&config));
        let client = &w.client;
        let (observed, loaded) =
            w.pin_and_load("q", json!({"input_encoding":"chat_json","backend":"cpu"}), &bytes);
        let (answer, _) = chat(client, "q", 8, true);
        let request = json!({"model":"q","logits":{"mode":"full"}});
        let (eval, data) = client.eval_run(request, &doc).unwrap();
        assert_eq!(eval["logits_sha256"], sha256(&data.unwrap()));
        let stats = client.ask("stats", json!({}), None).unwrap().0;
        assert!(!client.hello["stats"].as_object().unwrap().contains_key("packed_bytes"));
        for entry in [&loaded, &stats] {
            assert_eq!(entry["gpu_bytes"], bytes.len());
            assert!(entry.get("packed_bytes").is_none());
        }
        json!([
            observed["identity"],
            answer["token_ids"],
            answer["top_two_gaps"],
            answer["message"],
            eval["logits_sha256"]
        ])
    };
    let default = run(&[]);
    for args in [&["--packed-bytes-at-most", "0"][..], &["--packed-bytes-at-most=1048576"]] {
        assert_eq!(run(args), default, "{args:?}");
    }
}

#[cfg(feature = "qwen35")]
fn check_qwen_execution(execution: &Value, backend: &str, needed: usize, limit: usize) {
    let keys: Vec<_> = execution.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(execution["packed_bytes_needed"], needed);
    assert_eq!(execution["packed_bytes_limit"], limit);
    if backend == "auto" && execution["backend"] == "metal" {
        assert!(cfg!(target_os = "macos"));
        assert_eq!(
            keys,
            [
                "backend",
                "packed_bytes",
                "packed_bytes_needed",
                "packed_bytes_limit",
                "fallback_reason",
                "metal_device",
                "metal_family",
                "startup_check"
            ]
        );
        assert_eq!(execution["packed_bytes"], 0);
        assert_eq!(execution["fallback_reason"], Value::Null);
        assert_eq!(execution["startup_check"]["passed"], true);
    } else {
        assert_eq!(
            keys,
            [
                "backend",
                "cpu_packed",
                "packed_bytes",
                "packed_bytes_needed",
                "packed_bytes_limit",
                "fallback_reason"
            ]
        );
        assert_eq!(execution["backend"], "cpu");
        if backend == "auto" && cfg!(target_os = "macos") {
            assert!(execution["fallback_reason"].as_str().is_some_and(|reason| !reason.is_empty()));
        } else {
            assert_eq!(execution["fallback_reason"], Value::Null);
        }
        assert_eq!(execution["cpu_packed"], needed <= limit);
        assert_eq!(execution["packed_bytes"], if needed <= limit { needed } else { 0 });
    }
}

#[cfg(feature = "qwen35")]
#[test]
fn execution_reports_the_packed_and_the_unpacked_cpu_path() {
    use neon_decode_qwen35_gguf::{CpuPlan, Model, PACKED_BYTES_AT_MOST};
    let bytes = tiny::tiny();
    let needed = CpuPlan::new(&Model::parse(&bytes).unwrap(), &bytes).unwrap().packed_bytes_needed();
    assert!(needed > 0 && needed <= PACKED_BYTES_AT_MOST);
    let run = |limit: Option<usize>| {
        let dir = Dir::new();
        let path = dir.config(&json!({"mode":"device"}));
        let option = limit.map(|n| format!("--packed-bytes-at-most={n}"));
        let w = dir.launch(Command::new(BIN).args(option), &path);
        let mut models = Vec::new();
        for backend in ["cpu", "auto"] {
            let handle = format!("q-{backend}");
            let options = json!({"input_encoding":"chat_json","backend":backend});
            let (observed, live) = w.pin_and_load(&handle, options, &bytes);
            assert_eq!(observed["execution"], live["execution"]);
            check_qwen_execution(&live["execution"], backend, needed, limit.unwrap_or(PACKED_BYTES_AT_MOST));
            assert!(observed["identity"].get("backend_epoch").is_none());
            assert_eq!(live["worker"]["identity"], live["identity"]);
            assert!(live.get("packed_bytes").is_none() && live.get("cpu_packed").is_none());
            let mut pins = live["identity"].clone();
            let nonce = pins.as_object_mut().unwrap().remove("backend_epoch").unwrap();
            assert_eq!(nonce.as_str().unwrap().len(), 32);
            assert_eq!(pins, observed["identity"]);
            models.push((handle, live, pins.to_string()));
        }
        let list = w.client.model_list().unwrap();
        let entries = list["models"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        let hello = Client::connect(&w.socket).unwrap().hello;
        let from_hello = hello["models"].as_array().unwrap();
        assert_eq!(from_hello.len(), 2);
        for (handle, live, _) in &models {
            let (entry, hello) =
                entries.iter().zip(from_hello).find(|(entry, _)| entry["handle"] == handle.as_str()).unwrap();
            assert_eq!(hello["handle"], handle.as_str());
            assert_eq!(entry["identity"], live["identity"]);
            assert_eq!(entry["execution"].to_string(), live["execution"].to_string());
            assert_eq!(hello["execution"], entry["execution"]);
        }
        models.into_iter().map(|(_, _, identity)| identity).collect::<Vec<_>>()
    };
    assert_eq!(run(Some(needed - 1)), run(None));
}

#[cfg(feature = "qwen35")]
#[test]
fn backend_refusals_without_the_hook() {
    use neon_decode::execution::CUDA_UNSUPPORTED;
    let w = Worker::device();
    let cuda = w.refused("model.load", json!({"backend":"cuda","pins":{}}), &[]);
    assert_eq!(
        cuda,
        json!({"code":"unsupported_backend","message":"unsupported_backend","detail":CUDA_UNSUPPORTED})
    );
    let bogus = w.refused("model.load", json!({"backend":"gpu"}), &[]);
    assert_eq!(bogus, json!({"code":"invalid_request","message":"invalid_request"}));

    #[cfg(not(target_os = "macos"))]
    {
        // Backend refusal precedes descriptor reads, encoding detection, and pin validation.
        let bytes = tiny::tiny();
        let whole = w.sealed(&bytes);
        let truncated = w.sealed(&bytes[..bytes.len() / 2]);
        let header = w.sealed(&bytes[..100]);
        let reason = neon_decode::execution::METAL_NOT_COMPILED;
        let refused = json!({"code":"unsupported_backend","message":"unsupported_backend","detail":reason});
        assert_eq!(w.refused("model.load", json!({"backend":"metal"}), &[]), refused);
        for files in [&[&whole][..], &[&truncated], &[&header], &[]] {
            let body = json!({"input_encoding":"chat_json","backend":"metal","observe_only":true});
            assert_eq!(w.refused("model.load", body.clone(), files), refused);
            for observe_only in [true, false] {
                let mut with_pins = body.clone();
                with_pins["pins"] = json!({});
                with_pins["observe_only"] = json!(observe_only);
                assert_eq!(w.refused("model.load", with_pins, files), refused);
            }
        }
    }
    assert_eq!(w.client.model_list().unwrap()["models"], json!([]));
    let stats = w.ok("stats", json!({}), &[]);
    assert_eq!(stats["loaded_models"], 0);
    assert_eq!(stats["gpu_bytes"], 0);
}
