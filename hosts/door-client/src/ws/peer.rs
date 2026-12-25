//! Mutually authenticated peer-machine handshake over a sealed TLS 1.3 outside-door channel.
//!
//! Uses the seal row's construction (`ws::sealed`) both ways:
//! - Direction 1 (listener -> dialer): [`SealedGreeting::verify`] verifies the listening door's
//!   machine signing key against `expected_listener` over THIS TLS 1.3 [`ChannelBinding`], producing
//!   a [`ProvedDoor`].
//! - Direction 2 (dialer -> listener): [`PeerLinkProof::sign`] requires a [`ProvedDoor`] and signs a
//!   domain-separated message bound to THIS [`ChannelBinding`], the listener's fresh `salt`,
//!   `vault`, `dialer`, `listener`, and `at` under [`core_machine::PURPOSE_WS_DOOR_PROOF`]. The
//!   listener verifies it with [`PeerLinkProof::verify`] -> [`ProvedPeer`] and checks vault
//!   membership before switching protocols.
//!
//! Law home (types): [`PeerLinkProof::sign`] takes `&ProvedDoor` (cannot be built without verifying
//! the listening door first) and [`ProvedPeer`] has private fields (cannot be built without verifying
//! the dialling machine's signature over this channel's binding).

use super::sealed::{
    ChannelBinding, MAX_GREETING_BYTES, ProvedDoor, SealedGreeting, SealedStream,
    WS_DOOR_MACHINE_MISMATCH, WireRefusalLine, WsRefusal,
};
use crate::invite::REFUSAL_HEADER;
use core_machine::MachineId;
use core_rows::scope::Moment;
use core_secret::{PublicKey, PurposeSigner, Signature};
use core_vault::VaultId;
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Read, Write};
use tungstenite::client::{IntoClientRequest, client_with_config};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Error, HandshakeError, WebSocket};

/// HTTP upgrade header carrying the hex-encoded JSON [`PeerLinkProof`] of a dialling peer machine.
pub const PEER_PROOF_HEADER: &str = "X-Oneiron-Peer-Proof";

/// Closed refusal word when a caller presents [`PEER_PROOF_HEADER`] on a plain (unsealed) outside
/// door connection instead of a sealed TLS 1.3 channel.
pub const WS_PEER_SEAL_REQUIRED: &str = "host.ws_peer_seal_required";

/// Wire version of [`PeerLinkProof`].
pub const PEER_PROOF_VERSION: u8 = 1;

const PEER_DIALER_DOMAIN: &str = "oneiron.ws_peer.dialer.v1";

/// Canonical domain-separated message signed by the dialling machine under
/// [`core_machine::PURPOSE_WS_DOOR_PROOF`] to bind its identity and target machine to THIS TLS 1.3
/// channel and greeting.
///
/// The leading string tag makes the encoded bytes strictly disjoint from [`super::door_proof_message`]
/// (which begins with a single `u8` version byte), preventing reflection between listener and dialer.
pub fn peer_dialer_proof_message(
    version: u8,
    binding: &ChannelBinding,
    salt: &[u8; 32],
    vault: Option<VaultId>,
    dialer: MachineId,
    listener: MachineId,
    at: Moment,
) -> Vec<u8> {
    postcard::to_allocvec(&(
        PEER_DIALER_DOMAIN,
        version,
        binding.as_bytes(),
        salt,
        vault,
        dialer.0,
        listener.0,
        at,
    ))
    .expect("peer dialer proof message encodes")
}

/// Channel-bound proof sent by a dialling machine in [`PEER_PROOF_HEADER`] inside a sealed TLS 1.3
/// outside-door connection.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PeerLinkProof {
    pub version: u8,
    pub machine: MachineId,
    pub key: PublicKey,
    pub signature: Signature,
}

/// Proof that the dialling peer holds the signing key its [`MachineId`] is made from and signed
/// THIS TLS 1.3 channel binding for this listener.
///
/// Private fields guarantee it can only be constructed by [`PeerLinkProof::verify`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvedPeer {
    machine: MachineId,
    key: PublicKey,
}

impl ProvedPeer {
    pub fn machine(&self) -> MachineId {
        self.machine
    }

    pub fn key(&self) -> PublicKey {
        self.key
    }
}

impl PeerLinkProof {
    /// Signs this machine's channel-bound peer-link proof after [`SealedGreeting::verify`] has
    /// produced `proved` for the listening door on `binding`.
    pub fn sign(
        signer: &PurposeSigner,
        binding: &ChannelBinding,
        salt: &[u8; 32],
        proved: &ProvedDoor,
    ) -> Self {
        let challenge = proved.challenge();
        assert_eq!(
            binding.challenge_nonce(salt),
            challenge.nonce,
            "peer proof salt must match the verified sealed greeting"
        );
        let key = signer.public();
        let machine = MachineId::of_key(&key);
        let listener = MachineId(challenge.machine);
        let msg = peer_dialer_proof_message(
            PEER_PROOF_VERSION,
            binding,
            salt,
            challenge.vault,
            machine,
            listener,
            challenge.at,
        );
        let signature = signer.sign(&msg);
        Self {
            version: PEER_PROOF_VERSION,
            machine,
            key,
            signature,
        }
    }

    /// Verifies that the dialling peer holds the key `self.machine` is made from and signed THIS
    /// TLS 1.3 channel binding, greeting salt, vault, listener, and moment.
    pub fn verify(
        &self,
        binding: &ChannelBinding,
        salt: &[u8; 32],
        vault: Option<VaultId>,
        expected_listener: MachineId,
        at: Moment,
    ) -> Result<ProvedPeer, WsRefusal> {
        if self.version != PEER_PROOF_VERSION {
            return Err(WsRefusal::new(
                "people.bad_proof",
                "unsupported peer-link proof version",
            ));
        }
        if MachineId::of_key(&self.key) != self.machine {
            return Err(WsRefusal::new(
                "people.bad_proof",
                "peer-link key does not match its machine id",
            ));
        }
        let msg = peer_dialer_proof_message(
            self.version,
            binding,
            salt,
            vault,
            self.machine,
            expected_listener,
            at,
        );
        if !core_secret::verify(
            &self.key,
            core_machine::PURPOSE_WS_DOOR_PROOF,
            &msg,
            &self.signature,
        ) {
            return Err(WsRefusal::new(
                "people.bad_proof",
                "peer-link machine signature does not verify for this channel",
            ));
        }
        Ok(ProvedPeer {
            machine: self.machine,
            key: self.key,
        })
    }
}

/// Completes a mutually authenticated, sealed peer-link WebSocket upgrade over an already-handshaked
/// [`SealedStream`]:
/// 1. Reads the listening door's [`SealedGreeting`] and verifies it against `expected_listener`
///    over `binding` BEFORE sending the dialer's proof;
/// 2. Signs [`PeerLinkProof`] bound to `binding` and upgrades to WebSocket carrying
///    [`PEER_PROOF_HEADER`];
/// 3. Surfaces any closed refusal word returned on [`REFUSAL_HEADER`] as a [`WsRefusal`].
/// Reads the listening outside door's [`SealedGreeting`] from `tls`, verifies it against
/// `expected_listener` over `binding`, and returns the verified [`ProvedDoor`] and greeting salt.
pub fn read_and_verify_peer_greeting<S: Read + Write>(
    tls: &mut SealedStream<S>,
    binding: &ChannelBinding,
    expected_listener: MachineId,
) -> io::Result<(ProvedDoor, [u8; 32])> {
    let mut line = Vec::new();
    tls.take(MAX_GREETING_BYTES as u64)
        .read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\n") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "incomplete sealed door greeting",
        ));
    }
    if let Some(refusal) = WireRefusalLine::try_parse(&line) {
        return Err(refusal.into_io_error());
    }
    let greeting: SealedGreeting = serde_json::from_slice(&line).map_err(|_| {
        WsRefusal::new(
            WS_DOOR_MACHINE_MISMATCH,
            "the outside door sent no valid machine proof",
        )
        .into_io_error()
    })?;
    let proved = greeting
        .verify(expected_listener.0, binding)
        .map_err(WsRefusal::into_io_error)?;
    Ok((proved, greeting.salt))
}

pub fn connect_peer_stream<S: Read + Write>(
    mut tls: SealedStream<S>,
    binding: ChannelBinding,
    uri: &str,
    expected_listener: MachineId,
    dialer_signer: &PurposeSigner,
) -> io::Result<(WebSocket<SealedStream<S>>, ProvedDoor)> {
    let (proved, salt) = read_and_verify_peer_greeting(&mut tls, &binding, expected_listener)?;
    let proof = PeerLinkProof::sign(dialer_signer, &binding, &salt, &proved);
    let proof_json =
        serde_json::to_vec(&proof).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let proof_hex = core_base::hex::encode(&proof_json);

    let mut request = uri
        .into_client_request()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    request.headers_mut().insert(
        PEER_PROOF_HEADER,
        proof_hex
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid peer proof header"))?,
    );

    let config = WebSocketConfig::default()
        .max_frame_size(None)
        .max_message_size(None);
    let (socket, response) = match client_with_config(request, tls, Some(config)) {
        Ok(pair) => pair,
        Err(HandshakeError::Failure(Error::Http(resp))) => {
            if let Some(word) = resp
                .headers()
                .get(REFUSAL_HEADER)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|w| !w.is_empty())
            {
                return Err(
                    WsRefusal::new(word, "the outside door refused the peer link").into_io_error(),
                );
            }
            return Err(WsRefusal::new(
                "people.bad_proof",
                format!(
                    "the outside door refused the peer link (HTTP {})",
                    resp.status().as_u16()
                ),
            )
            .into_io_error());
        }
        Err(HandshakeError::Failure(Error::Io(err))) => return Err(err),
        Err(err) => return Err(io::Error::new(io::ErrorKind::InvalidData, err.to_string())),
    };
    if response.headers().contains_key("Sec-WebSocket-Extensions") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unrequested WebSocket extension",
        ));
    }
    Ok((socket, proved))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ws::sealed::{
        SEALED_GREETING_VERSION, client_tls_config, door_proof_message, tls13_ring_provider,
    };
    use core_base::fingerprint::{Id, Purpose};
    use core_secret::Keystore;
    use proptest::prelude::*;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
    use rustls::server::{AlwaysResolvesServerRawPublicKeys, NoServerSessionStorage};
    use rustls::sign::CertifiedKey;
    use rustls::{ClientConnection, ServerConfig, ServerConnection};
    use std::sync::{Arc, OnceLock};

    fn real_channel_binding(seed_byte: u8) -> ChannelBinding {
        let mut pkcs8 = Vec::with_capacity(48);
        // ASN.1 PKCS#8 v1 wrapper for Ed25519 (OID 1.3.101.112) around a 32-byte seed.
        pkcs8.extend_from_slice(&[
            0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22,
            0x04, 0x20,
        ]);
        pkcs8.extend_from_slice(&[seed_byte; 32]);
        let provider = tls13_ring_provider();
        let signing_key = provider
            .key_provider
            .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8)))
            .expect("load test ed25519 key");
        let spki = signing_key.public_key().expect("ed25519 spki");
        let certified = CertifiedKey::new(
            vec![CertificateDer::from(spki.as_ref().to_vec())],
            signing_key,
        );
        let mut server_cfg = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .expect("TLS 1.3")
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(Arc::new(
                certified,
            ))));
        server_cfg.session_storage = Arc::new(NoServerSessionStorage {});
        server_cfg.max_early_data_size = 0;
        server_cfg.send_tls13_tickets = 0;

        let mut client = ClientConnection::new(
            client_tls_config(),
            ServerName::try_from("oneiron.door").unwrap(),
        )
        .unwrap();
        let mut server = ServerConnection::new(Arc::new(server_cfg)).unwrap();
        let mut buf = Vec::new();
        while client.is_handshaking() || server.is_handshaking() {
            buf.clear();
            while client.wants_write() {
                client.write_tls(&mut buf).unwrap();
            }
            if !buf.is_empty() {
                server.read_tls(&mut buf.as_slice()).unwrap();
                server.process_new_packets().unwrap();
            }
            buf.clear();
            while server.wants_write() {
                server.write_tls(&mut buf).unwrap();
            }
            if !buf.is_empty() {
                client.read_tls(&mut buf.as_slice()).unwrap();
                client.process_new_packets().unwrap();
            }
        }
        let cb_client = ChannelBinding::from_client(&client).unwrap();
        let cb_server = ChannelBinding::from_server(&server).unwrap();
        assert_eq!(cb_client, cb_server);
        cb_client
    }

    fn two_bindings() -> &'static (ChannelBinding, ChannelBinding) {
        static PAIR: OnceLock<(ChannelBinding, ChannelBinding)> = OnceLock::new();
        PAIR.get_or_init(|| {
            let b1 = real_channel_binding(0x11);
            let b2 = real_channel_binding(0x22);
            assert_ne!(b1, b2);
            (b1, b2)
        })
    }

    proptest! {
        #[test]
        fn peer_dialer_proof_is_bound_to_channel_both_machines_and_disjoint_from_door_proof(
            salt in any::<[u8; 32]>(),
            other_salt in any::<[u8; 32]>(),
            at_ms in any::<u64>(),
            has_vault in any::<bool>(),
            vault_seed in any::<[u8; 8]>(),
        ) {
            prop_assume!(salt != other_salt);
            let (binding1, binding2) = two_bindings();
            let vault = has_vault.then(|| {
                VaultId(Id::of(Purpose::new("test.peer.vault"), &[&vault_seed]))
            });
            let at = Moment(at_ms);

            let mut ks = Keystore::in_memory();
            let h_listener = ks.generate();
            let h_dialer = ks.generate();
            let h_other = ks.generate();
            let k_listener = ks.public(&h_listener).unwrap();
            let k_dialer = ks.public(&h_dialer).unwrap();
            let k_other = ks.public(&h_other).unwrap();
            let m_listener = MachineId::of_key(&k_listener);
            let m_dialer = MachineId::of_key(&k_dialer);
            let m_other = MachineId::of_key(&k_other);

            // 1. Listener produces a SealedGreeting on binding1.
            let door_msg = door_proof_message(
                SEALED_GREETING_VERSION,
                binding1,
                &salt,
                vault,
                m_listener.0,
                at,
            );
            let door_sig = ks
                .sign(&h_listener, core_machine::PURPOSE_WS_DOOR_PROOF, &door_msg)
                .unwrap();
            let greeting = SealedGreeting {
                version: SEALED_GREETING_VERSION,
                vault,
                machine: m_listener.0,
                at,
                salt,
                door_key: k_listener,
                door_signature: door_sig.clone(),
            };
            let proved_door = greeting
                .verify(m_listener.0, binding1)
                .expect("listener greeting verifies");

            // 2. Dialer signs PeerLinkProof using ProvedDoor and binding1.
            let dialer_signer = ks
                .signer_for(&h_dialer, core_machine::PURPOSE_WS_DOOR_PROOF)
                .unwrap();
            let good = PeerLinkProof::sign(&dialer_signer, binding1, &salt, &proved_door);

            // Verifies on binding1 with matching parameters.
            let proved = good
                .verify(binding1, &salt, vault, m_listener, at)
                .expect("good peer proof verifies");
            prop_assert_eq!(proved.machine(), m_dialer);
            prop_assert_eq!(proved.key(), k_dialer);

            // Domain separation: listener's door proof message never equals dialer's proof message,
            // and listener's door signature cannot be reflected as a PeerLinkProof.
            let dialer_msg = peer_dialer_proof_message(
                PEER_PROOF_VERSION,
                binding1,
                &salt,
                vault,
                m_listener,
                m_listener,
                at,
            );
            prop_assert_ne!(door_msg, dialer_msg);
            let reflected = PeerLinkProof {
                version: PEER_PROOF_VERSION,
                machine: m_listener,
                key: k_listener,
                signature: door_sig,
            };
            prop_assert!(reflected.verify(binding1, &salt, vault, m_listener, at).is_err());

            // Replayed onto binding2: refused.
            prop_assert!(good.verify(binding2, &salt, vault, m_listener, at).is_err());

            // Mutated salt: refused.
            prop_assert!(good.verify(binding1, &other_salt, vault, m_listener, at).is_err());

            // Different expected listener: refused.
            prop_assert!(good.verify(binding1, &salt, vault, m_other, at).is_err());

            // Spoofed key claiming m_dialer: refused.
            let spoof = PeerLinkProof {
                key: k_other,
                ..good.clone()
            };
            prop_assert!(spoof.verify(binding1, &salt, vault, m_listener, at).is_err());
        }
    }
}
