//! Mutually authenticated peer-machine handshake over a sealed TLS 1.3 outside-door channel.
//!
//! Uses the seal row's construction (`ws::sealed`) both ways:
//! - Direction 1 (listener -> dialer): [`super::SealedGreeting::verify`] verifies the listening door's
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

use super::sealed::{ChannelBinding, ProvedDoor, SealedStream, WsRefusal};
use core_machine::MachineId;
use core_rows::scope::Moment;
use core_secret::{PublicKey, PurposeSigner, Signature};
use core_vault::VaultId;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use tungstenite::client::{IntoClientRequest, client_with_config};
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
    /// Signs this machine's channel-bound peer-link proof after [`super::SealedGreeting::verify`] has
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

/// Reads the listening outside door's [`super::SealedGreeting`] from `tls`, verifies it against
/// `expected_listener` over `binding`, and returns the verified [`ProvedDoor`] and greeting salt.
pub fn read_and_verify_peer_greeting<S: Read + Write>(
    tls: &mut SealedStream<S>,
    binding: &ChannelBinding,
    expected_listener: MachineId,
) -> io::Result<(ProvedDoor, [u8; 32])> {
    super::proved_greeting(tls, binding, expected_listener.0)
        .map_err(|e| e.into_io("incomplete sealed door greeting"))
}

/// Verify the listening door before sending the dialer's channel-bound proof.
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

    let (socket, response) =
        match client_with_config(request, tls, Some(super::socket_config(None))) {
            Ok(pair) => pair,
            Err(HandshakeError::Failure(Error::Http(resp))) => {
                if let Some(word) = super::refusal_header(resp.headers()) {
                    return Err(
                        WsRefusal::new(word, "the outside door refused the peer link")
                            .into_io_error(),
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
