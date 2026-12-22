//! Real Linux confinement, pin-verification, `SCM_RIGHTS`, and lifecycle proofs for
//! `host_node::child::native`.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::ContentHash;
use host_node::child::native::{
    INPUT_ENCODING_TEXT_JSON, MAX_FRAME_PAYLOAD_BYTES, NativeLaunchSpec, NativePins,
    NativeSupervisor,
};
use host_node::child::{
    CHILD_BUILD_NOT_PINNED, CHILD_ENDED, CHILD_NOT_STARTED, CHILD_OUT_OF_BUDGET, CHILD_REVOKED,
    ChildBudget, FENCE_NOT_PROVED, Fence, PinnedBuild,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const BUDGET_SETTING: Name = Name::new("test.native_channel.budget");

fn grant(label: &str) -> Id {
    Id::of(Purpose::new("test.native_channel"), &[label.as_bytes()])
}

fn default_budget() -> ChildBudget {
    ChildBudget {
        step: Duration::from_secs(10),
        answer_bytes: 1 << 20,
        frame_bytes: 1 << 16,
        memory_bytes: 2 << 30,
        processes: 64,
        descriptors: 128,
        setting: BUDGET_SETTING,
    }
}

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
#[test]
fn non_linux_refuses_every_native_launch() {
    let build = PinnedBuild {
        hash: ContentHash::of(b"unused"),
        program: PathBuf::from("/nonexistent"),
        args: Vec::new(),
    };
    let supervisor = NativeSupervisor::new(vec![build.clone()]);
    let spec = NativeLaunchSpec {
        build: build.hash,
        grant: grant("non-linux"),
        budget: default_budget(),
        pages: 2,
        input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
        run_root: None,
    };
    assert_eq!(
        supervisor.observe(&spec, b"model").unwrap_err().word,
        FENCE_NOT_PROVED
    );
    let pins = NativePins {
        model: "blake3:0".into(),
        tokenizer: "blake3:0".into(),
        template: "none".into(),
        runtime: "neon-cpu-test".into(),
        features: "cpu".into(),
        backend: "cpu".into(),
        library_version: "1.0.0-test".into(),
        kernel_sha256: "0".into(),
    };
    assert_eq!(
        supervisor
            .serve(&spec, &pins, b"model")
            .err()
            .expect("refused")
            .word,
        FENCE_NOT_PROVED
    );
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux_proofs {
    use super::*;
    use std::collections::BTreeSet;
    use std::fs::{self, File};
    use std::net::TcpListener;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::net::UnixListener;
    use std::process::Command;
    use std::sync::OnceLock;

    /// Mirrors `tests/child/landlock.rs::not_proved_here`: never allow skipping on a kernel with
    /// Landlock >= 6 and open user namespaces.
    fn assert_not_proved_allowed() {
        let open = |path: &str, closed: &str| {
            fs::read_to_string(path).map_or(true, |value| value.trim() != closed)
        };
        let namespaces = open("/proc/sys/user/max_user_namespaces", "0")
            && open("/proc/sys/kernel/unprivileged_userns_clone", "0")
            && open(
                "/proc/sys/kernel/apparmor_restrict_unprivileged_userns",
                "1",
            );
        let version = Fence::landlock_version();
        assert!(
            !(namespaces && version.is_some_and(|v| v >= 6)),
            "this kernel gives Landlock {version:?} and open user namespaces: the native fence must be proved here"
        );
        eprintln!(
            "native Landlock fence not proved on this machine (Landlock {version:?}, user namespaces {namespaces})"
        );
    }

    fn rustc_path() -> PathBuf {
        std::env::var_os("RUSTC")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO")).with_file_name("rustc"))
    }

    fn compile_standalone(src: &Path, name: &str) -> PathBuf {
        let out_dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
        fs::create_dir_all(out_dir).expect("create test tmpdir");
        let bin = out_dir.join(format!("{name}-{}", std::process::id()));
        let output = Command::new(rustc_path())
            .arg("--edition=2024")
            .arg(src)
            .arg("-o")
            .arg(&bin)
            .output()
            .expect("run rustc");
        assert!(
            output.status.success(),
            "compiling {} failed:\n{}",
            src.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        bin
    }

    fn worker_binary() -> &'static PathBuf {
        static BIN: OnceLock<PathBuf> = OnceLock::new();
        BIN.get_or_init(|| {
            let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/neon/worker.rs");
            compile_standalone(&src, "neon-worker")
        })
    }

    fn pinned_program(path: &Path) -> PinnedBuild {
        let bytes = fs::read(path).expect("read executable");
        PinnedBuild {
            hash: ContentHash::of(&bytes),
            program: path.to_path_buf(),
            args: Vec::new(),
        }
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
        digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
    }

    fn blake3_hex(bytes: &[u8]) -> String {
        ContentHash::of(bytes)
            .0
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn gone(pid: u32) -> bool {
        !Path::new(&format!("/proc/{pid}")).exists()
    }

    fn dir_entries(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .expect("read dir")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect()
    }

    fn open_fd_targets_above_2(pid: &str) -> BTreeSet<PathBuf> {
        fs::read_dir(format!("/proc/{pid}/fd"))
            .expect("read /proc/<pid>/fd")
            .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok())
            .filter(|fd| *fd > 2)
            .filter_map(|fd| fs::read_link(format!("/proc/{pid}/fd/{fd}")).ok())
            .collect()
    }

    fn count_self_fds_targeting(target: &Path) -> usize {
        fs::read_dir("/proc/self/fd")
            .expect("read /proc/self/fd")
            .filter_map(|e| e.ok()?.path().read_link().ok())
            .filter(|link| link == target)
            .count()
    }

    fn pins_from_observe(obs: &Value) -> NativePins {
        NativePins {
            model: obs["model"].as_str().expect("model").into(),
            tokenizer: obs["tokenizer"].as_str().expect("tokenizer").into(),
            template: obs["template"].as_str().expect("template").into(),
            runtime: obs["runtime"].as_str().expect("runtime").into(),
            features: obs["features"].as_str().expect("features").into(),
            backend: obs["backend"].as_str().expect("backend").into(),
            library_version: obs["library_version"]
                .as_str()
                .expect("library_version")
                .into(),
            kernel_sha256: obs["kernel_sha256"].as_str().expect("kernel_sha256").into(),
        }
    }

    fn assert_observe_wire_shape(obs: &Value, expected_model_pin: &str) {
        let obj = obs.as_object().expect("observe output must be JSON object");
        assert_eq!(
            obj.len(),
            8,
            "observe output must have exact 8 pin keys, got {obj:?}"
        );
        for key in [
            "model",
            "tokenizer",
            "template",
            "runtime",
            "features",
            "backend",
            "library_version",
            "kernel_sha256",
        ] {
            assert!(
                obj.get(key).and_then(Value::as_str).is_some(),
                "observe missing string pin key {key}"
            );
        }
        for forbidden in [
            "backend_epoch",
            "kind",
            "epoch",
            "pages",
            "model_bytes",
            "input_encoding",
        ] {
            assert!(
                !obj.contains_key(forbidden),
                "observe output must not contain {forbidden}"
            );
        }
        assert_eq!(obs["model"], expected_model_pin);
        assert_eq!(obs["tokenizer"], expected_model_pin);
        assert_eq!(obs["template"], "none");
        assert_eq!(obs["backend"], "cpu");
    }

    fn assert_hello_wire_shape(hello: &Value, request_id: u64, expected_pins: &Value) -> String {
        assert_eq!(hello["v"], 1);
        assert_eq!(hello["op"], "hello");
        assert_eq!(hello["request_id"], request_id);
        let epoch = hello["epoch"]
            .as_str()
            .expect("hello envelope epoch")
            .to_string();
        assert!(!epoch.is_empty(), "hello epoch must be non-empty");
        let body = hello["body"]
            .as_object()
            .expect("hello body must be JSON object");
        assert!(!body.contains_key("v"), "v must live in envelope only");
        for legacy in ["kind", "backend", "identity"] {
            assert!(
                !body.contains_key(legacy),
                "hello body must not carry legacy top-level key {legacy}"
            );
        }
        assert_eq!(body["schema"], 1);
        assert_eq!(body["model"], expected_pins["model"]);
        assert_eq!(body["epoch"], epoch);

        let worker = body["worker"]
            .as_object()
            .expect("hello.body.worker object");
        assert_eq!(
            worker.len(),
            4,
            "hello.body.worker must have exact 4 keys, got {worker:?}"
        );
        assert_eq!(worker["kind"], "neon-decode");
        assert_eq!(worker["backend"], expected_pins["backend"]);
        assert!(
            worker["build_evidence"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "hello.body.worker.build_evidence must be a non-empty JSON string"
        );
        let identity = worker["identity"]
            .as_object()
            .expect("hello.body.worker.identity object");
        assert_eq!(
            identity.len(),
            9,
            "worker.identity must have exact 9 keys, got {identity:?}"
        );
        for key in [
            "model",
            "tokenizer",
            "template",
            "runtime",
            "features",
            "backend",
            "library_version",
            "kernel_sha256",
        ] {
            assert_eq!(
                identity.get(key),
                Some(&expected_pins[key]),
                "worker.identity.{key} must match observe pin"
            );
        }
        assert_eq!(identity["backend_epoch"], epoch);

        assert!(
            body["versions"].is_object(),
            "hello.body.versions must be an object"
        );
        assert!(
            body["stats"].is_object(),
            "hello.body.stats must be an object"
        );
        let caps = body["capabilities"]
            .as_object()
            .expect("hello.body.capabilities object");
        assert_eq!(caps["input_encodings"], json!(["text_json"]));
        assert!(
            !caps.contains_key("sessions"),
            "hello.body.capabilities must not contain sessions"
        );
        let ops: BTreeSet<&str> = caps["ops"]
            .as_array()
            .expect("capabilities.ops array")
            .iter()
            .map(|v| v.as_str().expect("op must be string"))
            .collect();
        for required_op in ["hello", "generate", "cancel", "stats", "drain", "shutdown"] {
            assert!(
                ops.contains(required_op),
                "capabilities.ops missing {required_op}"
            );
        }
        for cap_key in [
            "stream",
            "tool_calls",
            "token_ids",
            "drafting",
            "scheduling",
        ] {
            assert!(
                caps.contains_key(cap_key),
                "hello.body.capabilities missing {cap_key}"
            );
        }
        epoch
    }

    fn assert_final_wire_shape(
        final_frame: &Value,
        request_id: u64,
        epoch: &str,
        expected_model_pin: &str,
        expected_worker: &Value,
    ) {
        assert_eq!(final_frame["v"], 1);
        assert_eq!(final_frame["op"], "final");
        assert_eq!(final_frame["request_id"], request_id);
        assert_eq!(final_frame["epoch"], epoch);
        let body = final_frame["body"]
            .as_object()
            .expect("final body must be object");
        assert!(!body.contains_key("v"), "v must live in envelope only");
        assert_eq!(body["outcome"], "done");
        assert_eq!(body["model"], expected_model_pin);
        assert_eq!(body["message"]["role"], "assistant");
        assert!(body["message"]["content"].is_string());
        let finish_reason = body["finish_reason"]
            .as_str()
            .expect("final.body.finish_reason");
        assert!(
            matches!(finish_reason, "stop" | "length"),
            "unexpected finish_reason {finish_reason}"
        );
        let usage = body["usage"].as_object().expect("final.body.usage object");
        let prompt_tokens = usage["prompt_tokens"].as_u64().expect("prompt_tokens");
        let completion_tokens = usage["completion_tokens"]
            .as_u64()
            .expect("completion_tokens");
        let total_tokens = usage["total_tokens"].as_u64().expect("total_tokens");
        assert_eq!(total_tokens, prompt_tokens + completion_tokens);
        let calls = usage["inference_calls"]
            .as_array()
            .expect("inference_calls");
        assert_eq!(calls.len(), 1);
        let call = calls[0]
            .as_object()
            .expect("inference_calls[0] must be object");
        assert_eq!(
            call.len(),
            4,
            "inference_calls[0] must have exact 4 keys, got {call:?}"
        );
        assert!(
            !call.contains_key("prompt_tokens"),
            "inference_calls[0] must not contain prompt_tokens"
        );
        assert_eq!(&call["worker"], expected_worker);
        assert!(call["output_tokens"].as_u64().is_some());
        assert_eq!(call["end_reason"], finish_reason);
        assert!(call["ttft_us"].as_u64().is_some());
    }

    fn send_json(lease: &mut host_node::child::native::NativeChildLease, value: &Value) {
        let bytes = serde_json::to_vec(value).expect("encode json");
        lease.send_frame(&bytes).expect("send frame");
    }

    fn send_json_with_region(
        lease: &mut host_node::child::native::NativeChildLease,
        value: &Value,
        region: &[u8],
    ) {
        let bytes = serde_json::to_vec(value).expect("encode json");
        lease
            .send_frame_with_region(&bytes, region)
            .expect("send frame with region");
    }

    fn recv_json_timeout(
        lease: &mut host_node::child::native::NativeChildLease,
        timeout: Duration,
    ) -> Value {
        let raw = lease.recv_frame(timeout).expect("recv frame");
        serde_json::from_slice(&raw).expect("valid codec v1 json")
    }

    fn recv_json(lease: &mut host_node::child::native::NativeChildLease) -> Value {
        recv_json_timeout(lease, Duration::from_secs(5))
    }

    #[test]
    fn observe_and_serve_under_linux_confinement_with_scm_rights_and_codec_v1() {
        let worker_path = worker_binary();
        let worker_bytes = fs::read(worker_path).expect("read worker bytes");
        let build = pinned_program(worker_path);
        let supervisor = NativeSupervisor::new(vec![build.clone()]);
        let run_root = tempfile::tempdir_in("/tmp").expect("run root");

        // Hold host descriptors open to verify zero host descriptor leakage into confined child.
        let sentinel_file = File::open(worker_path).expect("sentinel file");
        let sentinel_listener = TcpListener::bind("127.0.0.1:0").expect("sentinel tcp listener");
        assert!(
            std::env::vars_os().next().is_some(),
            "host has environment variables that must not leak"
        );

        // Multi-chunk model payload (> 2 KiB) verifies full BLAKE3 Merkle hashing across fd 0.
        let model_bytes: Vec<u8> = (0..4099u32).map(|i| ((i * 31 + 7) % 251) as u8).collect();
        let expected_model_pin = format!("blake3:{}", blake3_hex(&model_bytes));
        let expected_exe_sha256 = sha256_hex(&worker_bytes);

        let spec = NativeLaunchSpec {
            build: build.hash,
            grant: grant("observe-serve"),
            budget: default_budget(),
            pages: 2,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: Some(run_root.path().to_path_buf()),
        };

        let obs_raw = match supervisor.observe(&spec, &model_bytes) {
            Ok(bytes) => bytes,
            Err(refusal) if refusal.word == FENCE_NOT_PROVED => {
                assert_not_proved_allowed();
                return;
            }
            Err(refusal) => panic!("observe failed unexpectedly: {refusal:?}"),
        };
        assert!(
            !obs_raw.contains(&b'\n'),
            "observe output must be single line"
        );
        assert!(
            dir_entries(run_root.path()).is_empty(),
            "observe must remove private run dir on completion"
        );

        let obs: Value = serde_json::from_slice(&obs_raw).expect("observe JSON");
        assert_observe_wire_shape(&obs, &expected_model_pin);
        assert_eq!(obs["model"], expected_model_pin);
        assert_eq!(obs["tokenizer"], expected_model_pin);
        assert_eq!(obs["template"], "none");
        assert_eq!(obs["runtime"], "neon-cpu-test");
        assert_eq!(obs["features"], "cpu");
        assert_eq!(obs["backend"], "cpu");
        assert_eq!(obs["library_version"], "1.0.0-test");
        assert_eq!(obs["kernel_sha256"], expected_exe_sha256);
        assert!(obs.get("epoch").is_none());
        assert!(obs.get("model_bytes").is_none());

        let pins = pins_from_observe(&obs);
        let decoded_pins: NativePins =
            serde_json::from_slice(&obs_raw).expect("observe deserializes directly to NativePins");
        assert_eq!(decoded_pins, pins);
        let mut lease = supervisor
            .serve(&spec, &pins, &model_bytes)
            .expect("serve starts under confinement");

        let child_pid = lease.process_id();
        let guest_pid = lease.guest_id().expect("confined child has guest pid");
        let run_dir = lease.run_dir().to_path_buf();
        let sock_path = lease.socket_path().to_path_buf();

        // Verify confinement invariants from host /proc inspection.
        let status = fs::read_to_string(format!("/proc/{guest_pid}/status")).expect("guest status");
        assert!(
            status
                .lines()
                .any(|l| l.split_whitespace().eq(["NoNewPrivs:", "1"]))
        );
        assert!(
            status
                .lines()
                .any(|l| l.split_whitespace().eq(["Seccomp:", "2"]))
        );
        for ns in ["net", "mnt", "pid"] {
            assert_ne!(
                fs::read_link(format!("/proc/{guest_pid}/ns/{ns}")).expect("guest ns"),
                fs::read_link(format!("/proc/self/ns/{ns}")).expect("self ns"),
                "guest must run in private {ns} namespace"
            );
        }
        assert!(
            fs::read(format!("/proc/{guest_pid}/environ"))
                .expect("guest environ")
                .is_empty()
        );
        assert_eq!(
            fs::read_link(format!("/proc/{guest_pid}/cwd")).expect("guest cwd"),
            Path::new("/")
        );
        assert_eq!(
            fs::read_link(format!("/proc/{guest_pid}/fd/2")).expect("guest stderr"),
            Path::new("/dev/null")
        );
        let sentinel_targets: BTreeSet<PathBuf> =
            [sentinel_file.as_raw_fd(), sentinel_listener.as_raw_fd()]
                .into_iter()
                .map(|fd| fs::read_link(format!("/proc/self/fd/{fd}")).expect("self fd target"))
                .collect();
        let guest_fds = open_fd_targets_above_2(&guest_pid.to_string());
        assert!(
            guest_fds.is_disjoint(&sentinel_targets),
            "confined guest inherited a host sentinel fd: {:?}",
            guest_fds
                .intersection(&sentinel_targets)
                .collect::<Vec<_>>()
        );

        // Verify private 0700 run directory and 0600 socket permissions.
        let dir_meta = fs::symlink_metadata(&run_dir).expect("run dir meta");
        assert_eq!(dir_meta.mode() & 0o777, 0o700);
        let sock_meta = fs::symlink_metadata(&sock_path).expect("socket meta");
        assert_eq!(sock_meta.mode() & 0o777, 0o600);

        // Hello handshake over Codec v1.
        send_json(
            &mut lease,
            &json!({"v": 1, "op": "hello", "request_id": 1, "body": {}}),
        );
        let hello = recv_json(&mut lease);
        let serve_epoch = assert_hello_wire_shape(&hello, 1, &obs);
        assert_eq!(hello["v"], 1);
        assert_eq!(hello["op"], "hello");
        assert_eq!(hello["request_id"], 1);
        assert_eq!(hello["epoch"].as_str().expect("serve epoch"), serve_epoch);
        assert_eq!(serve_epoch.len(), 32);
        assert_eq!(hello["body"]["schema"], 1);
        assert_eq!(hello["body"]["model"], expected_model_pin);
        assert_eq!(hello["body"]["epoch"], serve_epoch);
        assert_eq!(hello["body"]["worker"]["kind"], "neon-decode");
        assert_eq!(hello["body"]["worker"]["backend"], "cpu");
        assert_eq!(hello["body"]["worker"]["build_evidence"], "unknown");
        assert_eq!(
            hello["body"]["capabilities"]["input_encodings"],
            json!(["text_json"])
        );
        assert!(hello["body"]["capabilities"].get("sessions").is_none());

        // Qualifying generate call carrying empty text_json region over SCM_RIGHTS.
        let probe_region = br#"{"text":""}"#;
        send_json_with_region(
            &mut lease,
            &json!({
                "v": 1,
                "op": "generate",
                "request_id": 2,
                "epoch": serve_epoch,
                "body": {
                    "input": {
                        "buffer_id": 1,
                        "fd_index": 0,
                        "offset": 0,
                        "length": probe_region.len(),
                        "encoding": "text_json"
                    },
                    "params": {"temperature": 0, "max_tokens": 1},
                    "stream": false
                }
            }),
            probe_region,
        );
        assert_eq!(recv_json(&mut lease)["op"], "accepted");
        assert_eq!(recv_json(&mut lease)["op"], "admitted");
        assert_eq!(recv_json(&mut lease)["op"], "first_token");
        let probe_final = recv_json(&mut lease);
        assert_final_wire_shape(
            &probe_final,
            2,
            &serve_epoch,
            &expected_model_pin,
            &hello["body"]["worker"],
        );
        assert_eq!(probe_final["op"], "final");
        assert_eq!(probe_final["request_id"], 2);
        assert_eq!(probe_final["epoch"], serve_epoch);
        let calls = probe_final["body"]["usage"]["inference_calls"]
            .as_array()
            .expect("inference_calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["output_tokens"], 1);
        assert_eq!(calls[0]["worker"]["kind"], "neon-decode");
        assert_eq!(calls[0]["worker"]["backend"], "cpu");
        assert_eq!(calls[0]["worker"]["identity"]["backend_epoch"], serve_epoch);

        // Seeded text_json generate call with return_token_ids.
        let moon_region = br#"{"text":"moon"}"#;
        let gen_req = json!({
            "v": 1,
            "op": "generate",
            "request_id": 3,
            "epoch": serve_epoch,
            "body": {
                "input": {
                    "buffer_id": 3,
                    "fd_index": 0,
                    "offset": 0,
                    "length": moon_region.len(),
                    "encoding": "text_json"
                },
                "params": {
                    "temperature": 2,
                    "top_k": 5,
                    "top_p": 1,
                    "max_tokens": 12,
                    "seed": 35,
                    "return_token_ids": true
                },
                "stream": false
            }
        });
        send_json_with_region(&mut lease, &gen_req, moon_region);
        assert_eq!(recv_json(&mut lease)["op"], "accepted");
        assert_eq!(recv_json(&mut lease)["op"], "admitted");
        assert_eq!(recv_json(&mut lease)["op"], "first_token");
        let moon_final = recv_json(&mut lease);
        assert_final_wire_shape(
            &moon_final,
            3,
            &serve_epoch,
            &expected_model_pin,
            &hello["body"]["worker"],
        );
        assert_eq!(moon_final["op"], "final");
        assert_eq!(moon_final["body"]["finish_reason"], "length");
        assert_eq!(
            moon_final["body"]["token_ids"]
                .as_array()
                .expect("token_ids")
                .len(),
            12
        );
        assert_eq!(
            moon_final["body"]["prompt_ids_sha256"]
                .as_str()
                .expect("prompt_ids_sha256")
                .len(),
            64
        );

        // Unsupported encoding refused cleanly.
        let chat_region = br#"{"messages":[]}"#;
        send_json_with_region(
            &mut lease,
            &json!({
                "v": 1,
                "op": "generate",
                "request_id": 4,
                "epoch": serve_epoch,
                "body": {
                    "input": {
                        "buffer_id": 4,
                        "fd_index": 0,
                        "offset": 0,
                        "length": chat_region.len(),
                        "encoding": "chat_json"
                    },
                    "params": {"temperature": 0, "max_tokens": 1},
                    "stream": false
                }
            }),
            chat_region,
        );
        let refused = recv_json(&mut lease);
        assert_eq!(refused["op"], "refused");
        assert_eq!(refused["body"]["code"], "unsupported_encoding");

        // Drain + shutdown + clean reap.
        send_json(
            &mut lease,
            &json!({"v": 1, "op": "drain", "request_id": 5, "body": {}}),
        );
        let drained = recv_json(&mut lease);
        assert_eq!(drained["v"], 1);
        assert_eq!(drained["op"], "drained");
        assert_eq!(drained["body"], json!({"drained": true}));

        send_json(
            &mut lease,
            &json!({"v": 1, "op": "shutdown", "request_id": 6, "body": {}}),
        );
        let shutdown = recv_json(&mut lease);
        assert_eq!(shutdown["v"], 1);
        assert_eq!(shutdown["op"], "shutdown");
        assert_eq!(shutdown["body"], json!({}));

        let status = lease.reap().expect("clean reap after shutdown");
        assert!(status.success(), "expected clean exit 0, got {status}");
        assert!(gone(child_pid), "watcher process must be reaped");
        assert!(gone(guest_pid), "guest process must be gone");
        assert!(!run_dir.exists(), "private run dir must be removed");
        assert!(!sock_path.exists(), "socket must be removed");
        assert!(
            dir_entries(run_root.path()).is_empty(),
            "no residual files in run_root"
        );
        drop((sentinel_file, sentinel_listener));
    }

    #[test]
    fn confined_native_child_cannot_read_neighboring_host_file_or_reach_outward_network() {
        let host_dir = tempfile::tempdir_in("/tmp").expect("host dir");
        let secret_file = host_dir.path().join("neighbor-secret.txt");
        fs::write(&secret_file, b"host-only-secret").expect("write secret");
        let escape_write = host_dir.path().join("escaped-write.txt");
        let host_sock_path = host_dir.path().join("host.sock");
        let _host_unix = UnixListener::bind(&host_sock_path).expect("host unix socket");
        let host_tcp = TcpListener::bind("127.0.0.1:0").expect("host tcp listener");
        let host_port = host_tcp.local_addr().expect("tcp addr").port();

        let probe_src = host_dir.path().join("escape_probe.rs");
        let probe_code = format!(
            r#"
use std::fs::{{self, File}};
use std::io::{{Read, Write}};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;

fn main() {{
    let read_neighbor = fs::read({secret:?}).is_ok();
    let write_outside = fs::write({write_out:?}, b"x").is_ok();
    let tcp_connect = TcpStream::connect(("127.0.0.1", {host_port}u16)).is_ok();
    let unix_outside = UnixStream::connect({host_sock:?}).is_ok();
    let mut urand = [0u8; 8];
    let urandom_ok = File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut urand)).is_ok();
    let mut exe_head = [0u8; 4];
    let proc_exe_ok = File::open("/proc/self/exe").and_then(|mut f| f.read_exact(&mut exe_head)).is_ok()
        && exe_head == *b"\x7fELF";
    let env_empty = std::env::vars_os().next().is_none();
    let cwd_root = std::env::current_dir().map_or(false, |p| p == std::path::Path::new("/"));
    let mut stdin_bytes = Vec::new();
    let stdin_ok = std::io::stdin().read_to_end(&mut stdin_bytes).is_ok() && stdin_bytes == b"model-payload";
    let line = format!(
        "{{{{\"read_neighbor\":{{read_neighbor}},\"write_outside\":{{write_outside}},\"tcp_connect\":{{tcp_connect}},\"unix_outside\":{{unix_outside}},\"urandom_ok\":{{urandom_ok}},\"proc_exe_ok\":{{proc_exe_ok}},\"env_empty\":{{env_empty}},\"cwd_root\":{{cwd_root}},\"stdin_ok\":{{stdin_ok}}}}}}\n"
    );
    let _ = std::io::stdout().write_all(line.as_bytes());
}}
"#,
            secret = secret_file.to_string_lossy(),
            write_out = escape_write.to_string_lossy(),
            host_port = host_port,
            host_sock = host_sock_path.to_string_lossy(),
        );
        fs::write(&probe_src, probe_code).expect("write probe source");
        let probe_bin = compile_standalone(&probe_src, "neon-escape-probe");
        let build = pinned_program(&probe_bin);
        let supervisor = NativeSupervisor::new(vec![build.clone()]);
        let run_root = tempfile::tempdir_in("/tmp").expect("run root");
        let spec = NativeLaunchSpec {
            build: build.hash,
            grant: grant("escape-probe"),
            budget: default_budget(),
            pages: 1,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: Some(run_root.path().to_path_buf()),
        };

        let raw = match supervisor.observe(&spec, b"model-payload") {
            Ok(bytes) => bytes,
            Err(refusal) if refusal.word == FENCE_NOT_PROVED => {
                assert_not_proved_allowed();
                let _ = fs::remove_file(&probe_bin);
                return;
            }
            Err(refusal) => panic!("escape probe failed unexpectedly: {refusal:?}"),
        };
        let report: Value = serde_json::from_slice(&raw).expect("probe json");
        assert_eq!(
            report["read_neighbor"], false,
            "must block neighboring file read"
        );
        assert_eq!(
            report["write_outside"], false,
            "must block write outside run dir"
        );
        assert_eq!(
            report["tcp_connect"], false,
            "must block outward/loopback TCP"
        );
        assert_eq!(
            report["unix_outside"], false,
            "must block host Unix socket outside run dir"
        );
        assert_eq!(report["urandom_ok"], true, "must admit /dev/urandom");
        assert_eq!(
            report["proc_exe_ok"], true,
            "must admit reading /proc/self/exe"
        );
        assert_eq!(report["env_empty"], true, "environment must be empty");
        assert_eq!(report["cwd_root"], true, "cwd must be /");
        assert_eq!(
            report["stdin_ok"], true,
            "stdin fd 0 must carry exact model bytes"
        );
        assert!(!escape_write.exists());
        assert!(dir_entries(run_root.path()).is_empty());
        let _ = fs::remove_file(&probe_bin);
    }

    #[test]
    fn pin_verification_before_both_observe_and_serve_refuses_tampering_and_restores_cleanly() {
        let dir = tempfile::tempdir_in("/tmp").expect("tamper dir");
        let copy_path = dir.path().join("worker-copy");
        let approved_bytes = fs::read(worker_binary()).expect("read worker");
        fs::write(&copy_path, &approved_bytes).expect("write copy");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&copy_path, fs::Permissions::from_mode(0o755)).expect("chmod");
        }

        let build = pinned_program(&copy_path);
        let supervisor = NativeSupervisor::new(vec![build.clone()]);
        let run_root = tempfile::tempdir_in("/tmp").expect("run root");
        let model = b"pin-test-model-bytes";
        let spec = NativeLaunchSpec {
            build: build.hash,
            grant: grant("pin-tamper"),
            budget: default_budget(),
            pages: 2,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: Some(run_root.path().to_path_buf()),
        };

        let obs_raw = match supervisor.observe(&spec, model) {
            Ok(bytes) => bytes,
            Err(refusal) if refusal.word == FENCE_NOT_PROVED => {
                assert_not_proved_allowed();
                return;
            }
            Err(refusal) => panic!("initial observe failed: {refusal:?}"),
        };
        let obs: Value = serde_json::from_slice(&obs_raw).expect("obs json");
        let pins = pins_from_observe(&obs);

        // Tamper on disk before observe -> refused before exec.
        let mut tampered = approved_bytes.clone();
        tampered.push(0x90);
        fs::write(&copy_path, &tampered).expect("write tampered");
        assert_eq!(
            supervisor.observe(&spec, model).unwrap_err().word,
            CHILD_BUILD_NOT_PINNED
        );
        assert!(dir_entries(run_root.path()).is_empty());

        // Also refused before serve (tampering between observe and serve).
        assert_eq!(
            supervisor
                .serve(&spec, &pins, model)
                .err()
                .expect("tampered serve refused")
                .word,
            CHILD_BUILD_NOT_PINNED
        );
        assert!(dir_entries(run_root.path()).is_empty());

        // Restore approved binary -> serve succeeds cleanly under confinement.
        fs::write(&copy_path, &approved_bytes).expect("restore approved");
        let mut lease = supervisor
            .serve(&spec, &pins, model)
            .expect("restored binary serves cleanly");
        send_json(
            &mut lease,
            &json!({"v": 1, "op": "hello", "request_id": 1, "body": {}}),
        );
        assert_eq!(recv_json(&mut lease)["op"], "hello");
        send_json(
            &mut lease,
            &json!({"v": 1, "op": "shutdown", "request_id": 2, "body": {}}),
        );
        let shutdown = recv_json(&mut lease);
        assert_eq!(shutdown["op"], "shutdown");
        assert_eq!(shutdown["body"], json!({}));
        assert!(lease.reap().expect("reap restored").success());
        assert!(dir_entries(run_root.path()).is_empty());
    }

    #[test]
    fn reap_and_cleanup_across_failure_before_ready_cancellation_and_revocation() {
        let build = pinned_program(worker_binary());
        let supervisor = NativeSupervisor::new(vec![build.clone()]);
        let run_root = tempfile::tempdir_in("/tmp").expect("run root");
        let model = b"lifecycle-model-bytes";
        let spec = NativeLaunchSpec {
            build: build.hash,
            grant: grant("lifecycle-a"),
            budget: default_budget(),
            pages: 4,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: Some(run_root.path().to_path_buf()),
        };

        let obs_raw = match supervisor.observe(&spec, model) {
            Ok(bytes) => bytes,
            Err(refusal) if refusal.word == FENCE_NOT_PROVED => {
                assert_not_proved_allowed();
                return;
            }
            Err(refusal) => panic!("observe failed: {refusal:?}"),
        };
        let obs: Value = serde_json::from_slice(&obs_raw).expect("obs json");
        let pins = pins_from_observe(&obs);

        // 1. Failure before `ready`: mismatched pin causes worker to exit without binding.
        let mut wrong_pins = pins.clone();
        wrong_pins.model = format!(
            "blake3:{}",
            blake3_hex(b"different-model-bytes-causing-pin-mismatch")
        );
        assert_eq!(
            supervisor
                .serve(&spec, &wrong_pins, model)
                .err()
                .expect("pin mismatch fails before ready")
                .word,
            CHILD_NOT_STARTED
        );
        assert!(
            dir_entries(run_root.path()).is_empty(),
            "failure before ready must remove config and private run dir"
        );

        // 2. Cooperative cancellation and hard lease interruption after acceptance during generation.
        let mut lease = supervisor.serve(&spec, &pins, model).expect("serve 1");
        let pid_1 = lease.process_id();
        let guest_1 = lease.guest_id().expect("guest 1");
        let run_dir_1 = lease.run_dir().to_path_buf();
        let sock_1 = lease.socket_path().to_path_buf();

        send_json(
            &mut lease,
            &json!({"v": 1, "op": "hello", "request_id": 1, "body": {}}),
        );
        let epoch_1 = recv_json(&mut lease)["epoch"]
            .as_str()
            .expect("epoch 1")
            .to_string();

        let region = br#"{"text":"cancel me"}"#;
        send_json_with_region(
            &mut lease,
            &json!({
                "v": 1,
                "op": "generate",
                "request_id": 10,
                "epoch": epoch_1,
                "body": {
                    "input": {
                        "buffer_id": 10,
                        "fd_index": 0,
                        "offset": 0,
                        "length": region.len(),
                        "encoding": "text_json"
                    },
                    "params": {"temperature": 0, "max_tokens": 500},
                    "stream": true
                }
            }),
            region,
        );
        assert_eq!(recv_json(&mut lease)["op"], "accepted");
        send_json(
            &mut lease,
            &json!({"v": 1, "op": "cancel", "request_id": 11, "epoch": epoch_1, "body": {"request_id": 10}}),
        );
        let released = recv_json(&mut lease);
        assert_eq!(released["op"], "released");
        assert_eq!(released["request_id"], 10);
        assert_eq!(released["body"]["outcome"], "cancelled");

        // Start another call, confirm accepted, then interrupt abruptly via lease.cancel().
        send_json_with_region(
            &mut lease,
            &json!({
                "v": 1,
                "op": "generate",
                "request_id": 12,
                "epoch": epoch_1,
                "body": {
                    "input": {
                        "buffer_id": 12,
                        "fd_index": 0,
                        "offset": 0,
                        "length": region.len(),
                        "encoding": "text_json"
                    },
                    "params": {"temperature": 0, "max_tokens": 500},
                    "stream": true
                }
            }),
            region,
        );
        assert_eq!(recv_json(&mut lease)["op"], "accepted");
        lease.cancel();

        assert!(gone(pid_1), "cancelled watcher must be reaped");
        assert!(gone(guest_1), "cancelled guest must be gone");
        assert!(!run_dir_1.exists(), "cancelled run dir must be removed");
        assert!(!sock_1.exists(), "cancelled socket must be removed");
        assert!(dir_entries(run_root.path()).is_empty());

        // 3. Revocation mid-generation cleans up immediately and refuses further starts under grant.
        let revoked_grant = grant("lifecycle-revoked");
        let spec_rev = NativeLaunchSpec {
            grant: revoked_grant,
            ..spec.clone()
        };
        let mut lease_rev = supervisor
            .serve(&spec_rev, &pins, model)
            .expect("serve revoked grant");
        let pid_2 = lease_rev.process_id();
        let guest_2 = lease_rev.guest_id().expect("guest 2");
        let run_dir_2 = lease_rev.run_dir().to_path_buf();

        send_json(
            &mut lease_rev,
            &json!({"v": 1, "op": "hello", "request_id": 1, "body": {}}),
        );
        let epoch_2 = recv_json(&mut lease_rev)["epoch"]
            .as_str()
            .expect("epoch 2")
            .to_string();
        send_json_with_region(
            &mut lease_rev,
            &json!({
                "v": 1,
                "op": "generate",
                "request_id": 20,
                "epoch": epoch_2,
                "body": {
                    "input": {
                        "buffer_id": 20,
                        "fd_index": 0,
                        "offset": 0,
                        "length": region.len(),
                        "encoding": "text_json"
                    },
                    "params": {"temperature": 0, "max_tokens": 500},
                    "stream": true
                }
            }),
            region,
        );
        assert_eq!(recv_json(&mut lease_rev)["op"], "accepted");

        assert_eq!(supervisor.revoke(&revoked_grant), 1);
        assert!(gone(pid_2), "revoked watcher must be reaped");
        assert!(gone(guest_2), "revoked guest must be gone");
        assert!(!run_dir_2.exists(), "revoked run dir must be removed");
        assert_eq!(
            lease_rev
                .recv_frame(Duration::from_secs(2))
                .unwrap_err()
                .word,
            CHILD_REVOKED
        );
        drop(lease_rev);
        assert_eq!(
            supervisor.observe(&spec_rev, model).unwrap_err().word,
            CHILD_REVOKED
        );
        assert_eq!(
            supervisor
                .serve(&spec_rev, &pins, model)
                .err()
                .expect("revoked serve refused")
                .word,
            CHILD_REVOKED
        );

        // 4. Subsequent clean launch succeeds with a fresh epoch (no stale epoch or files).
        let spec_clean = NativeLaunchSpec {
            grant: grant("lifecycle-clean"),
            ..spec
        };
        let mut clean = supervisor
            .serve(&spec_clean, &pins, model)
            .expect("subsequent clean launch");
        send_json(
            &mut clean,
            &json!({"v": 1, "op": "hello", "request_id": 1, "body": {}}),
        );
        let epoch_3 = recv_json(&mut clean)["epoch"]
            .as_str()
            .expect("epoch 3")
            .to_string();
        assert_ne!(epoch_3, epoch_1);
        assert_ne!(epoch_3, epoch_2);
        send_json(
            &mut clean,
            &json!({"v": 1, "op": "shutdown", "request_id": 2, "body": {}}),
        );
        let shutdown = recv_json(&mut clean);
        assert_eq!(shutdown["op"], "shutdown");
        assert_eq!(shutdown["body"], json!({}));
        assert!(clean.reap().expect("clean reap").success());
        assert!(dir_entries(run_root.path()).is_empty());
    }

    #[test]
    fn host_closes_unexpected_peer_fds_and_enforces_frame_length_and_timeout() {
        let dir = tempfile::tempdir_in("/tmp").expect("hostile dir");
        let src = dir.path().join("hostile_worker.rs");
        let code = format!(
            r#"
use std::fs::{{self, File, Permissions}};
use std::io::{{Read, Write}};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::time::Duration;

#[repr(C)]
struct IoVec {{ iov_base: *mut u8, iov_len: usize }}
#[repr(C)]
struct MsgHdr {{
    msg_name: *mut u8, msg_namelen: u32,
    msg_iov: *mut IoVec, msg_iovlen: usize,
    msg_control: *mut u8, msg_controllen: usize,
    msg_flags: i32,
}}
#[repr(C, align(8))]
struct CmsgOneFd([u8; 24]);

#[cfg(target_arch = "x86_64")]
const SYS_SENDMSG: usize = 46;
#[cfg(target_arch = "aarch64")]
const SYS_SENDMSG: usize = 211;

fn sendmsg_fd(sock: i32, data: &[u8], attach: i32) {{
    let mut b = data.to_vec();
    let mut iov = [IoVec {{ iov_base: b.as_mut_ptr(), iov_len: b.len() }}];
    let mut cbuf = CmsgOneFd([0u8; 24]);
    cbuf.0[0..8].copy_from_slice(&20usize.to_ne_bytes());
    cbuf.0[8..12].copy_from_slice(&1i32.to_ne_bytes());
    cbuf.0[12..16].copy_from_slice(&1i32.to_ne_bytes());
    cbuf.0[16..20].copy_from_slice(&attach.to_ne_bytes());
    let msg = MsgHdr {{
        msg_name: std::ptr::null_mut(), msg_namelen: 0,
        msg_iov: iov.as_mut_ptr(), msg_iovlen: 1,
        msg_control: cbuf.0.as_mut_ptr(), msg_controllen: 24,
        msg_flags: 0,
    }};
    let _res: isize;
    #[cfg(target_arch = "x86_64")]
    unsafe {{
        std::arch::asm!(
            "syscall",
            inlateout("rax") SYS_SENDMSG as isize => _res,
            in("rdi") sock as usize,
            in("rsi") (&raw const msg) as usize,
            in("rdx") 0x4000usize,
            in("r10") 0usize,
            in("r8") 0usize,
            lateout("rcx") _, lateout("r11") _, options(nostack)
        );
    }}
    #[cfg(target_arch = "aarch64")]
    unsafe {{
        std::arch::asm!(
            "svc 0",
            in("x8") SYS_SENDMSG,
            inlateout("x0") sock as isize => _res,
            in("x1") (&raw const msg) as usize,
            in("x2") 0x4000usize,
            in("x3") 0usize,
            in("x4") 0usize,
            options(nostack)
        );
    }}
}}

fn main() {{
    let args: Vec<String> = std::env::args().collect();
    let sock_path = &args[3];
    let listener = UnixListener::bind(sock_path).unwrap();
    fs::set_permissions(sock_path, Permissions::from_mode(0o600)).unwrap();
    let mut out = std::io::stdout().lock();
    out.write_all(b"ready\n").unwrap();
    out.flush().unwrap();
    let (mut stream, _) = listener.accept().unwrap();
    loop {{
        let mut hdr = [0u8; 8];
        if stream.read_exact(&mut hdr).is_err() {{ break; }}
        let len = u64::from_be_bytes(hdr) as usize;
        let mut body = vec![0u8; len];
        if stream.read_exact(&mut body).is_err() {{ break; }}
        match body.as_slice() {{
            b"send-unexpected-fd" => {{
                let cfg = File::open(&args[2]).unwrap();
                let payload = b"{{\"ok\":true}}";
                let mut frame = (payload.len() as u64).to_be_bytes().to_vec();
                frame.extend_from_slice(payload);
                sendmsg_fd(stream.as_raw_fd(), &frame, cfg.as_raw_fd());
            }}
            b"send-malformed-len" => {{
                let huge = ({max_len}u64 + 1).to_be_bytes();
                let _ = stream.write_all(&huge);
            }}
            b"hang" => {{
                std::thread::sleep(Duration::from_secs(30));
            }}
            _ => break,
        }}
    }}
}}
"#,
            max_len = MAX_FRAME_PAYLOAD_BYTES,
        );
        fs::write(&src, code).expect("write hostile worker");
        let bin = compile_standalone(&src, "neon-hostile-worker");
        let build = pinned_program(&bin);
        let supervisor = NativeSupervisor::new(vec![build.clone()]);
        let run_root = tempfile::tempdir_in("/tmp").expect("run root");
        let pins = NativePins {
            model: "blake3:0".into(),
            tokenizer: "blake3:0".into(),
            template: "none".into(),
            runtime: "hostile".into(),
            features: String::new(),
            backend: "cpu".into(),
            library_version: "0".into(),
            kernel_sha256: "0".into(),
        };
        let spec = NativeLaunchSpec {
            build: build.hash,
            grant: grant("hostile-1"),
            budget: default_budget(),
            pages: 1,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: Some(run_root.path().to_path_buf()),
        };

        let mut lease = match supervisor.serve(&spec, &pins, b"m") {
            Ok(lease) => lease,
            Err(refusal) if refusal.word == FENCE_NOT_PROVED => {
                assert_not_proved_allowed();
                let _ = fs::remove_file(&bin);
                return;
            }
            Err(refusal) => panic!("hostile serve failed: {refusal:?}"),
        };

        // Unexpected peer fds received over SCM_RIGHTS must be closed (0 leaked across 32 frames).
        let unique_target = lease.run_dir().join("config.json");
        assert_eq!(count_self_fds_targeting(&unique_target), 0);
        for _ in 0..32 {
            lease
                .send_frame(b"send-unexpected-fd")
                .expect("send request");
            let reply = lease
                .recv_frame(Duration::from_secs(5))
                .expect("recv reply");
            assert_eq!(reply, br#"{"ok":true}"#);
        }
        assert_eq!(
            count_self_fds_targeting(&unique_target),
            0,
            "unexpected peer fds pointing to {} leaked in host",
            unique_target.display()
        );

        // Malformed frame length (> 64 MiB) refuses with CHILD_ENDED and cleans up.
        let pid_a = lease.process_id();
        let dir_a = lease.run_dir().to_path_buf();
        lease
            .send_frame(b"send-malformed-len")
            .expect("send malformed trigger");
        assert_eq!(
            lease.recv_frame(Duration::from_secs(5)).unwrap_err().word,
            CHILD_ENDED
        );
        assert!(gone(pid_a));
        assert!(!dir_a.exists());
        // Already ended lease refuses further recv_frame with CHILD_ENDED.
        assert_eq!(
            lease.recv_frame(Duration::from_secs(1)).unwrap_err().word,
            CHILD_ENDED
        );
        drop(lease);

        // Timeout refuses with CHILD_OUT_OF_BUDGET naming budget.setting and cleans up.
        let mut lease_b = supervisor
            .serve(&spec, &pins, b"m")
            .expect("hostile serve 2");
        let pid_b = lease_b.process_id();
        let dir_b = lease_b.run_dir().to_path_buf();
        lease_b.send_frame(b"hang").expect("send hang");
        let err = lease_b.recv_frame(Duration::from_millis(150)).unwrap_err();
        assert_eq!(err.word, CHILD_OUT_OF_BUDGET);
        assert!(err.why.contains(BUDGET_SETTING.as_str()), "{err:?}");
        assert!(gone(pid_b));
        assert!(!dir_b.exists());
        drop(lease_b);

        assert!(dir_entries(run_root.path()).is_empty());
        let _ = fs::remove_file(&bin);
    }

    #[test]
    fn socket_mode_budget_overflow_and_reap_timeout_are_enforced_with_cleanup() {
        let dir = tempfile::tempdir_in("/tmp").expect("edge dir");
        let src = dir.path().join("edge_worker.rs");
        let code = r#"
use std::fs::{self, Permissions};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("");
    let sock_path = &args[3];
    let mut model = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut model);
    if mode != "serve" {
        return;
    }
    match model.as_slice() {
        b"bad-mode" => {
            let _l = UnixListener::bind(sock_path).unwrap();
            fs::set_permissions(sock_path, Permissions::from_mode(0o644)).unwrap();
            let mut out = std::io::stdout().lock();
            out.write_all(b"ready
").unwrap();
            out.flush().unwrap();
            std::thread::sleep(Duration::from_secs(5));
        }
        b"no-socket" => {
            let mut out = std::io::stdout().lock();
            out.write_all(b"ready
").unwrap();
            out.flush().unwrap();
            std::thread::sleep(Duration::from_secs(5));
        }
        b"big-frame" => {
            let l = UnixListener::bind(sock_path).unwrap();
            fs::set_permissions(sock_path, Permissions::from_mode(0o600)).unwrap();
            let mut out = std::io::stdout().lock();
            out.write_all(b"ready
").unwrap();
            out.flush().unwrap();
            let (mut s, _) = l.accept().unwrap();
            let payload = vec![0x61u8; 4096];
            let _ = s.write_all(&(payload.len() as u64).to_be_bytes());
            let _ = s.write_all(&payload);
            std::thread::sleep(Duration::from_secs(5));
        }
        b"refuse-reap" => {
            let l = UnixListener::bind(sock_path).unwrap();
            fs::set_permissions(sock_path, Permissions::from_mode(0o600)).unwrap();
            let mut out = std::io::stdout().lock();
            out.write_all(b"ready
").unwrap();
            out.flush().unwrap();
            let (_s, _) = l.accept().unwrap();
            std::thread::sleep(Duration::from_secs(30));
        }
        _ => {}
    }
}
"#;
        fs::write(&src, code).expect("write edge worker");
        let bin = compile_standalone(&src, "neon-edge-worker");
        let build = pinned_program(&bin);
        let supervisor = NativeSupervisor::new(vec![build.clone()]);
        let run_root = tempfile::tempdir_in("/tmp").expect("run root");
        let pins = NativePins {
            model: "blake3:0".into(),
            tokenizer: "blake3:0".into(),
            template: "none".into(),
            runtime: "edge".into(),
            features: String::new(),
            backend: "cpu".into(),
            library_version: "0".into(),
            kernel_sha256: "0".into(),
        };
        let mut budget = default_budget();
        budget.answer_bytes = 1024;
        let spec = NativeLaunchSpec {
            build: build.hash,
            grant: grant("edge-cases"),
            budget: budget.clone(),
            pages: 1,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: Some(run_root.path().to_path_buf()),
        };

        match supervisor.serve(&spec, &pins, b"bad-mode") {
            Err(refusal) if refusal.word == FENCE_NOT_PROVED => {
                assert_not_proved_allowed();
                let _ = fs::remove_file(&bin);
                return;
            }
            Err(refusal) => assert_eq!(refusal.word, CHILD_NOT_STARTED),
            Ok(_) => panic!("0644 socket must be refused"),
        }
        assert!(dir_entries(run_root.path()).is_empty());

        assert_eq!(
            supervisor
                .serve(&spec, &pins, b"no-socket")
                .err()
                .expect("missing socket refused")
                .word,
            CHILD_NOT_STARTED
        );
        assert!(dir_entries(run_root.path()).is_empty());

        let mut big = supervisor
            .serve(&spec, &pins, b"big-frame")
            .expect("big-frame serve");
        let big_pid = big.process_id();
        let big_dir = big.run_dir().to_path_buf();
        let err = big.recv_frame(Duration::from_secs(5)).unwrap_err();
        assert_eq!(err.word, CHILD_OUT_OF_BUDGET);
        assert!(err.why.contains(BUDGET_SETTING.as_str()), "{err:?}");
        assert!(gone(big_pid));
        assert!(!big_dir.exists());
        drop(big);

        let mut quick_spec = spec;
        quick_spec.budget.step = Duration::from_millis(1500);
        let stubborn = supervisor
            .serve(&quick_spec, &pins, b"refuse-reap")
            .expect("refuse-reap serve");
        let stub_pid = stubborn.process_id();
        let stub_dir = stubborn.run_dir().to_path_buf();
        let reap_err = stubborn.reap().unwrap_err();
        assert_eq!(reap_err.word, CHILD_OUT_OF_BUDGET);
        assert!(
            reap_err.why.contains(BUDGET_SETTING.as_str()),
            "{reap_err:?}"
        );
        assert!(gone(stub_pid));
        assert!(!stub_dir.exists());

        assert!(dir_entries(run_root.path()).is_empty());
        let _ = fs::remove_file(&bin);
    }

    fn revoke_race_worker_binary() -> &'static PathBuf {
        static BIN: OnceLock<PathBuf> = OnceLock::new();
        BIN.get_or_init(|| {
            let out_dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
            fs::create_dir_all(out_dir).expect("create test tmpdir");
            let src = out_dir.join(format!("revoke_race_worker_{}.rs", std::process::id()));
            let code = r#"
use std::fs::{self, Permissions};
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::time::Duration;

fn write_marker(config_path: &str, name: &str) {
    let run_dir = Path::new(config_path).parent().unwrap();
    fs::write(run_dir.join(name), b"1").unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("");
    let config_path = args.get(2).map(String::as_str).unwrap_or("");
    let mut model = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut model);
    match (mode, model.as_slice()) {
        ("observe", b"stall-stdout") => {
            write_marker(config_path, "started");
            std::thread::sleep(Duration::from_secs(30));
        }
        ("observe", b"stall-after-stdout") => {
            {
                let mut out = std::io::stdout().lock();
                out.write_all(b"{\"ok\":true}\n").unwrap();
                out.flush().unwrap();
            }
            #[allow(unsafe_code)]
            // SAFETY: fd 1 is no longer used by this worker after closing stdout to signal EOF.
            let stdout_fd = unsafe { std::os::fd::OwnedFd::from_raw_fd(1) };
            drop(stdout_fd);
            write_marker(config_path, "stdout-closed");
            std::thread::sleep(Duration::from_secs(30));
        }
        ("serve", b"stall-ready") => {
            write_marker(config_path, "started");
            std::thread::sleep(Duration::from_secs(30));
        }
        ("serve", b"partial-ready") => {
            let mut out = std::io::stdout().lock();
            out.write_all(b"rea").unwrap();
            out.flush().unwrap();
            write_marker(config_path, "started");
            std::thread::sleep(Duration::from_secs(30));
        }
        ("serve", b"ready-then-sleep") => {
            let sock_path = &args[3];
            let _l = UnixListener::bind(sock_path).unwrap();
            fs::set_permissions(sock_path, Permissions::from_mode(0o600)).unwrap();
            write_marker(config_path, "pre-ready");
            let mut out = std::io::stdout().lock();
            out.write_all(b"ready\n").unwrap();
            out.flush().unwrap();
            std::thread::sleep(Duration::from_secs(30));
        }
        ("serve", b"accept-then-silent") => {
            let sock_path = &args[3];
            let l = UnixListener::bind(sock_path).unwrap();
            fs::set_permissions(sock_path, Permissions::from_mode(0o600)).unwrap();
            let mut out = std::io::stdout().lock();
            out.write_all(b"ready\n").unwrap();
            out.flush().unwrap();
            let (mut s, _) = l.accept().unwrap();
            let mut hdr = [0u8; 8];
            if s.read_exact(&mut hdr).is_ok() {
                let len = u64::from_be_bytes(hdr) as usize;
                let mut body = vec![0u8; len];
                if s.read_exact(&mut body).is_ok() {
                    let reply = b"accepted";
                    let _ = s.write_all(&(reply.len() as u64).to_be_bytes());
                    let _ = s.write_all(reply);
                    let _ = s.flush();
                }
            }
            std::thread::sleep(Duration::from_secs(30));
        }
        ("serve", b"block-send") => {
            let sock_path = &args[3];
            let l = UnixListener::bind(sock_path).unwrap();
            fs::set_permissions(sock_path, Permissions::from_mode(0o600)).unwrap();
            let mut out = std::io::stdout().lock();
            out.write_all(b"ready\n").unwrap();
            out.flush().unwrap();
            let (_s, _) = l.accept().unwrap();
            write_marker(config_path, "connected");
            std::thread::sleep(Duration::from_secs(30));
        }
        ("serve", b"stay-alive-on-eof") => {
            let sock_path = &args[3];
            let l = UnixListener::bind(sock_path).unwrap();
            fs::set_permissions(sock_path, Permissions::from_mode(0o600)).unwrap();
            let mut out = std::io::stdout().lock();
            out.write_all(b"ready\n").unwrap();
            out.flush().unwrap();
            let (_s, _) = l.accept().unwrap();
            std::thread::sleep(Duration::from_secs(30));
        }
        _ => {}
    }
}
"#;
            fs::write(&src, code).expect("write revoke race worker");
            let bin = compile_standalone(&src, "neon-revoke-race-worker");
            let _ = fs::remove_file(&src);
            bin
        })
    }

    fn race_test_pins() -> NativePins {
        NativePins {
            model: "blake3:0".into(),
            tokenizer: "blake3:0".into(),
            template: "none".into(),
            runtime: "revoke-race".into(),
            features: String::new(),
            backend: "cpu".into(),
            library_version: "0".into(),
            kernel_sha256: "0".into(),
        }
    }

    fn wait_for_marker(
        run_root: &Path,
        marker: &str,
        finished: &std::sync::atomic::AtomicBool,
        timeout: Duration,
    ) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < deadline {
            if finished.load(std::sync::atomic::Ordering::SeqCst) {
                return false;
            }
            if let Ok(entries) = fs::read_dir(run_root) {
                for entry in entries.flatten() {
                    if entry.path().join(marker).exists() {
                        return true;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }

    #[test]
    fn concurrent_revoke_precedence_during_in_flight_recv_and_send() {
        use std::sync::{Arc, Barrier};

        let build = pinned_program(revoke_race_worker_binary());
        let supervisor = Arc::new(NativeSupervisor::new(vec![build.clone()]));
        let pins = race_test_pins();
        let run_root = tempfile::tempdir_in("/tmp").expect("run root");

        // (a) Thread A blocked inside in-flight `recv_frame` after worker accepted a request and
        // stays silent; Thread B concurrently revokes the grant -> MUST receive CHILD_REVOKED.
        for (idx, delay_ms) in [0u64, 5, 25, 60].into_iter().enumerate() {
            let g = grant(&format!("concurrent-recv-{idx}"));
            let spec = NativeLaunchSpec {
                build: build.hash,
                grant: g,
                budget: default_budget(),
                pages: 1,
                input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
                run_root: Some(run_root.path().to_path_buf()),
            };
            let mut lease = match supervisor.serve(&spec, &pins, b"accept-then-silent") {
                Ok(lease) => lease,
                Err(refusal) if refusal.word == FENCE_NOT_PROVED => {
                    assert_not_proved_allowed();
                    return;
                }
                Err(refusal) => panic!("serve accept-then-silent failed: {refusal:?}"),
            };
            let pid = lease.process_id();
            let guest_pid = lease.guest_id().expect("guest pid");
            let run_dir = lease.run_dir().to_path_buf();

            lease.send_frame(b"request").expect("send request");
            let ack = lease.recv_frame(Duration::from_secs(5)).expect("recv ack");
            assert_eq!(ack, b"accepted");

            let barrier = Arc::new(Barrier::new(2));
            let (recv_res, revoked_count) = std::thread::scope(|scope| {
                let sup = Arc::clone(&supervisor);
                let b = Arc::clone(&barrier);
                let revoker = scope.spawn(move || {
                    b.wait();
                    if delay_ms > 0 {
                        std::thread::sleep(Duration::from_millis(delay_ms));
                    }
                    sup.revoke(&g)
                });
                barrier.wait();
                let res = lease.recv_frame(Duration::from_secs(10));
                let count = revoker.join().expect("join revoker");
                (res, count)
            });

            assert_eq!(
                revoked_count, 1,
                "revoke must take back the live child (iter {idx})"
            );
            let refusal = recv_res.expect_err("in-flight recv_frame must refuse on revoke");
            assert_eq!(
                refusal.word, CHILD_REVOKED,
                "expected CHILD_REVOKED during in-flight recv_frame (delay {delay_ms}ms), got {refusal:?}"
            );
            assert!(gone(pid), "watcher {pid} must be reaped");
            assert!(gone(guest_pid), "guest {guest_pid} must be gone");
            assert!(!run_dir.exists(), "run dir must be cleaned");
            assert_eq!(
                lease.recv_frame(Duration::from_secs(1)).unwrap_err().word,
                CHILD_REVOKED
            );
            drop(lease);
            assert!(dir_entries(run_root.path()).is_empty());
        }

        // Also exercise in-flight `send_frame` and `send_frame_with_region` blocked on a full
        // AF_UNIX send buffer while `revoke` runs concurrently -> MUST receive CHILD_REVOKED.
        let large_payload = vec![0x42u8; 4 * 1024 * 1024];
        for (idx, with_region) in [false, true].into_iter().enumerate() {
            let g = grant(&format!("concurrent-send-{idx}"));
            let spec = NativeLaunchSpec {
                build: build.hash,
                grant: g,
                budget: default_budget(),
                pages: 1,
                input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
                run_root: Some(run_root.path().to_path_buf()),
            };
            let mut lease = supervisor
                .serve(&spec, &pins, b"block-send")
                .expect("serve block-send");
            let pid = lease.process_id();
            let guest_pid = lease.guest_id().expect("guest pid");
            let run_dir = lease.run_dir().to_path_buf();
            let connected_flag = std::sync::atomic::AtomicBool::new(false);
            assert!(
                wait_for_marker(
                    run_root.path(),
                    "connected",
                    &connected_flag,
                    Duration::from_secs(5),
                ),
                "worker did not accept socket connection"
            );

            let barrier = Arc::new(Barrier::new(2));
            let (send_res, revoked_count) = std::thread::scope(|scope| {
                let sup = Arc::clone(&supervisor);
                let b = Arc::clone(&barrier);
                let revoker = scope.spawn(move || {
                    b.wait();
                    std::thread::sleep(Duration::from_millis(40));
                    sup.revoke(&g)
                });
                barrier.wait();
                let res = if with_region {
                    lease.send_frame_with_region(&large_payload, b"region-bytes")
                } else {
                    lease.send_frame(&large_payload)
                };
                let count = revoker.join().expect("join revoker");
                (res, count)
            });

            assert_eq!(revoked_count, 1);
            let refusal = send_res.expect_err("in-flight send must refuse on revoke");
            assert_eq!(
                refusal.word, CHILD_REVOKED,
                "expected CHILD_REVOKED during in-flight send (with_region={with_region}), got {refusal:?}"
            );
            assert!(gone(pid));
            assert!(gone(guest_pid));
            assert!(!run_dir.exists());
            drop(lease);
            assert!(dir_entries(run_root.path()).is_empty());
        }
    }

    #[test]
    fn concurrent_revoke_precedence_during_in_flight_reap() {
        use std::sync::{Arc, Barrier};

        let build = pinned_program(revoke_race_worker_binary());
        let supervisor = Arc::new(NativeSupervisor::new(vec![build.clone()]));
        let pins = race_test_pins();
        let run_root = tempfile::tempdir_in("/tmp").expect("run root");

        // (b) Thread A blocked inside `reap()` while worker stays running; Thread B revokes grant
        // concurrently across tight and relaxed delays -> MUST return Err(CHILD_REVOKED), never Ok.
        for (idx, delay_ms) in [0u64, 1, 2, 5, 10, 25, 50].into_iter().enumerate() {
            let g = grant(&format!("concurrent-reap-{idx}"));
            let spec = NativeLaunchSpec {
                build: build.hash,
                grant: g,
                budget: default_budget(),
                pages: 1,
                input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
                run_root: Some(run_root.path().to_path_buf()),
            };
            let lease = match supervisor.serve(&spec, &pins, b"stay-alive-on-eof") {
                Ok(lease) => lease,
                Err(refusal) if refusal.word == FENCE_NOT_PROVED => {
                    assert_not_proved_allowed();
                    return;
                }
                Err(refusal) => panic!("serve stay-alive-on-eof failed: {refusal:?}"),
            };
            let pid = lease.process_id();
            let guest_pid = lease.guest_id().expect("guest pid");
            let run_dir = lease.run_dir().to_path_buf();

            let barrier = Arc::new(Barrier::new(2));
            let (reap_res, revoked_count) = std::thread::scope(|scope| {
                let sup = Arc::clone(&supervisor);
                let b = Arc::clone(&barrier);
                let revoker = scope.spawn(move || {
                    b.wait();
                    if delay_ms > 0 {
                        std::thread::sleep(Duration::from_millis(delay_ms));
                    }
                    sup.revoke(&g)
                });
                barrier.wait();
                let res = lease.reap();
                let count = revoker.join().expect("join revoker");
                (res, count)
            });

            assert_eq!(revoked_count, 1, "revoke must take back live child");
            let refusal = reap_res.expect_err("reap under concurrent revoke must never return Ok");
            assert_eq!(
                refusal.word, CHILD_REVOKED,
                "expected CHILD_REVOKED during in-flight reap (delay {delay_ms}ms), got {refusal:?}"
            );
            assert!(gone(pid), "watcher {pid} must be reaped");
            assert!(gone(guest_pid), "guest {guest_pid} must be gone");
            assert!(!run_dir.exists(), "run dir must be cleaned");
            assert!(dir_entries(run_root.path()).is_empty());
        }
    }

    #[test]
    fn concurrent_revoke_precedence_during_in_flight_observe_and_serve() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let build = pinned_program(revoke_race_worker_binary());
        let supervisor = Arc::new(NativeSupervisor::new(vec![build.clone()]));
        let pins = race_test_pins();

        // (c1) Concurrent revoke while `observe` is blocked in `read_stdout` and in its exit-wait
        // loop after stdout EOF -> MUST return Err(CHILD_REVOKED).
        for (label, model_bytes, marker) in [
            ("observe-stall-stdout", &b"stall-stdout"[..], "started"),
            (
                "observe-stall-after-stdout",
                &b"stall-after-stdout"[..],
                "stdout-closed",
            ),
        ] {
            let run_root = tempfile::tempdir_in("/tmp").expect("run root");
            let g = grant(label);
            let spec = NativeLaunchSpec {
                build: build.hash,
                grant: g,
                budget: default_budget(),
                pages: 1,
                input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
                run_root: Some(run_root.path().to_path_buf()),
            };
            let finished = Arc::new(AtomicBool::new(false));
            let (obs_res, (saw_marker, revoked_count)) = std::thread::scope(|scope| {
                let sup = Arc::clone(&supervisor);
                let fin = Arc::clone(&finished);
                let root = run_root.path();
                let revoker = scope.spawn(move || {
                    let saw = wait_for_marker(root, marker, &fin, Duration::from_secs(8));
                    if !saw {
                        return (false, 0);
                    }
                    std::thread::sleep(Duration::from_millis(20));
                    (true, sup.revoke(&g))
                });
                let res = supervisor.observe(&spec, model_bytes);
                finished.store(true, Ordering::SeqCst);
                let rev = revoker.join().expect("join revoker");
                (res, rev)
            });

            match obs_res {
                Err(refusal) if refusal.word == FENCE_NOT_PROVED => {
                    assert_not_proved_allowed();
                    return;
                }
                Err(refusal) => {
                    assert!(saw_marker, "{label}: worker never wrote marker {marker}");
                    assert_eq!(revoked_count, 1, "{label}: revoke must kill live child");
                    assert_eq!(
                        refusal.word, CHILD_REVOKED,
                        "{label}: expected CHILD_REVOKED, got {refusal:?}"
                    );
                }
                Ok(out) => panic!("{label}: observe unexpectedly succeeded with {out:?}"),
            }
            assert!(dir_entries(run_root.path()).is_empty());
        }

        // (c2) Concurrent revoke while `serve` is awaiting `ready\n` on stdout (silent or partial
        // line) -> MUST return Err(CHILD_REVOKED).
        for (label, model_bytes) in [
            ("serve-stall-ready", &b"stall-ready"[..]),
            ("serve-partial-ready", &b"partial-ready"[..]),
        ] {
            let run_root = tempfile::tempdir_in("/tmp").expect("run root");
            let g = grant(label);
            let spec = NativeLaunchSpec {
                build: build.hash,
                grant: g,
                budget: default_budget(),
                pages: 1,
                input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
                run_root: Some(run_root.path().to_path_buf()),
            };
            let finished = Arc::new(AtomicBool::new(false));
            let (srv_res, (saw_marker, revoked_count)) = std::thread::scope(|scope| {
                let sup = Arc::clone(&supervisor);
                let fin = Arc::clone(&finished);
                let root = run_root.path();
                let revoker = scope.spawn(move || {
                    let saw = wait_for_marker(root, "started", &fin, Duration::from_secs(8));
                    if !saw {
                        return (false, 0);
                    }
                    std::thread::sleep(Duration::from_millis(20));
                    (true, sup.revoke(&g))
                });
                let res = supervisor.serve(&spec, &pins, model_bytes);
                finished.store(true, Ordering::SeqCst);
                let rev = revoker.join().expect("join revoker");
                (res, rev)
            });

            assert!(saw_marker, "{label}: worker never wrote started marker");
            assert_eq!(revoked_count, 1, "{label}: revoke must kill live child");
            let refusal = srv_res.err().expect("serve must refuse on revoke");
            assert_eq!(
                refusal.word, CHILD_REVOKED,
                "{label}: expected CHILD_REVOKED, got {refusal:?}"
            );
            assert!(dir_entries(run_root.path()).is_empty());
        }

        // (c3) Concurrent revoke racing with `serve` right across `ready\n` and
        // `verify_socket_and_connect` -> any refusal MUST be CHILD_REVOKED (never
        // CHILD_NOT_STARTED or CHILD_OUT_OF_BUDGET), and any returned lease must immediately
        // report CHILD_REVOKED.
        for (idx, delay_ms) in [0u64, 1, 2].into_iter().enumerate() {
            let run_root = tempfile::tempdir_in("/tmp").expect("run root");
            let g = grant(&format!("serve-ready-connect-race-{idx}"));
            let spec = NativeLaunchSpec {
                build: build.hash,
                grant: g,
                budget: default_budget(),
                pages: 1,
                input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
                run_root: Some(run_root.path().to_path_buf()),
            };
            let finished = Arc::new(AtomicBool::new(false));
            let (srv_res, (saw_marker, revoked_count)) = std::thread::scope(|scope| {
                let sup = Arc::clone(&supervisor);
                let fin = Arc::clone(&finished);
                let root = run_root.path();
                let revoker = scope.spawn(move || {
                    let saw = wait_for_marker(root, "pre-ready", &fin, Duration::from_secs(8));
                    if saw && delay_ms > 0 {
                        std::thread::sleep(Duration::from_millis(delay_ms));
                    }
                    (saw, sup.revoke(&g))
                });
                let res = supervisor.serve(&spec, &pins, b"ready-then-sleep");
                finished.store(true, Ordering::SeqCst);
                let rev = revoker.join().expect("join revoker");
                (res, rev)
            });

            match srv_res {
                Ok(mut lease) => {
                    assert_eq!(revoked_count, 1);
                    assert_eq!(
                        lease.recv_frame(Duration::from_secs(2)).unwrap_err().word,
                        CHILD_REVOKED
                    );
                    drop(lease);
                }
                Err(refusal) => {
                    assert!(
                        saw_marker || revoked_count == 0,
                        "unexpected failure without marker"
                    );
                    assert_eq!(
                        refusal.word, CHILD_REVOKED,
                        "serve ready/connect race (iter {idx}) must return CHILD_REVOKED, got {refusal:?}"
                    );
                }
            }
            assert!(dir_entries(run_root.path()).is_empty());
        }
    }

    #[test]
    fn released_neon_worker_end_to_end() {
        let (stage1_path, release_path, gguf_path) = match (
            std::env::var_os("NEON_STAGE1"),
            std::env::var_os("NEON_RELEASE"),
            std::env::var_os("KEEPSAKE_GGUF"),
        ) {
            (None, None, None) => return,
            (Some(stage1), Some(release), Some(gguf)) => {
                assert!(
                    !stage1.is_empty() && !release.is_empty() && !gguf.is_empty(),
                    "NEON_STAGE1, NEON_RELEASE, and KEEPSAKE_GGUF must all be non-empty when set"
                );
                (
                    PathBuf::from(stage1),
                    PathBuf::from(release),
                    PathBuf::from(gguf),
                )
            }
            (stage1, release, gguf) => panic!(
                "NEON_STAGE1, NEON_RELEASE, and KEEPSAKE_GGUF must all be set together (got NEON_STAGE1={}, NEON_RELEASE={}, KEEPSAKE_GGUF={})",
                stage1.is_some(),
                release.is_some(),
                gguf.is_some(),
            ),
        };

        let release_bytes = fs::read(&release_path).unwrap_or_else(|err| {
            panic!(
                "read NEON_RELEASE JSON at {} (exists={}, parent_exists={}, stage1={} exists={}, gguf={} exists={}, cwd={:?}): {err}",
                release_path.display(),
                release_path.exists(),
                release_path.parent().is_some_and(Path::exists),
                stage1_path.display(),
                stage1_path.exists(),
                gguf_path.display(),
                gguf_path.exists(),
                std::env::current_dir(),
            )
        });
        let release: Value =
            serde_json::from_slice(&release_bytes).expect("parse NEON_RELEASE JSON");
        let model_bytes = fs::read(&gguf_path)
            .unwrap_or_else(|err| panic!("read KEEPSAKE_GGUF at {}: {err}", gguf_path.display()));
        let expected_model_pin = format!("blake3:{}", blake3_hex(&model_bytes));
        assert_eq!(expected_model_pin.len(), 7 + 64);

        let build = pinned_program(&stage1_path);
        assert!(build.args.is_empty());
        let supervisor = NativeSupervisor::new(vec![build.clone()]);
        let run_root = tempfile::tempdir_in("/tmp").expect("run root");

        let mut budget = default_budget();
        budget.step = Duration::from_secs(60);
        budget.memory_bytes = 4 << 30;
        let spec = NativeLaunchSpec {
            build: build.hash,
            grant: grant("released-neon-worker"),
            budget: budget.clone(),
            pages: 2,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: Some(run_root.path().to_path_buf()),
        };

        // (a) observe behind the confined Linux lease.
        let obs_raw = match supervisor.observe(&spec, &model_bytes) {
            Ok(bytes) => bytes,
            Err(refusal) if refusal.word == FENCE_NOT_PROVED => {
                assert_not_proved_allowed();
                return;
            }
            Err(refusal) => panic!("released worker observe failed: {refusal:?}"),
        };
        assert!(
            !obs_raw.contains(&b'\n'),
            "observe output must be a single JSON line"
        );
        assert!(
            dir_entries(run_root.path()).is_empty(),
            "observe must remove private run dir on completion"
        );
        let obs: Value = serde_json::from_slice(&obs_raw).expect("parse observe JSON");
        assert_observe_wire_shape(&obs, &expected_model_pin);
        for key in [
            "runtime",
            "features",
            "backend",
            "library_version",
            "kernel_sha256",
        ] {
            let expected = release[key]
                .as_str()
                .unwrap_or_else(|| panic!("NEON_RELEASE missing string key {key}"));
            assert_eq!(
                obs[key].as_str(),
                Some(expected),
                "observe key {key} must equal NEON_RELEASE"
            );
        }

        // (b) serve with those 8 pins and verify hello.
        let pins: NativePins =
            serde_json::from_slice(&obs_raw).expect("observe pins deserialize to NativePins");
        assert_eq!(pins, pins_from_observe(&obs));
        let mut lease = supervisor
            .serve(&spec, &pins, &model_bytes)
            .expect("released worker serve must reach ready");
        let run_dir = lease.run_dir().to_path_buf();
        assert!(run_dir.exists(), "active lease run dir must exist");

        send_json(
            &mut lease,
            &json!({"v": 1, "op": "hello", "request_id": 1, "body": {}}),
        );
        let hello = recv_json_timeout(&mut lease, Duration::from_secs(60));
        let epoch = assert_hello_wire_shape(&hello, 1, &obs);

        // (c) Qualification probe: empty text_json region, temperature 0, max_tokens 1.
        let probe_region = br#"{"text":""}"#;
        assert_eq!(probe_region.len(), 11);
        send_json_with_region(
            &mut lease,
            &json!({
                "v": 1,
                "op": "generate",
                "request_id": 2,
                "epoch": epoch,
                "body": {
                    "input": {
                        "buffer_id": 1,
                        "fd_index": 0,
                        "offset": 0,
                        "length": probe_region.len(),
                        "encoding": "text_json"
                    },
                    "params": {"temperature": 0, "max_tokens": 1},
                    "stream": false
                }
            }),
            probe_region,
        );
        let mut final_frame = None;
        for _ in 0..32 {
            let ev = recv_json_timeout(&mut lease, Duration::from_secs(60));
            assert_eq!(ev["v"], 1);
            assert_eq!(ev["request_id"], 2);
            assert_eq!(ev["epoch"], epoch);
            assert!(
                ev["body"].as_object().is_some_and(|b| !b.contains_key("v")),
                "v must not appear inside event body: {ev}"
            );
            let op = ev["op"].as_str().expect("event op");
            if op == "final" {
                final_frame = Some(ev);
                break;
            }
            assert!(
                !matches!(op, "refused" | "released" | "error"),
                "qualification probe failed before final: {ev}"
            );
        }
        let final_frame = final_frame.expect("qualification probe must end in op == final");
        assert_final_wire_shape(
            &final_frame,
            2,
            &epoch,
            &expected_model_pin,
            &hello["body"]["worker"],
        );
        assert_eq!(
            final_frame["body"]["usage"]["inference_calls"][0]["output_tokens"],
            1
        );

        // (d) Clean teardown: drain -> drained, shutdown -> shutdown, reap -> exit 0, run dir gone.
        send_json(
            &mut lease,
            &json!({"v": 1, "op": "drain", "request_id": 3, "epoch": epoch, "body": {}}),
        );
        let drained = recv_json_timeout(&mut lease, Duration::from_secs(60));
        assert_eq!(drained["v"], 1);
        assert_eq!(drained["op"], "drained");
        assert_eq!(drained["body"], json!({"drained": true}));

        send_json(
            &mut lease,
            &json!({"v": 1, "op": "shutdown", "request_id": 4, "epoch": epoch, "body": {}}),
        );
        let shutdown = recv_json_timeout(&mut lease, Duration::from_secs(60));
        assert_eq!(shutdown["v"], 1);
        assert_eq!(shutdown["op"], "shutdown");
        assert_eq!(shutdown["body"], json!({}));

        let status = lease.reap().expect("reap released worker after shutdown");
        assert_eq!(
            status.code(),
            Some(0),
            "released worker must exit cleanly with code 0, got {status}"
        );
        assert!(!run_dir.exists(), "run folder must be removed after reap");
        assert!(
            dir_entries(run_root.path()).is_empty(),
            "no residual entries in run_root after reap"
        );

        // (e) Pin mismatch refusal: change one character in features, serve fails and cleans up.
        let mut mismatched_pins = pins.clone();
        let replacement = match mismatched_pins.features.pop() {
            Some('x') => 'y',
            Some(_) | None => 'x',
        };
        mismatched_pins.features.push(replacement);
        assert_ne!(mismatched_pins.features, pins.features);

        let mismatch_spec = NativeLaunchSpec {
            grant: grant("released-neon-worker-pin-mismatch"),
            ..spec
        };
        let err = supervisor
            .serve(&mismatch_spec, &mismatched_pins, &model_bytes)
            .err()
            .expect("pin mismatch must refuse serve before ready");
        assert_eq!(
            err.word, CHILD_NOT_STARTED,
            "pin mismatch must fail before ready with CHILD_NOT_STARTED, got {err:?}"
        );
        assert!(
            dir_entries(run_root.path()).is_empty(),
            "run folder must be removed after pin mismatch refusal"
        );
        println!("released_neon_worker_end_to_end: all 5 steps ok");
    }
}
