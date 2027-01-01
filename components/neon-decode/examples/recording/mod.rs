// SPDX-License-Identifier: Apache-2.0
//! Raw frames are part of the evidence. Record the bytes from the socket
//! before interpreting the response or attaching descriptor metadata.
use neon_decode::{
    frame::{self, Frame},
    sha256, transport,
};
use serde_json::{json, Value};
use std::{
    env,
    fmt::Write as FmtWrite,
    fs::{self, File},
    io::{BufRead, BufReader},
    os::unix::{fs::DirBuilderExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

pub struct Recording {
    pub bin: PathBuf,
    pub out_root: PathBuf,
    pub wire_dir: PathBuf,
    pub run_dir: PathBuf,
    pub socket: PathBuf,
    child: Option<Child>,
}

impl Recording {
    pub fn start(answer: u8, config_name: &str, config: &Value) -> Self {
        let args: Vec<String> = env::args().skip(1).collect();
        let bin =
            args.first().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("target/release/neon-decode"));
        let out_root = args.get(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        assert!(bin.exists(), "neon-decode binary not found at {}", bin.display());

        let wire_dir = out_root.join("recorded_wire");
        fs::create_dir_all(&wire_dir).unwrap();

        let run_dir = env::temp_dir().join(format!("nd-record-a{answer}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&run_dir);
        fs::DirBuilder::new().mode(0o700).create(&run_dir).unwrap();
        let socket = run_dir.join("worker.sock");

        let cfg_path = run_dir.join(config_name);
        fs::write(&cfg_path, serde_json::to_vec_pretty(config).unwrap()).unwrap();
        let child = Command::new(&bin)
            .arg("serve")
            .arg(cfg_path)
            .arg(&socket)
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let mut recording = Self { bin, out_root, wire_dir, run_dir, socket, child: Some(child) };
        let stdout = recording.child.as_mut().unwrap().stdout.take().unwrap();
        let mut ready = String::new();
        BufReader::new(stdout).read_line(&mut ready).unwrap();
        assert_eq!(ready.trim(), "ready");
        recording
    }

    pub fn shutdown(&mut self, epoch: &str, id: u64) {
        let (_, frame, fd) =
            exchange_single(&self.socket, &Frame::new("shutdown", id, json!({})).at(epoch), None, None);
        assert_eq!(frame.op, "shutdown");
        assert!(fd.is_none());
        assert!(self.child.take().unwrap().wait().unwrap().success());
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.run_dir);
    }
}

/// The executable named by its file name only: its full path would name the folder (and the
/// home directory) it was built in. The size and SHA-256 identify it.
pub fn executable_name(path: &Path) -> String {
    path.file_name().expect("the executable path names a file").to_string_lossy().into_owned()
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

pub fn wire_record_frame(raw: &[u8], frame: &Frame, fd_meta: Option<Value>) -> Value {
    let payload_len = u64::from_be_bytes(raw[..8].try_into().unwrap());
    assert_eq!(payload_len as usize, raw.len() - 8);
    let mut rec = json!({
        "frame_bytes": raw.len(),
        "header_be_u64_hex": hex_encode(&raw[..8]),
        "payload_bytes": payload_len,
        "wire_sha256": sha256(raw),
        "raw_hex": hex_encode(raw),
        "json_utf8": std::str::from_utf8(&raw[8..]).unwrap(),
        "parsed": frame,
    });
    if let Some(meta) = fd_meta {
        rec["scm_rights_fd"] = meta;
    }
    rec
}

pub fn exchange_single(
    socket: &Path,
    req: &Frame,
    req_fd: Option<&File>,
    req_fd_meta: Option<Value>,
) -> (Value, Frame, Option<File>) {
    let raw_req = frame::encode(req).unwrap();
    let stream = UnixStream::connect(socket).unwrap();
    transport::send(&stream, req, req_fd).unwrap();
    let (raw_resp, resp_frame, resp_fd) = transport::recv_raw(&stream).unwrap().unwrap();
    let rec = json!({
        "request": wire_record_frame(&raw_req, req, req_fd_meta),
        "responses": [wire_record_frame(&raw_resp, &resp_frame, None)],
    });
    (rec, resp_frame, resp_fd)
}
