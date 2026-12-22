//! What a host wires to reach a model: a path through a stand-in pack, and the session it attests.

use super::{Lab, Pack, declared, id, pack_of};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_gate::host::model_channel::{ChannelKind, Link, ModelPath, ModelPort, Session, Transport};
use core_pack_api::PortCall;
use std::sync::Arc;

/// A runtime on this machine that answers what it is handed.
pub struct EchoRuntime;

impl ModelPort for EchoRuntime {
    fn accept(&self, _: Id, bytes: &[u8]) -> Option<Vec<u8>> {
        Some(bytes.to_vec())
    }
}

/// The path of `call`, filled by a stand-in pack and carried by `transport`, with nothing outside.
pub fn model_path(call: PortCall, transport: Transport) -> ModelPath {
    let filler = Name::new("standin");
    let Pack(d, body) = pack_of(declared(filler.clone(), &[]), |_| Ok(Default::default()));
    ModelPath {
        call: call.filled_by(filler),
        entry: Name::new("standin.fill"),
        pin: d.pin(),
        body,
        transport,
        outside: Vec::new(),
    }
}

impl Lab {
    pub fn vault_id(&self) -> Id {
        self.gate.folded.vault.vault().unwrap().0
    }

    /// The session of this path as the host attests it while it lives.
    pub fn session(&self, path: &ModelPath, kind: ChannelKind) -> Session {
        Session {
            vault: self.vault_id(),
            generation: id("a session"),
            kind,
            transport: path.transport.clone(),
        }
    }

    /// The host's link of this path, expected and attested as `kind`.
    pub fn model_link(&self, path: ModelPath, kind: ChannelKind) -> Link {
        let session = self.session(&path, kind);
        Link {
            path,
            expected: kind,
            attest: Some(Arc::new(move || Some(session.clone()))),
        }
    }
}
