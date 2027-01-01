//! Common framing for one-line invitations and machine links. Each line keeps
//! its own wire payload, purpose and refusal words.

use crate::machine::MachineDoorTarget as Target;
use crate::ws::WsRefusal;
use core_base::fingerprint::{Id, Purpose};
use serde_json::Value;
use std::io;
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;
use zeroize::Zeroizing;

pub(crate) const IO_TIMEOUT: Duration = Duration::from_secs(30);
const TAG_LEN: usize = 4;

pub(crate) struct LineFormat {
    pub prefix: &'static str,
    pub purpose: Purpose,
}

impl LineFormat {
    fn tag(&self, body: &[u8]) -> [u8; TAG_LEN] {
        let stored = Id::of_secret(self.purpose, &[body]).to_stored();
        let mut tag = [0; TAG_LEN];
        tag.copy_from_slice(&stored[1..1 + TAG_LEN]);
        tag
    }

    pub fn encode(&self, bytes: Vec<u8>) -> String {
        let mut bytes = Zeroizing::new(bytes);
        let tag = self.tag(&bytes);
        bytes.extend_from_slice(&tag);
        let mut text = String::with_capacity(self.prefix.len() + bytes.len() * 2);
        text.push_str(self.prefix);
        core_base::hex::encode_into(&bytes, &mut text);
        text
    }

    pub fn decode(&self, text: &str) -> Option<Zeroizing<Vec<u8>>> {
        let hex = text.trim().strip_prefix(self.prefix)?;
        if !is_token(hex) || !core_base::hex::is_lower_hex(hex, None) {
            return None;
        }
        let mut raw = Zeroizing::new(core_base::hex::decode_vec(hex)?);
        if raw.len() <= TAG_LEN {
            return None;
        }
        let length = raw.len() - TAG_LEN;
        if raw[length..] != self.tag(&raw[..length]) {
            return None;
        }
        raw.truncate(length);
        Some(raw)
    }
}

pub(crate) fn is_token(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(|c| c.is_whitespace() || c.is_control())
}

pub(crate) fn key_word(why: &str) -> &str {
    why.split_once(':')
        .map(|(head, _)| head.trim())
        .filter(|head| head.starts_with("host."))
        .unwrap_or("host.key_folder")
}

pub(crate) fn target(address: &str) -> Result<Target, &'static str> {
    if !is_token(address) {
        return Err("the outside door address contains whitespace or control characters");
    }
    for (scheme, sealed) in [("wss://", true), ("ws://", false)] {
        if let Some(rest) = address.strip_prefix(scheme) {
            let (authority, uri) = match rest.split_once('/') {
                Some((host, _)) => (host, address.to_owned()),
                None => (rest, format!("{address}/door")),
            };
            if authority.is_empty() {
                return Err("the outside door address names no host");
            }
            return Ok(Target::Tcp {
                connect: authority.into(),
                uri,
                sealed,
            });
        }
    }
    if let Some(path) = address.strip_prefix("unix:") {
        if path.is_empty() {
            return Err("empty Unix socket address for outside door");
        }
        return Ok(Target::Unix {
            path: path.into(),
            uri: "ws://localhost/door".into(),
        });
    }
    if address.contains("://") {
        return Err("unsupported scheme in outside door address");
    }
    Ok(Target::Tcp {
        connect: address.into(),
        uri: format!("wss://{address}/door"),
        sealed: true,
    })
}

pub(crate) fn tcp(address: &str) -> io::Result<TcpStream> {
    let stream = TcpStream::connect(address)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    Ok(stream)
}

pub(crate) fn unix(path: &Path) -> io::Result<UnixStream> {
    let stream = UnixStream::connect(path)?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    Ok(stream)
}

// A lost reply leaves redemption uncertain. Only an explicit refusal is final.
pub(crate) enum Failure {
    Transport(String),
    Refused(WsRefusal),
}

impl Failure {
    pub fn refused(word: &str, why: &str) -> Self {
        Self::Refused(WsRefusal::new(word, why))
    }
}

pub(crate) fn rpc_result(bytes: &[u8]) -> Result<Value, Failure> {
    let mut reply: Value = serde_json::from_slice(bytes)
        .map_err(|_| Failure::Transport("outside door reply is not JSON".into()))?;
    if let Some(err) = reply.get("error") {
        let word = err
            .pointer("/data/word")
            .and_then(Value::as_str)
            .unwrap_or("host.door");
        let why = err
            .pointer("/data/why")
            .and_then(Value::as_str)
            .or_else(|| err.get("message").and_then(Value::as_str))
            .unwrap_or("refused by outside door");
        return Err(Failure::refused(word, why));
    }
    reply
        .get_mut("result")
        .map(Value::take)
        .ok_or_else(|| Failure::Transport("outside door reply has neither result nor error".into()))
}
