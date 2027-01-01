use super::*;
use crate::ws::{PEER_PROOF_VERSION, PeerLinkProof, peer_dialer_proof_message};
use core_secret::Keystore;
use proptest::prelude::*;
use rustls::ServerConfig;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{AlwaysResolvesServerRawPublicKeys, NoServerSessionStorage};
use rustls::sign::CertifiedKey;
use std::net::{Shutdown, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

const TEST_TIMEOUT: Duration = Duration::from_secs(5);

fn server_config(seed: u8) -> Arc<ServerConfig> {
    let mut pkcs8 = Vec::with_capacity(48);
    // ASN.1 PKCS#8 v1 wrapper for Ed25519 (OID 1.3.101.112) around a 32-byte seed.
    pkcs8.extend_from_slice(&[
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ]);
    pkcs8.extend_from_slice(&[seed; 32]);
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

fn greeting(
    binding: &ChannelBinding,
    salt: [u8; 32],
    vault: Option<VaultId>,
    at: Moment,
) -> (SealedGreeting, Vec<u8>) {
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let door_key = keys.public(&key).unwrap();
    let machine = MachineId::of_key(&door_key).0;
    let version = SEALED_GREETING_VERSION;
    let msg = door_proof_message(version, binding, &salt, vault, machine, at);
    let door_signature = keys
        .sign(&key, core_machine::PURPOSE_WS_DOOR_PROOF, &msg)
        .unwrap();
    let greeting = SealedGreeting {
        version,
        vault,
        machine,
        at,
        salt,
        door_key,
        door_signature,
    };
    (greeting, msg)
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
        let h_other = ks.generate();
        let k_other = ks.public(&h_other).unwrap();
        let m_other = MachineId::of_key(&k_other).0;
        let at = Moment(at_ms);

        let binding1 = ChannelBinding(b1);
        let binding2 = ChannelBinding(b2);
        prop_assert_ne!(binding1.challenge_nonce(&salt), binding2.challenge_nonce(&salt));
        prop_assert_ne!(binding1.challenge_nonce(&salt), binding2.challenge_nonce(&other_salt));

        let (good, msg) = greeting(&binding1, salt, None, at);
        let (m_expected, k_expected) = (good.machine, good.door_key);
        let proved = good.verify(m_expected, &binding1).unwrap();
        prop_assert_eq!(proved.challenge().nonce, binding1.challenge_nonce(&salt));
        prop_assert_eq!(proved.binding(), &binding1);
        prop_assert_eq!(proved.door_key(), k_expected);

        let spoof = SealedGreeting {
            door_key: k_other,
            door_signature: ks.sign(&h_other, core_machine::PURPOSE_WS_DOOR_PROOF, &msg).unwrap(),
            ..good.clone()
        };
        let changed = SealedGreeting { salt: other_salt, ..good.clone() };
        for (greeting, machine, binding) in [
            (&good, m_expected, &binding2),
            (&good, m_other, &binding1),
            (&changed, m_expected, &binding1),
            (&spoof, m_expected, &binding1),
        ] {
            let err = greeting.verify(machine, binding).err().unwrap();
            prop_assert_eq!(err.word(), WS_DOOR_MACHINE_MISMATCH);
        }
    }
}

// A real TLS 1.3 handshake on each channel. The timeout race may send a
// plain greeting before ClientHello and require one fresh connection.
fn real_binding(seed: u8, plain_first: bool) -> ChannelBinding {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        if plain_first {
            let sock = listener.accept().unwrap().0;
            write_plain_and_drain(
                sock,
                b"{\"challenge\":{\"vault\":null,\"machine\":\"00\",\"nonce\":\"00\",\"at\":0}}\n",
            );
        }
        let mut sock = listener.accept().unwrap().0;
        sock.set_nodelay(true).unwrap();
        sock.set_read_timeout(Some(TEST_TIMEOUT)).unwrap();
        sock.set_write_timeout(Some(TEST_TIMEOUT)).unwrap();
        let mut conn = ServerConnection::new(server_config(seed)).unwrap();
        while conn.is_handshaking() {
            match conn.complete_io(&mut sock) {
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => panic!("TLS handshake failed: {e}"),
            }
        }
        ChannelBinding::from_server(&conn).unwrap()
    });
    let (tls, binding) = SealedStream::connect_tcp(&addr.to_string(), Some(TEST_TIMEOUT)).unwrap();
    assert_eq!(
        tls.connection().protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_3)
    );
    assert_eq!(binding, server.join().unwrap());
    binding
}

#[test]
fn connect_tcp_retries_once_on_loopback_after_plain_challenge_race() {
    real_binding(0x5a, true);
}

#[test]
fn plain_listeners_keep_the_tls_error_and_get_at_most_one_retry() {
    for once in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            let stopped = &stop;
            let server = scope.spawn(move || {
                let mut count = 0;
                loop {
                    let sock = listener.accept().unwrap().0;
                    if stopped.load(Ordering::SeqCst) {
                        return count;
                    }
                    count += 1;
                    if once {
                        // The retry will get ConnectionRefused.
                        drop(listener);
                        write_plain_and_drain(sock, b"{\"challenge\":{\"nonce\":\"plain\"}}\n");
                        return count;
                    }
                    write_plain_and_drain(sock, b"HTTP/1.1 400 Bad Request\r\n\r\n");
                }
            });
            let outcome = SealedStream::connect_tcp(&addr.to_string(), Some(TEST_TIMEOUT));
            stop.store(true, Ordering::SeqCst);
            if !once {
                let _ = TcpStream::connect(addr);
            }
            assert_eq!(server.join().unwrap(), if once { 1 } else { 2 });
            let err = outcome.err().expect("plain listener");
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            assert!(is_invalid_content_type(&err), "{err:?}");
        });
    }
}

fn two_bindings() -> &'static (ChannelBinding, ChannelBinding) {
    static PAIR: OnceLock<(ChannelBinding, ChannelBinding)> = OnceLock::new();
    PAIR.get_or_init(|| {
        let b1 = real_binding(0x11, false);
        let b2 = real_binding(0x22, false);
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
        let h_dialer = ks.generate();
        let h_other = ks.generate();
        let k_dialer = ks.public(&h_dialer).unwrap();
        let k_other = ks.public(&h_other).unwrap();
        let m_dialer = MachineId::of_key(&k_dialer);
        let m_other = MachineId::of_key(&k_other);

        let (greeting, door_msg) = greeting(binding1, salt, vault, at);
        let m_listener = MachineId(greeting.machine);
        let proved_door = greeting
            .verify(m_listener.0, binding1)
            .expect("listener greeting verifies");

        let dialer_signer = ks
            .signer_for(&h_dialer, core_machine::PURPOSE_WS_DOOR_PROOF)
            .unwrap();
        let good = PeerLinkProof::sign(&dialer_signer, binding1, &salt, &proved_door);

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
            key: greeting.door_key,
            signature: greeting.door_signature,
        };
        prop_assert!(reflected.verify(binding1, &salt, vault, m_listener, at).is_err());

        prop_assert!(good.verify(binding2, &salt, vault, m_listener, at).is_err());
        prop_assert!(good.verify(binding1, &other_salt, vault, m_listener, at).is_err());
        prop_assert!(good.verify(binding1, &salt, vault, m_other, at).is_err());

        let spoof = PeerLinkProof { key: k_other, ..good.clone() };
        prop_assert!(spoof.verify(binding1, &salt, vault, m_listener, at).is_err());
    }
}
