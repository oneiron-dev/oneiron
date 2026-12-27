//! Sealed TLS 1.3 outside-door transport, RFC 9266 channel binding, and door machine proof.
//!
//! Construction:
//! - TLS 1.3 (`rustls` with the `ring` provider, X25519 ephemeral ECDHE, TLS 1.3 AEAD suites,
//!   session resumption disabled, 0-RTT disabled) using RFC 7250 Raw Public Keys so no certificate
//!   authority, DNS name, or account is required.
//! - RFC 9266 `tls-exporter` (`EXPORTER-Channel-Binding`, 32 bytes) extracted from the completed
//!   TLS 1.3 session binds both the door's machine proof (Check 2) and the caller's Gate
//!   challenge nonce (Check 3) to THIS channel.
//! - Law home: [`ProvedDoor`] has private fields and can only be constructed by
//!   [`SealedGreeting::verify`], so no caller can obtain the channel-bound [`core_people::Challenge`]
//!   before the door's signing key has been checked against the expected `MachineId` over this
//!   channel's binding.

use super::TimeoutStream;
use core_base::fingerprint::{Id, Purpose};
use core_machine::MachineId;
use core_people::Challenge;
use core_rows::scope::Moment;
use core_secret::{PublicKey, Signature};
use core_vault::VaultId;
use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    CryptoProvider, WebPkiSupportedAlgorithms, verify_tls13_signature_with_raw_key,
};
use rustls::pki_types::{CertificateDer, ServerName, SubjectPublicKeyInfoDer, UnixTime};
use rustls::{
    CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, Error as TlsError,
    InvalidMessage, ServerConnection, SignatureScheme, StreamOwned,
};
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fmt;
use std::io::{self, BufRead, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use zeroize::Zeroize;

/// Closed refusal word when the outside door fails Check 2: its signing key does not match the
/// expected machine id, its signature over this channel's RFC 9266 binding does not verify, or
/// it presents no valid machine proof on a sealed channel.
pub const WS_DOOR_MACHINE_MISMATCH: &str = "host.ws_door_machine_mismatch";

/// Closed refusal word when a plain (unsealed) caller connects to an outside door at a place that
/// is not loopback while `machine.ws_plain_beyond_loopback` is false (the default).
pub const WS_PLAIN_BEYOND_LOOPBACK_REFUSED: &str = "host.ws_plain_beyond_loopback_disabled";

/// Closed refusal word when the outside door has no signing key for this machine and therefore
/// cannot prove its machine identity on a sealed connection (for example, a joining copy before
/// pairing, or a store whose keystore does not hold this machine's key).
pub const WS_DOOR_CANNOT_PROVE: &str = "host.ws_door_cannot_prove";

/// RFC 9266 `tls-exporter` label used to bind both the door proof and caller challenge to one
/// TLS 1.3 session.
pub const TLS_EXPORTER_LABEL: &[u8] = b"EXPORTER-Channel-Binding";

/// Wire version of [`SealedGreeting`].
pub const SEALED_GREETING_VERSION: u8 = 1;

/// Maximum byte length of a pre-HTTP sealed greeting or refusal line.
pub const MAX_GREETING_BYTES: usize = 8192;

/// First byte of a TLS Handshake record (RFC 8446 §5.1, `ContentType::Handshake = 22`).
pub const TLS_RECORD_HANDSHAKE: u8 = 0x16;

const SEALED_UPGRADE_DOMAIN: &[u8] = b"ws.upgrade.tls";
const CALL_ID_PURPOSE: Purpose = Purpose::new("gate.call");

/// Structured closed-word refusal returned by sealed or plain outside-door handshakes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsRefusal {
    word: String,
    why: String,
}

impl WsRefusal {
    pub fn new(word: impl Into<String>, why: impl Into<String>) -> Self {
        Self {
            word: word.into(),
            why: why.into(),
        }
    }

    pub fn word(&self) -> &str {
        &self.word
    }

    pub fn why(&self) -> &str {
        &self.why
    }

    pub fn into_io_error(self) -> io::Error {
        io::Error::new(io::ErrorKind::PermissionDenied, self)
    }
}

impl fmt::Display for WsRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.word, self.why)
    }
}

impl Error for WsRefusal {}

/// Extracts the canonical closed refusal word when `err` carries a [`WsRefusal`].
pub fn refusal_word(err: &io::Error) -> Option<&str> {
    err.get_ref()
        .and_then(|inner| inner.downcast_ref::<WsRefusal>())
        .map(WsRefusal::word)
}

/// Pre-HTTP JSON refusal line written by the outside door when refusing a connection before
/// issuing a challenge (such as a plain caller beyond loopback).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireRefusalLine {
    pub refused: WireRefusalBody,
}

/// Body of a [`WireRefusalLine`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireRefusalBody {
    pub word: String,
    pub why: String,
}

impl WireRefusalLine {
    pub fn new(word: impl Into<String>, why: impl Into<String>) -> Self {
        Self {
            refused: WireRefusalBody {
                word: word.into(),
                why: why.into(),
            },
        }
    }

    pub fn try_parse(bytes: &[u8]) -> Option<WsRefusal> {
        let parsed: Self = serde_json::from_slice(bytes).ok()?;
        let word = parsed.refused.word.trim();
        if word.is_empty() {
            return None;
        }
        Some(WsRefusal::new(word, parsed.refused.why))
    }
}

/// 32-byte RFC 9266 `tls-exporter` channel binding extracted from a completed TLS 1.3 session.
/// Zeroized on drop and hidden in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct ChannelBinding([u8; 32]);

impl Drop for ChannelBinding {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for ChannelBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChannelBinding([hidden])")
    }
}

impl ChannelBinding {
    /// Extracts the RFC 9266 `tls-exporter` binding from a completed client TLS 1.3 connection.
    pub fn from_client(conn: &ClientConnection) -> io::Result<Self> {
        let bytes = conn
            .export_keying_material([0u8; 32], TLS_EXPORTER_LABEL, None)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Self(bytes))
    }

    /// Extracts the RFC 9266 `tls-exporter` binding from a completed server TLS 1.3 connection.
    pub fn from_server(conn: &ServerConnection) -> io::Result<Self> {
        let bytes = conn
            .export_keying_material([0u8; 32], TLS_EXPORTER_LABEL, None)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Derives the Gate `CallId` raw [`Id`] for a sealed upgrade handshake on this channel.
    ///
    /// Matches `CallId::of(&[b"ws.upgrade.tls", salt, binding.as_bytes()]).0` so `Gate::bind_key`
    /// verifies the channel-bound challenge with zero change to the core.
    pub fn upgrade_call_id(&self, salt: &[u8; 32]) -> Id {
        Id::of(CALL_ID_PURPOSE, &[SEALED_UPGRADE_DOMAIN, salt, &self.0])
    }

    /// Derives the 32-byte `Challenge::nonce` that `Gate::challenge_for` computes for
    /// [`Self::upgrade_call_id`].
    pub fn challenge_nonce(&self, salt: &[u8; 32]) -> [u8; 32] {
        let stored = self.upgrade_call_id(salt).to_stored();
        let mut nonce = [0u8; 32];
        nonce.copy_from_slice(&stored[1..]);
        nonce
    }
}

/// Canonical message signed by the outside door's machine key under
/// [`core_machine::PURPOSE_WS_DOOR_PROOF`] to bind the machine's identity and challenge metadata
/// to THIS TLS 1.3 channel.
pub fn door_proof_message(
    version: u8,
    binding: &ChannelBinding,
    salt: &[u8; 32],
    vault: Option<VaultId>,
    machine: Id,
    at: Moment,
) -> Vec<u8> {
    postcard::to_allocvec(&(version, binding.as_bytes(), salt, vault, machine, at))
        .expect("door proof message encodes")
}

/// First line written by the outside door inside a sealed TLS 1.3 connection before the caller
/// sends any proof, invitation secret, HTTP upgrade, or call.
///
/// Deliberately omits `Challenge::nonce`: the caller MUST derive the nonce locally from `salt`
/// and its own TLS 1.3 [`ChannelBinding`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SealedGreeting {
    pub version: u8,
    pub vault: Option<VaultId>,
    pub machine: Id,
    pub at: Moment,
    pub salt: [u8; 32],
    pub door_key: PublicKey,
    pub door_signature: Signature,
}

/// Proof that the far end of a sealed TLS 1.3 channel verified its machine signing key over this
/// channel's [`ChannelBinding`] against the expected `MachineId`.
///
/// Private fields make it structurally impossible to obtain the channel-bound [`Challenge`]
/// without passing [`SealedGreeting::verify`].
pub struct ProvedDoor {
    challenge: Challenge,
    binding: ChannelBinding,
    door_key: PublicKey,
}

impl ProvedDoor {
    pub fn challenge(&self) -> &Challenge {
        &self.challenge
    }

    pub fn binding(&self) -> &ChannelBinding {
        &self.binding
    }

    pub fn door_key(&self) -> PublicKey {
        self.door_key
    }
}

impl SealedGreeting {
    /// Checks Check 2:
    /// 1. `version == SEALED_GREETING_VERSION`
    /// 2. `MachineId::of_key(&self.door_key).0 == expected_machine`
    /// 3. `self.machine == expected_machine`
    /// 4. `core_secret::verify(&self.door_key, PURPOSE_WS_DOOR_PROOF, msg(binding, ...), &self.door_signature)`
    ///
    /// On any failure returns [`WS_DOOR_MACHINE_MISMATCH`] before any caller proof or secret leaves.
    pub fn verify(
        &self,
        expected_machine: Id,
        binding: &ChannelBinding,
    ) -> Result<ProvedDoor, WsRefusal> {
        if self.version != SEALED_GREETING_VERSION {
            return Err(WsRefusal::new(
                WS_DOOR_MACHINE_MISMATCH,
                "unsupported sealed outside-door greeting version",
            ));
        }
        if MachineId::of_key(&self.door_key).0 != expected_machine
            || self.machine != expected_machine
        {
            return Err(WsRefusal::new(
                WS_DOOR_MACHINE_MISMATCH,
                "the outside door proved another machine than expected",
            ));
        }
        let message = door_proof_message(
            self.version,
            binding,
            &self.salt,
            self.vault,
            self.machine,
            self.at,
        );
        if !core_secret::verify(
            &self.door_key,
            core_machine::PURPOSE_WS_DOOR_PROOF,
            &message,
            &self.door_signature,
        ) {
            return Err(WsRefusal::new(
                WS_DOOR_MACHINE_MISMATCH,
                "the outside door's machine signature does not verify for this channel",
            ));
        }
        let challenge = Challenge {
            vault: self.vault,
            machine: self.machine,
            nonce: binding.challenge_nonce(&self.salt),
            at: self.at,
        };
        Ok(ProvedDoor {
            challenge,
            binding: binding.clone(),
            door_key: self.door_key,
        })
    }
}

/// Returns the `rustls` ring crypto provider restricted to TLS 1.3 AEAD suites and X25519 key
/// agreement.
pub fn tls13_ring_provider() -> Arc<CryptoProvider> {
    let mut provider = rustls::crypto::ring::default_provider();
    provider.cipher_suites = vec![
        rustls::crypto::ring::cipher_suite::TLS13_AES_256_GCM_SHA384,
        rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256,
        rustls::crypto::ring::cipher_suite::TLS13_CHACHA20_POLY1305_SHA256,
    ];
    provider.kx_groups = vec![rustls::crypto::ring::kx_group::X25519];
    Arc::new(provider)
}

#[derive(Debug)]
struct RawKeyTransportVerifier {
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for RawKeyTransportVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        if !intermediates.is_empty() || end_entity.is_empty() {
            return Err(TlsError::InvalidCertificate(CertificateError::BadEncoding));
        }
        // Server machine identity is authenticated immediately after TLS 1.3 handshake via
        // `SealedGreeting::verify` over the RFC 9266 `tls-exporter` channel binding before any
        // caller proof, invitation secret, or call is transmitted.
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Err(TlsError::General(
            "TLS 1.2 is disabled for the outside door".into(),
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature_with_raw_key(
            message,
            &SubjectPublicKeyInfoDer::from(cert.as_ref()),
            dss,
            &self.algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

/// Shared TLS 1.3 client configuration for sealed outside-door connections (TLS 1.3 only, X25519,
/// RFC 7250 Raw Public Keys, resumption disabled).
pub fn client_tls_config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    Arc::clone(CONFIG.get_or_init(|| {
        let provider = tls13_ring_provider();
        let algorithms = provider.signature_verification_algorithms;
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .expect("TLS 1.3 supported by ring provider")
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(RawKeyTransportVerifier { algorithms }))
            .with_no_client_auth();
        config.resumption = Resumption::disabled();
        Arc::new(config)
    }))
}

fn new_client_connection() -> io::Result<ClientConnection> {
    let server_name = ServerName::try_from("oneiron.door")
        .expect("static outside-door server name is valid DNS name");
    ClientConnection::new(client_tls_config(), server_name)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn complete_client_handshake<S: Read + Write>(
    conn: &mut ClientConnection,
    stream: &mut S,
) -> io::Result<ChannelBinding> {
    while conn.is_handshaking() {
        match conn.complete_io(stream) {
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    ChannelBinding::from_client(conn)
}

/// A synchronous TLS 1.3 stream wrapping an underlying transport `S`.
pub struct SealedStream<S: Read + Write>(StreamOwned<ClientConnection, S>);

impl<S: Read + Write> SealedStream<S> {
    /// Completes a TLS 1.3 handshake over `stream` and returns the sealed stream together with its
    /// RFC 9266 [`ChannelBinding`].
    pub fn connect(mut stream: S) -> io::Result<(Self, ChannelBinding)> {
        let mut conn = new_client_connection()?;
        let binding = complete_client_handshake(&mut conn, &mut stream)?;
        Ok((Self(StreamOwned::new(conn, stream)), binding))
    }

    pub fn get_ref(&self) -> &S {
        self.0.get_ref()
    }

    pub fn get_mut(&mut self) -> &mut S {
        self.0.get_mut()
    }

    pub fn connection(&self) -> &ClientConnection {
        &self.0.conn
    }

    /// Extracts the underlying TLS 1.3 client connection and transport stream.
    pub fn into_parts(self) -> (ClientConnection, S) {
        self.0.into_parts()
    }
}

fn is_invalid_content_type(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::InvalidData
        && err
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<TlsError>())
            .is_some_and(|tls| {
                matches!(
                    tls,
                    TlsError::InvalidMessage(InvalidMessage::InvalidContentType)
                )
            })
}

fn is_retry_peer_closed(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::UnexpectedEof
    )
}

impl SealedStream<TcpStream> {
    fn connect_tcp_once(
        addr: &str,
        timeout: Option<Duration>,
    ) -> Result<(Self, ChannelBinding), (io::Error, bool)> {
        let mut conn = new_client_connection().map_err(|e| (e, false))?;
        let mut stream = TcpStream::connect(addr).map_err(|e| (e, false))?;
        let _ = stream.set_nodelay(true);
        if timeout.is_some() {
            stream.set_read_timeout(timeout).map_err(|e| (e, false))?;
            stream.set_write_timeout(timeout).map_err(|e| (e, false))?;
        }
        let peer_is_loopback = stream.peer_addr().is_ok_and(|a| a.ip().is_loopback());
        let binding =
            complete_client_handshake(&mut conn, &mut stream).map_err(|e| (e, peer_is_loopback))?;
        Ok((Self(StreamOwned::new(conn, stream)), binding))
    }

    /// Prepares the TLS 1.3 `ClientHello` before connecting TCP to `addr`, disables Nagle, sets
    /// `timeout` when provided, and completes the TLS 1.3 handshake immediately.
    ///
    /// On a loopback peer, if the initial TLS 1.3 handshake fails with
    /// [`InvalidMessage::InvalidContentType`] — for example because a dual-mode loopback listener
    /// timed out its initial peek window under load and emitted a plain pre-HTTP challenge —
    /// performs at most one fresh TLS 1.3 RPK retry on a new TCP connection without ever
    /// downgrading to plain.
    pub fn connect_tcp(
        addr: &str,
        timeout: Option<Duration>,
    ) -> io::Result<(Self, ChannelBinding)> {
        match Self::connect_tcp_once(addr, timeout) {
            Ok(connected) => Ok(connected),
            Err((err, true)) if is_invalid_content_type(&err) => {
                match Self::connect_tcp_once(addr, timeout) {
                    Ok(connected) => Ok(connected),
                    Err((retry_err, _)) if is_retry_peer_closed(&retry_err) => Err(err),
                    Err((retry_err, _)) => Err(retry_err),
                }
            }
            Err((err, _)) => Err(err),
        }
    }
}

impl<S: Read + Write> Read for SealedStream<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl<S: Read + Write> Write for SealedStream<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl<S: Read + Write> BufRead for SealedStream<S> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.0.fill_buf()
    }

    fn consume(&mut self, amt: usize) {
        self.0.consume(amt);
    }
}

impl<S: TimeoutStream> TimeoutStream for SealedStream<S> {
    fn read_timeout(&self) -> io::Result<Option<Duration>> {
        self.0.get_ref().read_timeout()
    }

    fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        self.0.get_ref().set_read_timeout(dur)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_secret::Keystore;
    use proptest::prelude::*;
    use rustls::ServerConfig;
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use rustls::server::{AlwaysResolvesServerRawPublicKeys, NoServerSessionStorage};
    use rustls::sign::CertifiedKey;
    use std::net::{Shutdown, TcpListener};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread;

    const TEST_TIMEOUT: Duration = Duration::from_secs(5);

    fn test_tls13_rpk_server_config() -> Arc<ServerConfig> {
        let mut pkcs8 = Vec::with_capacity(48);
        // ASN.1 PKCS#8 v1 wrapper for Ed25519 (OID 1.3.101.112) around a 32-byte seed.
        pkcs8.extend_from_slice(&[
            0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22,
            0x04, 0x20,
        ]);
        pkcs8.extend_from_slice(&[0x5au8; 32]);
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
        Arc::new(server_cfg)
    }

    fn write_plain_and_drain(mut sock: TcpStream, payload: &[u8]) {
        let _ = sock.set_nodelay(true);
        let _ = sock.set_read_timeout(Some(TEST_TIMEOUT));
        let _ = sock.set_write_timeout(Some(TEST_TIMEOUT));
        sock.write_all(payload).expect("write plain payload");
        sock.flush().expect("flush plain payload");
        let _ = sock.shutdown(Shutdown::Write);
        let mut drain = [0u8; 512];
        while matches!(sock.read(&mut drain), Ok(n) if n > 0) {}
    }

    proptest! {
        #[test]
        fn door_proof_and_nonce_are_strictly_bound_to_machine_and_channel(
            b1 in any::<[u8; 32]>(),
            b2 in any::<[u8; 32]>(),
            salt in any::<[u8; 32]>(),
            other_salt in any::<[u8; 32]>(),
            at_ms in any::<u64>(),
        ) {
            prop_assume!(b1 != b2);
            prop_assume!(salt != other_salt);

            let mut ks = Keystore::in_memory();
            let h_expected = ks.generate();
            let h_other = ks.generate();
            let k_expected = ks.public(&h_expected).unwrap();
            let k_other = ks.public(&h_other).unwrap();
            let m_expected = MachineId::of_key(&k_expected).0;
            let m_other = MachineId::of_key(&k_other).0;
            let at = Moment(at_ms);

            let binding1 = ChannelBinding(b1);
            let binding2 = ChannelBinding(b2);
            prop_assert_ne!(binding1.challenge_nonce(&salt), binding2.challenge_nonce(&salt));
            prop_assert_ne!(binding1.challenge_nonce(&salt), binding2.challenge_nonce(&other_salt));

            let msg = door_proof_message(
                SEALED_GREETING_VERSION,
                &binding1,
                &salt,
                None,
                m_expected,
                at,
            );
            let sig = ks
                .sign(&h_expected, core_machine::PURPOSE_WS_DOOR_PROOF, &msg)
                .unwrap();
            let good = SealedGreeting {
                version: SEALED_GREETING_VERSION,
                vault: None,
                machine: m_expected,
                at,
                salt,
                door_key: k_expected,
                door_signature: sig,
            };

            // Good greeting verifies for expected machine and channel binding 1.
            let proved = good.verify(m_expected, &binding1).expect("good greeting verifies");
            prop_assert_eq!(proved.challenge().nonce, binding1.challenge_nonce(&salt));
            prop_assert_eq!(proved.binding(), &binding1);
            prop_assert_eq!(proved.door_key(), k_expected);

            // Replayed onto channel binding 2: refused by closed word.
            let err_binding = good.verify(m_expected, &binding2).err().unwrap();
            prop_assert_eq!(err_binding.word(), WS_DOOR_MACHINE_MISMATCH);

            // Checked against another expected machine: refused by closed word.
            let err_machine = good.verify(m_other, &binding1).err().unwrap();
            prop_assert_eq!(err_machine.word(), WS_DOOR_MACHINE_MISMATCH);

            // Mutated salt: refused by closed word.
            let mut bad_salt = good.clone();
            bad_salt.salt = other_salt;
            let err_salt = bad_salt.verify(m_expected, &binding1).err().unwrap();
            prop_assert_eq!(err_salt.word(), WS_DOOR_MACHINE_MISMATCH);

            // Signed by another machine key claiming `m_expected`: refused by closed word.
            let other_sig = ks
                .sign(&h_other, core_machine::PURPOSE_WS_DOOR_PROOF, &msg)
                .unwrap();
            let spoof = SealedGreeting {
                door_key: k_other,
                door_signature: other_sig,
                ..good
            };
            let err_spoof = spoof.verify(m_expected, &binding1).err().unwrap();
            prop_assert_eq!(err_spoof.word(), WS_DOOR_MACHINE_MISMATCH);
        }
    }

    #[test]
    fn connect_tcp_retries_once_on_loopback_after_plain_challenge_race() {
        let server_cfg = test_tls13_rpk_server_config();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let server = thread::spawn(move || {
            // Connection 1: reproduce server CLIENT_FIRST_WAIT timeout emitting a plain pre-HTTP
            // JSON challenge line before ClientHello arrives.
            let (sock1, _) = listener.accept().expect("accept conn 1");
            write_plain_and_drain(
                sock1,
                b"{\"challenge\":{\"vault\":null,\"machine\":\"00\",\"nonce\":\"00\",\"at\":0}}\n",
            );

            // Connection 2: complete a real TLS 1.3 RPK handshake.
            let (mut sock2, _) = listener.accept().expect("accept conn 2");
            let _ = sock2.set_nodelay(true);
            let _ = sock2.set_read_timeout(Some(TEST_TIMEOUT));
            let _ = sock2.set_write_timeout(Some(TEST_TIMEOUT));
            let mut conn = ServerConnection::new(server_cfg).expect("server conn");
            while conn.is_handshaking() {
                match conn.complete_io(&mut sock2) {
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => panic!("server TLS handshake failed: {e}"),
                }
            }
            ChannelBinding::from_server(&conn).expect("server channel binding")
        });

        let (tls, client_binding) =
            SealedStream::connect_tcp(&addr.to_string(), Some(TEST_TIMEOUT))
                .expect("loopback retry must succeed over TLS 1.3 RPK");
        assert_eq!(
            tls.connection().protocol_version(),
            Some(rustls::ProtocolVersion::TLSv1_3)
        );
        let server_binding = server.join().expect("server thread");
        assert_eq!(client_binding, server_binding);
    }

    #[test]
    fn connect_tcp_preserves_invalid_content_type_for_oneshot_plain_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let server = thread::spawn(move || {
            let (sock, _) = listener.accept().expect("accept single conn");
            // Drop the listener so the single retry hits ConnectionRefused.
            drop(listener);
            write_plain_and_drain(sock, b"{\"challenge\":{\"nonce\":\"plain\"}}\n");
        });

        let err = SealedStream::connect_tcp(&addr.to_string(), Some(TEST_TIMEOUT))
            .err()
            .expect("one-shot plain listener must fail TLS handshake");
        server.join().expect("server thread");

        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(
            is_invalid_content_type(&err),
            "expected InvalidContentType, not ConnectionRefused, got: {err:?}"
        );
    }

    #[test]
    fn connect_tcp_bounds_retry_against_persistent_plain_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let accepted = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let accepted_s = Arc::clone(&accepted);
        let stop_s = Arc::clone(&stop);

        let server = thread::spawn(move || {
            while !stop_s.load(Ordering::SeqCst) {
                let (sock, _) = match listener.accept() {
                    Ok(pair) => pair,
                    Err(_) => break,
                };
                if stop_s.load(Ordering::SeqCst) {
                    break;
                }
                accepted_s.fetch_add(1, Ordering::SeqCst);
                write_plain_and_drain(sock, b"HTTP/1.1 400 Bad Request\r\n\r\n");
            }
        });

        let err = SealedStream::connect_tcp(&addr.to_string(), Some(TEST_TIMEOUT))
            .err()
            .expect("persistent plain listener must fail TLS handshake");
        let attempts = accepted.load(Ordering::SeqCst);
        stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(addr);
        server.join().expect("server thread");

        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(
            is_invalid_content_type(&err),
            "expected InvalidContentType, got: {err:?}"
        );
        assert_eq!(
            attempts, 2,
            "loopback connect_tcp must make at most 2 attempts (1 initial + 1 retry)"
        );
    }
}
